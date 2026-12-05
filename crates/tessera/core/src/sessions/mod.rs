//! Running sessions: starting one, refreshing it with rotation and reuse detection, and ending
//! it, over the host's [`Store`] and [`Host`].

mod host;
mod store;

pub use host::{Admission, AuditEvent, Host};
pub use store::{
    EndReason, HostReason, InvalidReason, NewSession, NewToken, SessionInfo, SessionRow, Store,
    TokenRow,
};

use crate::device::DeviceLabel;
use crate::opaque::{generate_handle, hash_handle};
use crate::policy::Policy;
use crate::refresh::{Decision, Refusal, decide};
use crate::subject::{Subject, valid_ref};
use crate::token::{TokenError, mint};
use crate::token_keys::{SharedKeys, TokenKeys};
use secrecy::SecretString;
use std::marker::PhantomData;
use std::sync::Arc;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

/// A freshly minted pair: the access token for the response body and the refresh token for the
/// cookie.
#[derive(Debug)]
pub struct Minted {
    /// The access token.
    pub access: SecretString,
    /// How long it lives.
    pub expires_in: Duration,
    /// The refresh token, raw: only its digest is stored.
    pub refresh: SecretString,
    /// The cookie's `Max-Age`: the idle limit, cut short by the absolute one.
    pub refresh_max_age: Duration,
    /// The session.
    pub session: Uuid,
    /// The thumbprint of the `DPoP` key the session is bound to; `None` for a bearer session.
    pub jkt: Option<String>,
}

impl Minted {
    /// The `token_type` for the token response (RFC 6749 §5.1), derived from the binding.
    ///
    /// Hosts should send this instead of a literal: a client detects a downgrade to an unbound
    /// token only by this value (RFC 9449 §5), so it must follow `jkt`, not an assumption.
    #[must_use]
    pub const fn token_type(&self) -> AccessTokenType {
        if self.jkt.is_some() {
            AccessTokenType::Dpop
        } else {
            AccessTokenType::Bearer
        }
    }
}

/// An access token type (RFC 6749 §7.1), which is also the `Authorization` scheme it is sent
/// under. Not the JWT header `typ`, which is [`crate::TOKEN_TYPE`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AccessTokenType {
    /// Bound to a `DPoP` key (RFC 9449).
    Dpop,
    /// Unbound (RFC 6750).
    Bearer,
}

impl AccessTokenType {
    /// Its registered name: `DPoP` or `Bearer`.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Dpop => "DPoP",
            Self::Bearer => "Bearer",
        }
    }
}

/// Why a session operation failed.
#[derive(Debug, thiserror::Error)]
pub enum SessionError<E, R> {
    /// Storage failed; nothing was committed.
    #[error("session storage failed")]
    Store(#[source] E),
    /// No such refresh token, or its subject no longer exists.
    #[error("no such session")]
    NoSession,
    /// The refresh token expired.
    #[error("the refresh token expired")]
    Expired,
    /// The session ended.
    #[error("the session ended")]
    SessionEnded,
    /// The session went unused past the idle limit.
    #[error("the session went idle")]
    IdleExpired,
    /// The session reached its absolute lifetime.
    #[error("the session reached its absolute lifetime")]
    AbsoluteExpired,
    /// A rotated refresh token was replayed; the session has been ended.
    #[error("refresh-token reuse detected")]
    ReuseDetected,
    /// The refresh came with a proof from another key than the session's; the session has been
    /// ended.
    #[error("the proof key is not the session's")]
    KeyMismatch,
    /// The host refused the subject.
    #[error("the host refused the subject")]
    Refused(R),
    /// The subject's ref is not acceptable ([`valid_ref`]).
    #[error("the subject's ref is invalid")]
    InvalidSubject,
    /// The access token could not be minted.
    #[error("the access token could not be minted")]
    Mint(#[source] TokenError),
}

impl<E, R> From<Refusal> for SessionError<E, R> {
    fn from(refusal: Refusal) -> Self {
        match refusal {
            Refusal::Expired => Self::Expired,
            Refusal::SessionEnded => Self::SessionEnded,
            Refusal::IdleExpired => Self::IdleExpired,
            Refusal::AbsoluteExpired => Self::AbsoluteExpired,
            Refusal::ReuseDetected => Self::ReuseDetected,
        }
    }
}

/// What storage says of an access token, as [`Sessions::confirm`] settles it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Standing {
    /// Its session is live and nothing its claims depend on changed since the mint.
    Current,
    /// Minted before its subject's latest epoch; the client refreshes.
    Stale,
    /// Its session ended; a refresh will fail too.
    SessionEnded,
}

/// Sessions ended in a host's transaction, whose audit records are still owed.
///
/// Pass it to [`Sessions::finish`] once that transaction has committed: before, the records
/// could describe an end that is then rolled back.
#[derive(Debug, PartialEq, Eq)]
#[must_use = "pass it to Sessions::finish after the commit, or the ends are never audited"]
pub struct Ended {
    subject: String,
    sessions: Vec<Uuid>,
    reason: EndReason,
}

impl Ended {
    /// How many sessions ended.
    #[must_use]
    pub fn count(&self) -> usize {
        self.sessions.len()
    }

