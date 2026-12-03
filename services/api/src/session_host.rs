//! The API's side of the tessera session system: who a session belongs to, what its tokens
//! carry, and where its events go.

use crate::export_jobs::ExportJobs;
use secrecy::{ExposeSecret as _, SecretSlice, SecretString};
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::sync::Arc;
use tankovault_domain::{AccountStatus, UserId};
use tankovault_service::{AuditEvent as AuditRecord, AuditOutcome, AuditSink};
use tessera_core::{
    Admission, AuditEvent, Ed25519Signer, Host, Policy, PublicKey, Rotation, Sessions, StagedKeys,
    Store, Subject, TokenKeyError, TokenKeys, TokenProfile, TokenSigner, Verified,
};
use tessera_pg::{PgStore, PgStoreError};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

/// The session system as the API runs it.
pub type TankoSessions = Sessions<TankoHost, PgStore>;

/// Clock skew tolerated on an access token's `exp`: replicas share the key, not a clock.
const LEEWAY: Duration = Duration::seconds(60);

/// A session's owner: a user, written as its lower-case hyphenated id, which is exactly how the
/// epoch triggers in `migrations/0075` spell `users.id::text`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct SessionSubject(pub UserId);

impl Subject for SessionSubject {
    fn to_ref(&self) -> Cow<'_, str> {
        Cow::Owned(self.0.as_uuid().to_string())
    }

    fn from_ref(subject_ref: &str) -> Option<Self> {
        Uuid::parse_str(subject_ref)
            .ok()
            .map(|id| Self(UserId::from_uuid(id)))
    }
}

/// What every access token carries beside the session claims. Published as `AccessTokenClaims`
/// so `openapi.json` stays the frontend's only connector to the token's shape.
#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
#[schema(as = AccessTokenClaims)]
pub struct TankoClaims {
    /// The username, for display.
    pub name: String,
    /// The permission tokens held at mint time; `system.superuser` implies every other.
    #[schema(value_type = Vec<tankovault_domain::Permission>)]
    pub perms: Vec<String>,
    /// Whether a second factor was enrolled at mint time.
    pub mfa: bool,
    /// Whether adult-gated series were visible to the account at mint time.
    pub adult: bool,
}

/// The host: reads claims from the catalogue, records session events in the audit trail, and
/// voids the download tickets a session held when it ends.
pub struct TankoHost {
    pool: tankovault_db::PgPool,
    audit: Arc<dyn AuditSink>,
    export_jobs: ExportJobs,
}

fn store_error(error: tankovault_db::DbError) -> PgStoreError {
    match error {
        tankovault_db::DbError::Sqlx(error) => PgStoreError::Sqlx(error),
        _ => PgStoreError::Corrupt("the claims lookup failed"),
    }
}

impl Host<PgStore> for TankoHost {
    type Subject = SessionSubject;
    type Claims = TankoClaims;
    type Refusal = AccountStatus;

    async fn load_claims(
        &self,
        tx: &mut <PgStore as Store>::Tx,
        subject: &SessionSubject,
    ) -> Result<Admission<TankoClaims, AccountStatus>, PgStoreError> {
        let Some(principal) = tankovault_db::repo::permissions::resolve(&mut **tx, subject.0)
            .await
            .map_err(store_error)?
        else {
            return Ok(Admission::Gone);
        };
        if !principal.status.may_authenticate() {
            return Ok(Admission::Refuse(principal.status));
        }
        let user = match tankovault_db::repo::users::get(&mut **tx, subject.0).await {
            Ok(user) => user,
            Err(tankovault_db::DbError::NotFound) => return Ok(Admission::Gone),
            Err(error) => return Err(store_error(error)),
        };
        Ok(Admission::Admit(TankoClaims {
            name: user.username,
            perms: principal
                .permissions
                .tokens()
                .into_iter()
                .map(str::to_owned)
                .collect(),
            mfa: principal.mfa_enrolled,
            adult: principal.adult_opt_in,
        }))
    }

