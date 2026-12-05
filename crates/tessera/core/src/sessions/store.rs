//! What the session system needs from storage, and what it hands back.

use crate::device::DeviceLabel;
use crate::refresh::{SessionState, TokenState};
use std::future::Future;
use time::OffsetDateTime;
use uuid::Uuid;

/// Why a session ended; stored with it and reported in its audit record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EndReason {
    /// The reader signed out.
    Logout,
    /// The reader revoked it from their session list.
    UserRevoked,
    /// An operator revoked it.
    AdminRevoked,
    /// The password was changed.
    PasswordChanged,
    /// The password was reset.
    PasswordReset,
    /// The email address was changed.
    EmailChanged,
    /// A rotated refresh token was presented again.
    ReuseDetected,
    /// The host refused the subject (suspended, erasing).
    Refused,
    /// The subject is being erased.
    Erasure,
    /// A refresh came with a proof from another key than the session's.
    DpopKeyMismatch,
}

impl EndReason {
    /// The stored token.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Logout => "logout",
            Self::UserRevoked => "user_revoked",
            Self::AdminRevoked => "admin_revoked",
            Self::PasswordChanged => "password_changed",
            Self::PasswordReset => "password_reset",
            Self::EmailChanged => "email_changed",
            Self::ReuseDetected => "reuse_detected",
            Self::Refused => "refused",
            Self::Erasure => "erasure",
            Self::DpopKeyMismatch => "dpop_key_mismatch",
        }
    }

    /// Parses a stored token.
    #[must_use]
    pub fn parse(stored: &str) -> Option<Self> {
        [
            Self::Logout,
            Self::UserRevoked,
            Self::AdminRevoked,
            Self::PasswordChanged,
            Self::PasswordReset,
            Self::EmailChanged,
            Self::ReuseDetected,
            Self::Refused,
            Self::Erasure,
            Self::DpopKeyMismatch,
        ]
        .into_iter()
        .find(|reason| reason.as_str() == stored)
    }
}

/// A session to create.
#[derive(Debug, Clone)]
pub struct NewSession<'a> {
    /// Its id.
    pub id: Uuid,
    /// Whose it is.
    pub subject: &'a str,
    /// The proof key it is bound to, if any.
    pub jkt: Option<&'a str>,
    /// The device it was started from.
    pub device: Option<DeviceLabel>,
    /// When it ends however active it is.
    pub absolute_expires_at: OffsetDateTime,
    /// When it began.
    pub now: OffsetDateTime,
}

/// A refresh token to store, as its digest.
#[derive(Debug, Clone)]
pub struct NewToken<'a> {
    /// Its id.
    pub id: Uuid,
    /// The session it belongs to.
    pub session: Uuid,
    /// Its digest ([`crate::opaque::hash_handle`]).
    pub hash: &'a str,
    /// When it expires: the idle limit from now.
    pub expires_at: OffsetDateTime,
}

/// A stored refresh token.
#[derive(Debug, Clone)]
pub struct TokenRow {
    /// Its id.
    pub id: Uuid,
    /// The session it belongs to.
    pub session: Uuid,
    /// The session's subject.
    pub subject: String,
    /// Its revocation state.
    pub state: TokenState,
}

/// A stored session.
#[derive(Debug, Clone)]
pub struct SessionRow {
    /// Its id.
    pub id: Uuid,
    /// Whose it is.
    pub subject: String,
    /// The proof key it is bound to, if any.
    pub jkt: Option<String>,
    /// Its lifetime state.
    pub state: SessionState,
}

/// A live session, as its owner's session list shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionInfo {
    /// Its id, stable across rotations.
    pub id: Uuid,
    /// When it began.
    pub created_at: OffsetDateTime,
    /// When it was last refreshed.
    pub last_refreshed_at: OffsetDateTime,
    /// When it ends however active it is.
    pub absolute_expires_at: OffsetDateTime,
    /// When it stops being renewable: the expiry of its latest live refresh token, cut short by
    /// its absolute limit.
    pub renewable_until: OffsetDateTime,
    /// The device it was started from.
    pub device: Option<DeviceLabel>,
}