    /// The sessions that ended.
    #[must_use]
    pub fn sessions(&self) -> &[Uuid] {
        &self.sessions
    }
}

type Result<T, S, H> =
    std::result::Result<T, SessionError<<S as Store>::Error, <H as Host<S>>::Refusal>>;

/// The session system, bound to a host and a store.
pub struct Sessions<H, S> {
    host: H,
    store: S,
    /// Swappable, so a renewed signing key (see [`crate::StagedKeys`]) takes effect without a
    /// restart; each mint reads one snapshot.
    keys: SharedKeys,
    policy: Policy,
    _marker: PhantomData<fn() -> S>,
}

impl<S: Store, H: Host<S>> Sessions<H, S> {
    /// A session system signing with `keys` under `policy`.
    pub fn new(host: H, store: S, keys: TokenKeys, policy: Policy) -> Self {
        Self {
            host,
            store,
            keys: SharedKeys::new(keys),
            policy,
            _marker: PhantomData,
        }
    }

    /// The keys tokens are minted with now, for a gate that must verify against the same set.
    pub fn keys(&self) -> Arc<TokenKeys> {
        self.keys.load()
    }

    /// The keys as a handle that follows every replacement, for a gate verifying what this
    /// session system mints (`tessera_tower::Authenticator::keys`).
    pub fn shared_keys(&self) -> SharedKeys {
        self.keys.clone()
    }

    /// Replaces the keys: tokens minted from now on use `keys`, and every holder of
    /// [`Self::shared_keys`] verifies with them.
    pub fn replace_keys(&self, keys: TokenKeys) {
        self.keys.replace(keys);
    }

    /// The host.
    pub fn host(&self) -> &H {
        &self.host
    }

    /// The store.
    pub fn store(&self) -> &S {
        &self.store
    }

    /// The lifetimes sessions run under.
    pub fn policy(&self) -> &Policy {
        &self.policy
    }

    /// Takes `subject`'s session lock in the host's transaction, returning its current epoch.
    ///
    /// Lock the host's own rows first, then this: the session system takes the subject lock
    /// second everywhere, and the opposite order deadlocks against a refresh.
    ///
    /// # Errors
    /// The store's error.
    pub async fn lock(
        &self,
        tx: &mut S::Tx,
        subject: &H::Subject,
    ) -> std::result::Result<i64, S::Error> {
        self.store.lock_subject(tx, &subject.to_ref()).await
    }