    async fn audit(&self, event: AuditEvent) {
        let (subject, action, detail, outcome) = match event {
            // The highest-signal security event this service emits: a rotated token replayed
            // means two parties hold the same credential.
            AuditEvent::ReuseDetected { subject, session } => {
                tracing::warn!(%subject, %session, "refresh token reuse detected; ending the session");
                (
                    subject,
                    "auth.refresh",
                    serde_json::json!({
                        "reason": "token_reuse_detected",
                        "family_id": session,
                        "action_taken": "family_revoked",
                    }),
                    AuditOutcome::Denied,
                )
            }
            // Audited as a success, separate from theft, so `token_reuse_detected` in the log
            // always means what it claims.
            AuditEvent::RaceRecovered { subject, session } => (
                subject,
                "auth.refresh",
                serde_json::json!({
                    "reason": "rotation_race_recovered",
                    "family_id": session,
                    "action_taken": "family_collapsed_and_reissued",
                }),
                AuditOutcome::Success,
            ),
            AuditEvent::SessionEnded {
                subject,
                session,
                reason,
            } => (
                subject,
                "auth.session.end",
                serde_json::json!({ "session": session, "reason": reason.as_str() }),
                AuditOutcome::Success,
            ),
            AuditEvent::SessionStarted { .. } => return,
        };
        let actor = SessionSubject::from_ref(&subject).map(|s| s.0);
        let mut record = AuditRecord::new(action)
            .target(subject)
            .detail(detail)
            .outcome(outcome);
        if let Some(actor) = actor {
            record = record.actor(actor);
        }
        self.audit.record(record).await;
    }

    async fn sessions_ended(&self, subject: &SessionSubject) {
        self.export_jobs.void_tickets(subject.0).await;
        // A step-up outliving the session that earned it would leave the next holder of the
        // browser an elevation the previous one earned. Best effort: grants expire on their own.
        if let Err(error) =
            tankovault_db::repo::users::mfa::revoke_step_ups(&self.pool, subject.0).await
        {
            tracing::warn!(%error, "revoking step-up grants after a session ended failed");
        }
    }
}

/// The keys access tokens are signed and verified with: signing with `signing`, a PKCS#8 Ed25519
/// private key, and also verifying the rotation's `previous` and `next` public keys, given as
/// JWKs.
///
/// # Errors
/// [`TokenKeyError`] for a key that does not parse, a blank profile, or a key repeated across the
/// rotation.
pub fn token_keys(
    signing: &SecretSlice<u8>,
    previous: Option<&str>,
    next: Option<&str>,
    profile: TokenProfile,
) -> Result<TokenKeys, TokenKeyError> {
    let signer = Arc::new(Ed25519Signer::from_pkcs8_der(signing)?);
    let rotation = Rotation {
        previous: previous.map(PublicKey::from_jwk).transpose()?,
        next: next.map(PublicKey::from_jwk).transpose()?,
    };
    TokenKeys::signing(profile, signer, rotation)
}

/// Why a signing key file could not be used.
#[derive(Debug, thiserror::Error)]
pub enum KeyFileError {
    /// The file could not be read.
    #[error("the signing key file {path} cannot be read: {source}")]
    Read {
        /// The file.
        path: String,
        /// Why.
        #[source]
        source: std::io::Error,
    },
    /// Its contents are not a PKCS#8 Ed25519 key, or the keys could not be assembled.
    #[error("the signing key file {path} holds no usable Ed25519 key: {source}")]
    Key {
        /// The file.
        path: String,
        /// Why.
        #[source]
        source: TokenKeyError,
    },
}

/// A signing key kept in a file that is renewed in place.
///
/// Such as the `tls.key` of a Secret cert-manager rotates: each renewal is staged, promoted and
/// retired by [`StagedKeys`], so no replica refuses a token another replica signed with a key it
/// has not read yet.
pub struct KeyFile {
    path: std::path::PathBuf,
    /// The contents last read, to tell a renewal from a reread.
    contents: SecretSlice<u8>,
    staged: StagedKeys,
}