/// Storage for sessions, refresh tokens and subject epochs.
///
/// Every method that takes a transaction runs in it; the caller commits. Dropping a transaction
/// without committing must roll it back.
pub trait Store: Send + Sync {
    /// A transaction.
    type Tx: Send;
    /// A storage failure.
    type Error: std::error::Error + Send + Sync + 'static;

    /// Opens a transaction.
    fn begin(&self) -> impl Future<Output = Result<Self::Tx, Self::Error>> + Send;

    /// Commits `tx`.
    fn commit(&self, tx: Self::Tx) -> impl Future<Output = Result<(), Self::Error>> + Send;

    /// Locks `subject` until the transaction ends, returning its current epoch.
    ///
    /// Taken before reading anything a mint depends on: an epoch bump waits for the lock, so a
    /// token minted under it is either current or stale the moment the bump commits, never a
    /// stale token that looks current. A host must lock its own rows first, then this.
    fn lock_subject(
        &self,
        tx: &mut Self::Tx,
        subject: &str,
    ) -> impl Future<Output = Result<i64, Self::Error>> + Send;

    /// `subject`'s current epoch, `1` when nothing has bumped it, read without locking it.
    ///
    /// For confirming a token the cache cannot vouch for: unlike [`Self::lock_subject`] it writes
    /// nothing, so a degraded cache does not turn every request into a write.
    fn epoch(
        &self,
        tx: &mut Self::Tx,
        subject: &str,
    ) -> impl Future<Output = Result<i64, Self::Error>> + Send;

    /// The token whose digest is `hash`.
    fn find_token(
        &self,
        tx: &mut Self::Tx,
        hash: &str,
    ) -> impl Future<Output = Result<Option<TokenRow>, Self::Error>> + Send;

    /// The session `id`.
    fn session(
        &self,
        tx: &mut Self::Tx,
        id: Uuid,
    ) -> impl Future<Output = Result<Option<SessionRow>, Self::Error>> + Send;

    /// Creates a session.
    fn create_session(
        &self,
        tx: &mut Self::Tx,
        session: &NewSession<'_>,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send;

    /// Stores a refresh token.
    fn insert_token(
        &self,
        tx: &mut Self::Tx,
        token: &NewToken<'_>,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send;

    /// Revokes `old` as rotated into `successor`, stores `successor` and records the refresh.
    /// `false` if `old` was no longer live.
    fn rotate(
        &self,
        tx: &mut Self::Tx,
        old: Uuid,
        successor: &NewToken<'_>,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<bool, Self::Error>> + Send;

    /// Revokes every live token of the session **without** a successor link, stores `successor`
    /// and records the refresh: the recovery from a raced rotation, leaving one live token. The
    /// revoked tokens must not read as rotated, or one of them could be recovered in turn.
    fn collapse(
        &self,
        tx: &mut Self::Tx,
        successor: &NewToken<'_>,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<(), Self::Error>> + Send;

    /// Ends the session and revokes its tokens. `false` if it had already ended.
    fn end_session(
        &self,
        tx: &mut Self::Tx,
        id: Uuid,
        reason: EndReason,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<bool, Self::Error>> + Send;

    /// Ends every live session of `subject` and bumps its epoch, returning the sessions it ended.
    fn end_all(
        &self,
        tx: &mut Self::Tx,
        subject: &str,
        reason: EndReason,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Vec<Uuid>, Self::Error>> + Send;

    /// `subject`'s sessions that can still be renewed at `now`: not ended, holding a live
    /// refresh token that has not expired, and short of their absolute limit; newest first.
    fn list(
        &self,
        tx: &mut Self::Tx,
        subject: &str,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Vec<SessionInfo>, Self::Error>> + Send;
}

#[cfg(test)]
mod tests {
    use super::EndReason;

    #[test]
    fn every_reason_round_trips_through_its_stored_token() {
        for reason in [
            EndReason::Logout,
            EndReason::UserRevoked,
            EndReason::AdminRevoked,
            EndReason::PasswordChanged,
            EndReason::PasswordReset,
            EndReason::EmailChanged,
            EndReason::ReuseDetected,
            EndReason::Refused,
            EndReason::Erasure,
            EndReason::DpopKeyMismatch,
        ] {
            assert_eq!(EndReason::parse(reason.as_str()), Some(reason));
        }
        assert_eq!(EndReason::parse("unknown"), None);
    }
}