    /// Starts a session for `subject`, bound to the proof key `jkt` when there is one.
    ///
    /// # Errors
    /// [`SessionError::Refused`] or [`SessionError::NoSession`] when the host does not admit the
    /// subject, [`SessionError::Store`] on a storage failure.
    pub async fn start(
        &self,
        subject: &H::Subject,
        jkt: Option<&str>,
        device: Option<DeviceLabel>,
        now: OffsetDateTime,
    ) -> Result<Minted, S, H> {
        let subject_ref = subject.to_ref();
        if !valid_ref(&subject_ref) {
            return Err(SessionError::InvalidSubject);
        }
        let mut tx = self.store.begin().await.map_err(SessionError::Store)?;
        let epoch = self
            .store
            .lock_subject(&mut tx, &subject_ref)
            .await
            .map_err(SessionError::Store)?;
        let claims = match self
            .host
            .load_claims(&mut tx, subject)
            .await
            .map_err(SessionError::Store)?
        {
            Admission::Admit(claims) => claims,
            Admission::Refuse(refusal) => return Err(SessionError::Refused(refusal)),
            Admission::Gone => return Err(SessionError::NoSession),
        };
        let session = Uuid::now_v7();
        let absolute_expires_at = now + self.policy.absolute;
        self.store
            .create_session(
                &mut tx,
                &NewSession {
                    id: session,
                    subject: &subject_ref,
                    jkt,
                    device,
                    absolute_expires_at,
                    now,
                },
            )
            .await
            .map_err(SessionError::Store)?;
        let refresh = generate_handle();
        let hash = hash_handle(&refresh);
        let token = NewToken {
            id: Uuid::now_v7(),
            session,
            hash: &hash,
            expires_at: now + self.policy.idle,
        };
        self.store
            .insert_token(&mut tx, &token)
            .await
            .map_err(SessionError::Store)?;
        let minted = self
            .mint(
                &subject_ref,
                session,
                epoch,
                jkt,
                &claims,
                refresh,
                absolute_expires_at,
                now,
            )
            .await?;
        self.store.commit(tx).await.map_err(SessionError::Store)?;
        self.host
            .audit(AuditEvent::SessionStarted {
                subject: subject_ref.into_owned(),
                session,
            })
            .await;
        Ok(minted)
    }

    /// Rotates the presented refresh token and mints a new pair.
    ///
    /// A session bound to a key refreshes only with a proof from that key (`proof_jkt`); a
    /// refresh token alone, as a stolen cookie would be, ends the session instead.
    ///
    /// # Errors
    /// The refusal [`decide`] reaches, [`SessionError::KeyMismatch`], the host's refusal, or a
    /// storage failure. Refusals that end the session commit that before returning.
    pub async fn refresh(
        &self,
        presented: &SecretString,
        proof_jkt: Option<&str>,
        now: OffsetDateTime,
    ) -> Result<Minted, S, H> {
        let mut tx = self.store.begin().await.map_err(SessionError::Store)?;
        let (subject, epoch, token, session) =
            self.locked(&mut tx, &hash_handle(presented)).await?;

        let live = session.state.revoked_at.is_none();
        if live
            && session
                .jkt
                .as_deref()
                .is_some_and(|bound| proof_jkt != Some(bound))
        {
            self.end(tx, &subject, session.id, EndReason::DpopKeyMismatch, now)
                .await?;
            return Err(SessionError::KeyMismatch);
        }

        let recovered = match decide(token.state, session.state, &self.policy, now) {
            Decision::Rotate => false,
            Decision::RecoverRace => true,
            Decision::Refuse(Refusal::ReuseDetected) => {
                return self.reject_reuse(tx, &subject, &session, now).await;
            }
            Decision::Refuse(refusal) => return Err(refusal.into()),
        };

        let claims = match self
            .host
            .load_claims(&mut tx, &subject)
            .await
            .map_err(SessionError::Store)?
        {
            Admission::Admit(claims) => claims,
            Admission::Refuse(refusal) => {
                self.end(tx, &subject, session.id, EndReason::Refused, now)
                    .await?;
                return Err(SessionError::Refused(refusal));
            }
            Admission::Gone => return Err(SessionError::NoSession),
        };

        let refresh = self
            .successor(&mut tx, session.id, token.id, recovered, now)
            .await?;
        let minted = self
            .mint(
                &session.subject,
                session.id,
                epoch,
                session.jkt.as_deref(),
                &claims,
                refresh,
                session.state.absolute_expires_at,
                now,
            )
            .await?;
        self.store.commit(tx).await.map_err(SessionError::Store)?;
        if recovered {
            self.host
                .audit(AuditEvent::RaceRecovered {
                    subject: session.subject,
                    session: session.id,
                })
                .await;
        }
        Ok(minted)
    }