impl KeyFile {
    /// Reads the key at `path`, which signs at once. A renewed key verifies as soon as it is read
    /// and signs `stage_delay` later; the key it replaced verifies for `access_ttl` (and the
    /// clock leeway) after that, until every token it signed has expired.
    ///
    /// # Errors
    /// [`KeyFileError`] for a file that cannot be read or holds no usable key.
    pub fn open(
        path: &std::path::Path,
        profile: TokenProfile,
        stage_delay: Duration,
        access_ttl: Duration,
    ) -> Result<(Self, TokenKeys), KeyFileError> {
        let contents = read_key_file(path)?;
        let signer = signer_from(path, &contents)?;
        let mut staged = StagedKeys::new(profile, signer, stage_delay, access_ttl + LEEWAY)
            .map_err(|source| key_error(path, source))?;
        let keys = staged
            .keys(OffsetDateTime::now_utc())
            .map_err(|source| key_error(path, source))?;
        Ok((
            Self {
                path: path.to_path_buf(),
                contents,
                staged,
            },
            keys,
        ))
    }

    /// Rereads the file and returns the keys to use at `now`: a renewed key is staged, and a
    /// staged or replaced key promoted or retired when it is due. A file that cannot be read or
    /// parsed keeps the keys it held, and the stage advances regardless.
    ///
    /// # Errors
    /// [`KeyFileError::Key`] only if the staged keys cannot be assembled, which distinct valid
    /// keys rule out.
    pub fn poll(&mut self, now: OffsetDateTime) -> Result<TokenKeys, KeyFileError> {
        match read_key_file(&self.path) {
            Ok(contents) if contents.expose_secret() != self.contents.expose_secret() => {
                match signer_from(&self.path, &contents) {
                    Ok(signer) => {
                        tracing::info!(path = %self.path.display(), "a renewed signing key is staged");
                        self.staged.observe(signer, now);
                        self.contents = contents;
                    }
                    Err(error) => tracing::warn!(%error, "the renewed signing key is unusable"),
                }
            }
            Ok(_) => {}
            Err(error) => tracing::warn!(%error, "rereading the signing key failed"),
        }
        self.staged
            .keys(now)
            .map_err(|source| key_error(&self.path, source))
    }
}

fn key_error(path: &std::path::Path, source: TokenKeyError) -> KeyFileError {
    KeyFileError::Key {
        path: path.display().to_string(),
        source,
    }
}

fn read_key_file(path: &std::path::Path) -> Result<SecretSlice<u8>, KeyFileError> {
    std::fs::read(path)
        .map(SecretSlice::from)
        .map_err(|source| KeyFileError::Read {
            path: path.display().to_string(),
            source,
        })
}

/// The signer for a key file's contents: PKCS#8 as PEM, or as DER.
fn signer_from(
    path: &std::path::Path,
    contents: &SecretSlice<u8>,
) -> Result<Arc<dyn TokenSigner>, KeyFileError> {
    let bytes = contents.expose_secret();
    let signer = if bytes.starts_with(b"-----") {
        let text =
            std::str::from_utf8(bytes).map_err(|_| key_error(path, TokenKeyError::PrivateKey))?;
        Ed25519Signer::from_pkcs8_pem(&SecretString::from(text.to_owned()))
    } else {
        Ed25519Signer::from_pkcs8_der(contents)
    };
    signer
        .map(|signer| Arc::new(signer) as Arc<dyn TokenSigner>)
        .map_err(|source| key_error(path, source))
}

/// Polls `key_file` every `every` until `cancel` fires, swapping each result into `sessions`.
pub fn spawn_key_file_watch(
    sessions: Arc<TankoSessions>,
    mut key_file: KeyFile,
    every: std::time::Duration,
    cancel: tokio_util::sync::CancellationToken,
) {
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(every);
        loop {
            tokio::select! {
                () = cancel.cancelled() => return,
                _ = tick.tick() => {}
            }
            match key_file.poll(OffsetDateTime::now_utc()) {
                Ok(keys) => sessions.replace_keys(keys),
                Err(error) => tracing::error!(%error, "the signing keys could not be assembled"),
            }
        }
    });
}

/// The session system for this deployment: signing with `keys`, storing in `pool`.
pub fn sessions(
    pool: tankovault_db::PgPool,
    audit: Arc<dyn AuditSink>,
    export_jobs: ExportJobs,
    keys: TokenKeys,
    access_ttl: Duration,
    refresh_ttl: Duration,
) -> TankoSessions {
    let policy = Policy {
        access_ttl,
        leeway: LEEWAY,
        idle: refresh_ttl,
        absolute: Duration::days(90),
        rotation_grace: Duration::seconds(60),
        revocation_lag: Duration::seconds(5),
        cache_cap: 1_000_000,
    };
    Sessions::new(
        TankoHost {
            pool: pool.clone(),
            audit,
            export_jobs,
        },
        PgStore::new(pool),
        keys,
        policy,
    )
}

