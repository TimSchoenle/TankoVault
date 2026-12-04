//! The API's side of the tessera session system: who a session belongs to, what its tokens
//! carry, and where its events go.

use crate::error::ApiError;
use crate::export_jobs::ExportJobs;
use axum::http::HeaderMap;
use secrecy::{ExposeSecret as _, SecretSlice, SecretString};
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::sync::Arc;
use tankovault_domain::{AccountStatus, UserId};
use tankovault_service::{AuditEvent as AuditRecord, AuditOutcome, AuditSink};
use tessera_axum::{Authenticator, Challenge, Outcome, ProofRefused};
use tessera_core::dpop::{DpopConfig, JtiWheel, Nonces};
use tessera_core::{
    Admission, AuditEvent, Ed25519Signer, EndReason, Host, HostReason, NonceKeys, Policy,
    PublicKey, RevocationCache, Rotation, Sessions, SharedKeys, StagedKeys, Store, Subject,
    TokenKeyError, TokenKeys, TokenProfile, TokenSigner, Verified,
};
use tessera_pg::{PgReplayGuard, PgStore, PgStoreError};
use time::{Duration, OffsetDateTime};
use url::Url;
use uuid::Uuid;

/// The session system as the API runs it.
pub type TankoSessions = Sessions<TankoHost, PgStore>;

/// Why the API ends a reader's sessions, beyond the ends tessera makes itself.
///
/// The stored tokens are the ones tessera's own list used before hosts named their reasons, so
/// rows written then read back unchanged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionEnd {
    /// The reader signed one of their sessions out.
    UserRevoked,
    /// An operator signed the reader out.
    AdminRevoked,
    /// The reader changed their password.
    PasswordChanged,
    /// The reader reset their password.
    PasswordReset,
    /// The reader changed their email address.
    EmailChanged,
}

impl SessionEnd {
    /// The stored token.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::UserRevoked => "user_revoked",
            Self::AdminRevoked => "admin_revoked",
            Self::PasswordChanged => "password_changed",
            Self::PasswordReset => "password_reset",
            Self::EmailChanged => "email_changed",
        }
    }
}

impl From<SessionEnd> for HostReason {
    fn from(end: SessionEnd) -> Self {
        Self::from_static(end.as_str())
    }
}

impl From<SessionEnd> for EndReason {
    fn from(end: SessionEnd) -> Self {
        HostReason::from(end).into()
    }
}

/// Takes `user`'s session lock in `tx`: the account row, then the session system's subject lock,
/// in that order. Take it before anything else the transaction reads or writes.
///
/// # Errors
/// `ApiError::Internal` (or a timeout) when the database fails.
pub async fn lock_sessions(
    sessions: &TankoSessions,
    tx: &mut tankovault_db::PgTransaction<'static>,
    user: UserId,
) -> Result<(), ApiError> {
    if tankovault_db::repo::users::lock_account(tx, user).await? {
        sessions.lock(tx, &SessionSubject(user)).await?;
    }
    Ok(())
}

/// Clock skew tolerated on an access token's `exp`: replicas share the key, not a clock. Epochs
/// are counters, so this bounds only expiry.
const LEEWAY: Duration = Duration::seconds(30);

/// The most proofs one instance remembers; past it, proofs are refused with a new nonce until
/// the oldest bucket drains.
const JTI_CAP: usize = 2_000_000;

/// How far a proof's `iat` may stray from this server's clock; the nonce supplies freshness.
const IAT_WINDOW: Duration = Duration::seconds(300);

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

impl tessera_core::VersionedClaims for TankoClaims {
    const VERSION: u16 = 1;
}

/// The host: reads claims from the catalogue, records session events in the audit trail, and
/// voids the download tickets and step-up grants a session held when it ends.
pub struct TankoHost {
    audit: Arc<dyn AuditSink>,
    export_jobs: ExportJobs,
}