    /// Finds the token whose digest is `hash`, locks its subject, and reads the token and its
    /// session again under the lock: a concurrent rotation or revocation may have committed
    /// while this waited for it.
    async fn locked(
        &self,
        tx: &mut S::Tx,
        hash: &str,
    ) -> Result<(H::Subject, i64, TokenRow, SessionRow), S, H> {
        let found = self
            .store
            .find_token(tx, hash)
            .await
            .map_err(SessionError::Store)?
            .ok_or(SessionError::NoSession)?;
        let subject = H::Subject::from_ref(&found.subject).ok_or(SessionError::NoSession)?;
        let epoch = self
            .store
            .lock_subject(tx, &found.subject)
            .await
            .map_err(SessionError::Store)?;
        let token = self
            .store
            .find_token(tx, hash)
            .await
            .map_err(SessionError::Store)?
            .ok_or(SessionError::NoSession)?;
        let session = self
            .store
            .session(tx, token.session)
            .await
            .map_err(SessionError::Store)?
            .ok_or(SessionError::NoSession)?;
        Ok((subject, epoch, token, session))
    }

    /// Ends the session a replayed token belongs to, commits, and reports the theft.
    async fn reject_reuse(
        &self,
        mut tx: S::Tx,
        subject: &H::Subject,
        session: &SessionRow,
        now: OffsetDateTime,
    ) -> Result<Minted, S, H> {
        let ended = self
            .store
            .end_session(&mut tx, session.id, &EndReason::ReuseDetected, now)
            .await
            .map_err(SessionError::Store)?;
        if ended {
            self.host
                .end_credentials(&mut tx, subject)
                .await
                .map_err(SessionError::Store)?;
        }
        self.store.commit(tx).await.map_err(SessionError::Store)?;
        self.host
            .audit(AuditEvent::ReuseDetected {
                subject: session.subject.clone(),
                session: session.id,
            })
            .await;
        Err(SessionError::ReuseDetected)
    }

    /// Stores the next refresh token: rotated from `token`, or, recovering a race, replacing
    /// every live one. Returns it raw, for the cookie.
    async fn successor(
        &self,
        tx: &mut S::Tx,
        session: Uuid,
        token: Uuid,
        recovered: bool,
        now: OffsetDateTime,
    ) -> Result<SecretString, S, H> {
        let refresh = generate_handle();
        let hash = hash_handle(&refresh);
        let successor = NewToken {
            id: Uuid::now_v7(),
            session,
            hash: &hash,
            expires_at: now + self.policy.idle,
        };
        if recovered {
            self.store
                .collapse(tx, &successor, now)
                .await
                .map_err(SessionError::Store)?;
        } else if !self
            .store
            .rotate(tx, token, &successor, now)
            .await
            .map_err(SessionError::Store)?
        {
            // Under the subject lock nothing else rotates this token; losing the swap means the
            // store does not honour the lock, and minting anyway would fork the session.
            return Err(SessionError::NoSession);
        }
        Ok(refresh)
    }

