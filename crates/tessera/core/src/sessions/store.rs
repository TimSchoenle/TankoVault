//! What the session system needs from storage, and what it hands back.

use crate::device::DeviceLabel;
use crate::refresh::{SessionState, TokenState};
use std::borrow::Cow;
use std::future::Future;
use time::OffsetDateTime;
use uuid::Uuid;

/// Why a session ended; stored with it and reported in its audit record.
///
/// Tessera ends sessions for the first four reasons itself; every other end is the host's, under
/// a [`HostReason`] it names.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum EndReason {
    /// The reader signed out.
    Logout,
    /// A rotated refresh token was presented again.
    ReuseDetected,
    /// The host refused the subject at a refresh (suspended, erasing).
    Refused,
    /// A refresh came with a proof from another key than the session's.
    DpopKeyMismatch,
    /// A reason the host defines: a password change, an operator's revocation.
    Host(HostReason),
}

const OWN_TOKENS: [&str; 4] = ["logout", "reuse_detected", "refused", "dpop_key_mismatch"];

impl EndReason {
    /// The stored token.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Logout => OWN_TOKENS[0],
            Self::ReuseDetected => OWN_TOKENS[1],
            Self::Refused => OWN_TOKENS[2],
            Self::DpopKeyMismatch => OWN_TOKENS[3],
            Self::Host(reason) => reason.as_str(),
        }
    }

    /// Parses a stored token; any well-formed token that is not tessera's own is the host's.
    #[must_use]
    pub fn parse(stored: &str) -> Option<Self> {
        match stored {
            "logout" => Some(Self::Logout),
            "reuse_detected" => Some(Self::ReuseDetected),
            "refused" => Some(Self::Refused),
            "dpop_key_mismatch" => Some(Self::DpopKeyMismatch),
            other => HostReason::new(other.to_owned()).ok().map(Self::Host),
        }
    }
}

impl From<HostReason> for EndReason {
    fn from(reason: HostReason) -> Self {
        Self::Host(reason)
    }
}

/// A host-defined end reason: 1 to 64 bytes of `a-z`, `0-9` and `_`, starting with a letter, and
/// not one of tessera's own tokens.
///
/// The format is what both backends' schemas accept, so a reason that constructs also stores, and
/// stays safe to log and to match on.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct HostReason(Cow<'static, str>);

/// A token [`HostReason::new`] refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error(
    "an end reason is 1 to 64 bytes of a-z, 0-9 and _, starts with a letter, and is not tessera's own"
)]
pub struct InvalidReason;

impl HostReason {
    /// A reason from a constant; an invalid token fails to compile when used in a `const`.
    ///
    /// # Panics
    /// When `token` is not a valid reason.
    #[must_use]
    pub const fn from_static(token: &'static str) -> Self {
        assert!(valid_host_token(token), "invalid end reason");
        Self(Cow::Borrowed(token))
    }

    /// A reason built at run time.
    ///
    /// # Errors
    /// [`InvalidReason`] when `token` is not a valid reason.
    pub fn new(token: String) -> Result<Self, InvalidReason> {
        if valid_host_token(&token) {
            Ok(Self(Cow::Owned(token)))
        } else {
            Err(InvalidReason)
        }
    }

    /// The stored token.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

const fn valid_host_token(token: &str) -> bool {
    let bytes = token.as_bytes();
    if bytes.is_empty() || bytes.len() > 64 || !bytes[0].is_ascii_lowercase() {
        return false;
    }
    let mut i = 1;
    while i < bytes.len() {
        let b = bytes[i];
        if !(b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_') {
            return false;
        }
        i += 1;
    }
    // Reserved, or a stored host reason would read back as tessera's own.
    let mut own = 0;
    while own < OWN_TOKENS.len() {
        if bytes_eq(bytes, OWN_TOKENS[own].as_bytes()) {
            return false;
        }
        own += 1;
    }
    true
}

const fn bytes_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut i = 0;
    while i < a.len() {
        if a[i] != b[i] {
            return false;
        }
        i += 1;
    }
    true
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
        reason: &EndReason,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<bool, Self::Error>> + Send;

    /// Ends every live session of `subject` and bumps its epoch, returning the sessions it ended.
    fn end_all(
        &self,
        tx: &mut Self::Tx,
        subject: &str,
        reason: &EndReason,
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
    use super::{EndReason, HostReason, InvalidReason};

    #[test]
    fn every_reason_round_trips_through_its_stored_token() {
        for reason in [
            EndReason::Logout,
            EndReason::ReuseDetected,
            EndReason::Refused,
            EndReason::DpopKeyMismatch,
            EndReason::Host(HostReason::from_static("password_changed")),
            EndReason::Host(HostReason::from_static("a")),
        ] {
            assert_eq!(EndReason::parse(reason.as_str()), Some(reason));
        }
    }

    /// A host reason spelled like tessera's own would read back as tessera's, and one the
    /// schemas refuse would fail only at the write.
    #[test]
    fn a_host_reason_must_be_storable_and_not_tessera_own() {
        for token in [
            "",
            "logout",
            "refused",
            "Upper",
            "1st",
            "_x",
            "with-dash",
            "with space",
            "ü",
            &"a".repeat(65),
        ] {
            assert_eq!(
                HostReason::new(token.to_owned()),
                Err(InvalidReason),
                "{token:?}"
            );
            assert_eq!(
                EndReason::parse(token).filter(|r| matches!(r, EndReason::Host(_))),
                None
            );
        }
        assert!(HostReason::new("a".repeat(64)).is_ok());
    }
}