/// The user and session an access token names, if its signature verifies and it has not expired.
///
/// Tokens minted before this release, in the old format, are admitted until they expire; their
/// session ids are the ones the session tables kept.
pub fn verify_bearer(
    sessions: &TankoSessions,
    legacy_secret: &SecretSlice<u8>,
    token: &str,
) -> Option<(UserId, Option<Uuid>)> {
    match tessera_core::verify::<TankoClaims>(
        &sessions.keys(),
        token,
        LEEWAY,
        OffsetDateTime::now_utc(),
    ) {
        Ok(Verified::Current(claims)) => {
            SessionSubject::from_ref(&claims.sub).map(|s| (s.0, Some(claims.sid)))
        }
        Ok(Verified::Stale(_)) => None,
        Err(_) => {
            let claims = tankovault_auth::verify_access_token(legacy_secret, token).ok()?;
            Some((claims.user_id()?, claims.session_id().ok()?))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::SessionSubject;
    use tankovault_domain::UserId;
    use tessera_core::{Subject as _, valid_ref};

    /// The epoch triggers write `users.id::text`; a different spelling here would be a bump
    /// that never reaches the tokens it should make stale.
    #[test]
    fn the_subject_ref_is_the_spelling_postgres_gives_a_uuid() {
        let user = UserId::new();
        let subject = SessionSubject(user);
        let spelled = subject.to_ref();
        assert_eq!(spelled, user.as_uuid().hyphenated().to_string());
        assert!(spelled.chars().all(|c| !c.is_ascii_uppercase()));
        assert!(valid_ref(&spelled));
        assert_eq!(SessionSubject::from_ref(&spelled), Some(subject));
    }

    /// A renewed key file is staged, then promoted, then the replaced key retired, through the
    /// same reread the running service does.
    ///
    /// The bug this pins: a replica that read a renewed Secret signed with the new key at once,
    /// while replicas that had not read it yet refused those tokens as forged.
    #[test]
    fn a_renewed_key_file_is_staged_then_promoted_then_retired() {
        use super::KeyFile;
        use secrecy::ExposeSecret as _;
        use time::{Duration, OffsetDateTime};

        let verifying =
            |keys: &tessera_core::TokenKeys| keys.jwks()["keys"].as_array().map_or(0, Vec::len);
        let dir = std::env::temp_dir().join(format!("tv-key-file-{}", uuid::Uuid::now_v7()));
        std::fs::create_dir_all(&dir).expect("a scratch directory");
        let path = dir.join("tls.key");
        std::fs::write(&path, tessera_core::generate_signing_key().expose_secret()).expect("write");
        let profile = tessera_core::TokenProfile {
            issuer: "https://tanko.example".to_owned(),
            audience: "tankovault-api".to_owned(),
        };
        let stage = Duration::minutes(2);
        let access_ttl = Duration::minutes(30);
        let (mut file, first) = KeyFile::open(&path, profile, stage, access_ttl).expect("open");
        let old = first.current().kid().to_owned();

        let renewed_at = OffsetDateTime::now_utc();
        std::fs::write(&path, tessera_core::generate_signing_key().expose_secret()).expect("renew");
        let staged = file.poll(renewed_at).expect("poll");
        assert_eq!(
            staged.current().kid(),
            old,
            "a staged key does not sign yet"
        );
        assert_eq!(verifying(&staged), 2, "but it verifies at once");

        let promoted = file
            .poll(renewed_at + stage + Duration::seconds(1))
            .expect("poll");
        assert_ne!(
            promoted.current().kid(),
            old,
            "the renewed key signs after the stage"
        );
        assert_eq!(
            verifying(&promoted),
            2,
            "the replaced key still verifies its tokens"
        );

        let retired = file
            .poll(renewed_at + stage + access_ttl + Duration::minutes(2))
            .expect("poll");
        assert_eq!(
            verifying(&retired),
            1,
            "the replaced key is retired once its tokens expired"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