    /// Ends the session the presented refresh token belongs to. A token that names no session
    /// is not an error: the reader is signed out either way.
    ///
    /// # Errors
    /// [`SessionError::Store`] on a storage failure.
    pub async fn logout(&self, presented: &SecretString, now: OffsetDateTime) -> Result<(), S, H> {
        let hash = hash_handle(presented);
        let mut tx = self.store.begin().await.map_err(SessionError::Store)?;
        let Some(token) = self
            .store
            .find_token(&mut tx, &hash)
            .await
            .map_err(SessionError::Store)?
        else {
            return Ok(());
        };
        let Some(subject) = H::Subject::from_ref(&token.subject) else {
            return Ok(());
        };
        self.store
            .lock_subject(&mut tx, &token.subject)
            .await
            .map_err(SessionError::Store)?;
        self.end(tx, &subject, token.session, EndReason::Logout, now)
            .await
    }

    /// Ends one of `subject`'s sessions in the host's transaction; a session that is not
    /// `subject`'s, or has already ended, ends nothing. One that ends runs
    /// [`Host::end_credentials`] in the same transaction. Pass the result to [`Sessions::finish`]
    /// after committing.
    ///
    /// # Errors
    /// The store's error, or the host's from [`Host::end_credentials`].
    pub async fn end_session(
        &self,
        tx: &mut S::Tx,
        subject: &H::Subject,
        session: Uuid,
        reason: EndReason,
        now: OffsetDateTime,
    ) -> std::result::Result<Ended, S::Error> {
        let subject_ref = subject.to_ref();
        self.store.lock_subject(tx, &subject_ref).await?;
        let ended = match self.store.session(tx, session).await? {
            Some(row) if row.subject == subject_ref => {
                self.store.end_session(tx, session, &reason, now).await?
            }
            _ => false,
        };
        if ended {
            self.host.end_credentials(tx, subject).await?;
        }
        Ok(Ended {
            subject: subject_ref.into_owned(),
            sessions: if ended { vec![session] } else { Vec::new() },
            reason,
        })
    }

    /// Ends every session of `subject` and makes its outstanding access tokens stale, in the
    /// host's transaction: for a password change or reset, an email change, an operator's
    /// sign-out, an erasure. Runs [`Host::end_credentials`] in the same transaction. Pass the
    /// result to [`Sessions::finish`] after committing.
    ///
    /// # Errors
    /// The store's error, or the host's from [`Host::end_credentials`].
    pub async fn end_all(
        &self,
        tx: &mut S::Tx,
        subject: &H::Subject,
        reason: EndReason,
        now: OffsetDateTime,
    ) -> std::result::Result<Ended, S::Error> {
        let subject_ref = subject.to_ref();
        self.store.lock_subject(tx, &subject_ref).await?;
        let sessions = self.store.end_all(tx, &subject_ref, &reason, now).await?;
        // Even with no session left: a credential can outlive the session that minted it.
        self.host.end_credentials(tx, subject).await?;
        Ok(Ended {
            subject: subject_ref.into_owned(),
            sessions,
            reason,
        })
    }

    /// Audits each session a host's transaction ended, once it has committed.
    pub async fn finish(&self, ended: Ended) {
        let Ended {
            subject,
            sessions,
            reason,
        } = ended;
        for session in sessions {
            self.host
                .audit(AuditEvent::SessionEnded {
                    subject: subject.clone(),
                    session,
                    reason: reason.clone(),
                })
                .await;
        }
    }