fn store_error(error: tankovault_db::DbError) -> PgStoreError {
    match error {
        tankovault_db::DbError::Sqlx(error) => PgStoreError::Sqlx(error),
        _ => PgStoreError::Corrupt("a host lookup failed"),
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

    async fn end_credentials(
        &self,
        tx: &mut <PgStore as Store>::Tx,
        subject: &SessionSubject,
    ) -> Result<(), PgStoreError> {
        // A download ticket is a credential of its own, and a step-up outliving the session that
        // earned it would leave the next holder of the browser an elevation the previous one
        // earned. Revoked with the sessions, so no dropped request between the two leaves either.
        self.export_jobs.void_tickets_in(tx, subject.0).await?;
        tankovault_db::repo::users::mfa::revoke_step_ups(&mut **tx, subject.0)
            .await
            .map_err(store_error)?;
        Ok(())
    }
}

/// The lifetimes this deployment runs sessions with: `access_ttl` per token, `refresh_ttl` of
/// inactivity, 90 days at most.
#[must_use]
pub fn policy(access_ttl: Duration, refresh_ttl: Duration) -> Policy {
    Policy {
        access_ttl,
        leeway: LEEWAY,
        idle: refresh_ttl,
        absolute: Duration::days(90),
        rotation_grace: Duration::seconds(60),
        revocation_lag: Duration::seconds(5),
        cache_cap: 1_000_000,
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
    policy: Policy,
) -> TankoSessions {
    Sessions::new(
        TankoHost { audit, export_jobs },
        PgStore::new(pool),
        keys,
        policy,
    )
}

/// A request's credentials, admitted.
#[derive(Debug, Clone)]
pub enum Credential {
    /// A current token the revocation cache vouches for: its claims are what the account holds.
    Vouched {
        /// The account.
        user: UserId,
        /// The session.
        session: Uuid,
        /// The epoch the token was minted at.
        epoch: i64,
        /// What the account held at mint time, which no change since has made stale.
        claims: TankoClaims,
    },
    /// The cache cannot vouch: the account, the session and the epoch are read from the
    /// database.
    Unvouched {
        /// The account.
        user: UserId,
        /// The session.
        session: Uuid,
        /// The epoch the token was minted at.
        epoch: i64,
    },
}

impl Credential {
    /// The account.
    #[must_use]
    pub fn user(&self) -> UserId {
        match self {
            Self::Vouched { user, .. } | Self::Unvouched { user, .. } => *user,
        }
    }

    /// The session the token belongs to.
    #[must_use]
    pub fn session(&self) -> Uuid {
        match self {
            Self::Vouched { session, .. } | Self::Unvouched { session, .. } => *session,
        }
    }

    /// The epoch the token was minted at.
    #[must_use]
    pub fn epoch(&self) -> i64 {
        match self {
            Self::Vouched { epoch, .. } | Self::Unvouched { epoch, .. } => *epoch,
        }
    }
}

/// Why a request's credentials were refused.
///
/// Cloneable, unlike the API's error type, so one request's verdict is reached once and reused
/// by every extractor that asks: a proof is single-use, and a second verification of it is a
/// replay.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    /// Not a token this deployment signed, or its session ended.
    Unauthorized,
    /// Genuine but stale: refresh and retry.
    TokenStale,
    /// Retry with the nonce, when the proof's key could be read.
    UseDpopNonce(Option<String>),
    /// The proof was refused.
    InvalidDpopProof,
    /// The shared replay store could not be asked; never admitted unchecked.
    Unavailable,
}

impl From<Refusal> for ApiError {
    fn from(refusal: Refusal) -> Self {
        match refusal {
            Refusal::Unauthorized => Self::Unauthorized,
            Refusal::TokenStale => Self::TokenStale,
            Refusal::UseDpopNonce(nonce) => Self::UseDpopNonce(nonce),
            Refusal::InvalidDpopProof => Self::InvalidDpopProof,
            Refusal::Unavailable => Self::Unavailable,
        }
    }
}

/// What admitting an access token needs on this instance: tessera's authenticator over the
/// replay store every instance shares, with its refusals mapped onto the API's.
pub struct AccessGate {
    authenticator: Authenticator<PgReplayGuard>,
}

impl AccessGate {
    /// A gate verifying with `keys` (the session system's [`Sessions::shared_keys`]), whose
    /// cache starts degraded, so every request is checked against the database until the change
    /// feed has loaded it.
    #[must_use]
    pub fn new(
        policy: Policy,
        origin: Url,
        nonce_bucket: Duration,
        nonce_keys: NonceKeys,
        pool: tankovault_db::PgPool,
        keys: SharedKeys,
    ) -> Self {
        Self {
            authenticator: Authenticator {
                keys,
                cache: Arc::new(RevocationCache::new(policy, OffsetDateTime::now_utc())),
                dpop: DpopConfig {
                    origin,
                    iat_window: IAT_WINDOW,
                    nonces: Nonces::new(nonce_bucket, nonce_keys),
                },
                wheel: Arc::new(JtiWheel::new(JTI_CAP)),
                replay: PgReplayGuard::new(pool),
                leeway: LEEWAY,
                // Every token is bound: a bearer token is what a thief without the key would send.
                require_binding: true,
            },
        }
    }

    /// The revocation cache, for the change feed to keep.
    #[must_use]
    pub fn cache(&self) -> Arc<RevocationCache> {
        Arc::clone(&self.authenticator.cache)
    }

    /// The shared replay store, for the sweep that prunes it.
    #[must_use]
    pub fn replay_guard(&self) -> &PgReplayGuard {
        &self.authenticator.replay
    }

    /// A fresh nonce for proofs by the key `jkt`.
    #[must_use]
    pub fn nonce(&self, jkt: &str) -> String {
        self.authenticator.nonce(jkt, OffsetDateTime::now_utc())
    }

    /// Admits the credentials in `headers` for a request to `method` `path`; `None` when there
    /// are none.
    ///
    /// A state-changing request's proof is also claimed in the replay store every instance
    /// shares: this instance's memory alone does not stop the same proof on another.
    ///
    /// # Errors
    /// [`Refusal::Unauthorized`] for a token this deployment did not sign or whose session
    /// ended, [`Refusal::TokenStale`] for a genuine one to refresh, the two proof refusals, and
    /// [`Refusal::Unavailable`] when the replay store cannot be asked.
    pub async fn authenticate(
        &self,
        headers: &HeaderMap,
        method: &str,
        path: &str,
    ) -> Result<Option<Credential>, Refusal> {
        let outcome = self
            .authenticator
            .authenticate_at::<TankoClaims>(headers, method, path, OffsetDateTime::now_utc())
            .await;
        let admitted = match outcome {
            Outcome::Anonymous => return Ok(None),
            Outcome::Admitted(admitted) => admitted,
            Outcome::Refused(refusal) => return Err(refused(refusal)),
            Outcome::Unavailable(error) => return Err(replay_unavailable(&*error)),
        };
        let user = SessionSubject::from_ref(&admitted.claims.sub)
            .ok_or(Refusal::Unauthorized)?
            .0;
        let (session, epoch) = (admitted.claims.sid, admitted.claims.uep);
        Ok(Some(if admitted.needs_database {
            Credential::Unvouched {
                user,
                session,
                epoch,
            }
        } else {
            Credential::Vouched {
                user,
                session,
                epoch,
                claims: admitted.claims.host,
            }
        }))
    }

    /// The thumbprint of the key a sign-in or refresh proves. The proof is claimed in the shared
    /// replay store.
    ///
    /// # Errors
    /// The proof refusals, for a proof that fails or is missing, and [`Refusal::Unavailable`] when
    /// the replay store cannot be asked.
    pub async fn proven_key(
        &self,
        headers: &HeaderMap,
        method: &str,
        path: &str,
    ) -> Result<String, Refusal> {
        self.authenticator
            .prove_key(headers, method, path, OffsetDateTime::now_utc())
            .await
            .map_err(|refused_proof| match refused_proof {
                ProofRefused::Refused(refusal) => refused(refusal),
                ProofRefused::Unavailable(error) => replay_unavailable(&*error),
            })
    }
}

/// The API's refusal for tessera's.
fn refused(refusal: tessera_axum::Refusal) -> Refusal {
    match refusal.challenge {
        Challenge::Unauthorized => Refusal::Unauthorized,
        Challenge::InvalidToken => Refusal::TokenStale,
        Challenge::InvalidProof => Refusal::InvalidDpopProof,
        Challenge::UseNonce => Refusal::UseDpopNonce(refusal.nonce),
    }
}

fn replay_unavailable(error: &(dyn std::error::Error + Send + Sync)) -> Refusal {
    tracing::error!(%error, "the DPoP replay store could not be asked");
    Refusal::Unavailable
}

/// Follows the change feed into `cache` until `cancel` fires, and logs why if it ever stops for
/// another reason; `run_feed` itself degrades the cache on any such stop.
pub fn spawn_feed(
    pool: tankovault_db::PgPool,
    cache: Arc<RevocationCache>,
    policy: Policy,
    cancel: tokio_util::sync::CancellationToken,
) {
    let feed = tokio::spawn(tessera_pg::run_feed(
        pool,
        cache,
        policy,
        tessera_pg::FeedConfig::default(),
        cancel.clone(),
    ));
    tokio::spawn(async move {
        let outcome = feed.await;
        if cancel.is_cancelled() {
            return;
        }
        match outcome {
            Ok(Ok(())) => tracing::error!("the session change feed stopped"),
            Ok(Err(error)) => tracing::error!(%error, "the session change feed stopped"),
            Err(error) => tracing::error!(%error, "the session change feed panicked"),
        }
    });
}

/// The access token in an `Authorization` header under either scheme, unverified.
#[must_use]
pub fn presented_token(headers: &HeaderMap) -> Option<&str> {
    tessera_axum::credentials(headers)
        .ok()
        .flatten()
        .map(|credentials| credentials.token)
}

/// The account an access token names, if its signature verifies and it has not expired.
///
/// A peek that grants nothing: it neither checks a proof nor asks the revocation cache, so it
/// only names a rate-limit bucket.
pub fn token_subject(sessions: &TankoSessions, token: &str) -> Option<UserId> {
    match tessera_core::verify::<TankoClaims>(
        &sessions.keys(),
        token,
        LEEWAY,
        OffsetDateTime::now_utc(),
    ) {
        Ok(Verified::Current(claims)) => SessionSubject::from_ref(&claims.sub).map(|s| s.0),
        Ok(Verified::Stale(_) | Verified::Outdated(_)) | Err(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::{SessionEnd, SessionSubject};
    use tankovault_domain::UserId;
    use tessera_core::{EndReason, Subject as _, valid_ref};

    /// Each end reads back as the same end, and as the token rows stored before hosts named
    /// their own reasons.
    #[test]
    fn every_session_end_is_a_storable_host_reason() {
        for end in [
            SessionEnd::UserRevoked,
            SessionEnd::AdminRevoked,
            SessionEnd::PasswordChanged,
            SessionEnd::PasswordReset,
            SessionEnd::EmailChanged,
        ] {
            let reason = EndReason::from(end);
            assert!(matches!(reason, EndReason::Host(_)), "{end:?}");
            assert_eq!(EndReason::parse(end.as_str()), Some(reason));
        }
    }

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