    /// Settles in storage what the revocation cache would have for an access token of `subject`
    /// in `session` minted at `epoch`, for a token the cache cannot vouch for
    /// ([`crate::Verdict::Degraded`]).
    ///
    /// A session that is gone, ended, past its absolute limit or someone else's is
    /// [`Standing::SessionEnded`]; that wins over [`Standing::Stale`], as in the cache.
    ///
    /// # Errors
    /// The store's error.
    pub async fn confirm(
        &self,
        tx: &mut S::Tx,
        subject: &H::Subject,
        session: Uuid,
        epoch: i64,
        now: OffsetDateTime,
    ) -> std::result::Result<Standing, S::Error> {
        let subject_ref = subject.to_ref();
        let live = self.store.session(tx, session).await?.is_some_and(|row| {
            row.subject == subject_ref
                && row.state.revoked_at.is_none()
                && row.state.absolute_expires_at > now
        });
        if !live {
            return Ok(Standing::SessionEnded);
        }
        if self.store.epoch(tx, &subject_ref).await? > epoch {
            return Ok(Standing::Stale);
        }
        Ok(Standing::Current)
    }

    /// `subject`'s sessions that can still be renewed, newest first.
    ///
    /// # Errors
    /// The store's error.
    pub async fn list(
        &self,
        subject: &H::Subject,
        now: OffsetDateTime,
    ) -> std::result::Result<Vec<SessionInfo>, S::Error> {
        let mut tx = self.store.begin().await?;
        let sessions = self.store.list(&mut tx, &subject.to_ref(), now).await?;
        self.store.commit(tx).await?;
        Ok(sessions)
    }

    /// Ends `session`, commits, and reports it.
    async fn end(
        &self,
        mut tx: S::Tx,
        subject: &H::Subject,
        session: Uuid,
        reason: EndReason,
        now: OffsetDateTime,
    ) -> Result<(), S, H> {
        let ended = self
            .store
            .end_session(&mut tx, session, &reason, now)
            .await
            .map_err(SessionError::Store)?;
        if ended {
            self.host
                .end_credentials(&mut tx, subject)
                .await
                .map_err(SessionError::Store)?;
        }
        self.store.commit(tx).await.map_err(SessionError::Store)?;
        if ended {
            self.host
                .audit(AuditEvent::SessionEnded {
                    subject: subject.to_ref().into_owned(),
                    session,
                    reason,
                })
                .await;
        }
        Ok(())
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "each is a distinct input to the minted pair"
    )]
    async fn mint(
        &self,
        subject_ref: &str,
        session: Uuid,
        epoch: i64,
        jkt: Option<&str>,
        claims: &H::Claims,
        refresh: SecretString,
        absolute_expires_at: OffsetDateTime,
        now: OffsetDateTime,
    ) -> Result<Minted, S, H> {
        let keys = self.keys.load();
        let access = mint(
            &keys,
            &crate::MintRequest {
                subject: subject_ref,
                session,
                epoch,
                jkt,
                claims,
                ttl: self.policy.access_ttl,
            },
            now,
        )
        .await
        .map_err(SessionError::Mint)?;
        Ok(Minted {
            access,
            expires_in: self.policy.access_ttl,
            refresh,
            refresh_max_age: self.policy.idle.min(absolute_expires_at - now),
            session,
            jkt: jkt.map(str::to_owned),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{AccessTokenType, Minted};
    use secrecy::SecretString;
    use time::Duration;
    use uuid::Uuid;

    fn minted(jkt: Option<&str>) -> Minted {
        Minted {
            access: SecretString::from("access"),
            expires_in: Duration::minutes(15),
            refresh: SecretString::from("refresh"),
            refresh_max_age: Duration::days(30),
            session: Uuid::nil(),
            jkt: jkt.map(str::to_owned),
        }
    }

    /// A host announcing every token as `DPoP` from a literal labels an unbound token `DPoP` too,
    /// hiding the downgrade RFC 9449 §5 lets a client detect.
    #[test]
    fn the_token_type_follows_the_binding() {
        assert_eq!(minted(Some("jkt")).token_type(), AccessTokenType::Dpop);
        assert_eq!(minted(None).token_type(), AccessTokenType::Bearer);
        assert_eq!(AccessTokenType::Dpop.as_str(), "DPoP");
        assert_eq!(AccessTokenType::Bearer.as_str(), "Bearer");
    }
}
