//! [`Store`] in memory.

use crate::state::State;
use std::collections::HashMap;
use std::future::{Future, ready};
use std::sync::{Arc, PoisonError, RwLock};
use tessera_core::{
    EndReason, Event, NewSession, NewToken, SessionInfo, SessionRow, Store, TokenRow,
};
use tessera_feed::Message;
use time::OffsetDateTime;
use tokio::sync::{Mutex, OwnedMutexGuard, broadcast};

/// Claimed `DPoP` proofs and when each claim lapses.
#[derive(Default)]
pub(crate) struct Claims {
    pub(crate) map: HashMap<[u8; 32], OffsetDateTime>,
    /// The size at which the next sweep of expired claims runs.
    pub(crate) sweep_at: usize,
}
use uuid::Uuid;

/// How many hints a slow subscriber may fall behind before it is told it lost the feed.
const HINT_BACKLOG: usize = 1_024;

/// A storage failure: a write the database backends would refuse as a constraint violation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum MemoryStoreError {
    /// A token id or digest already stored, or a token for a session that does not exist.
    #[error("the refresh token conflicts with one already stored")]
    TokenConflict,
}

/// The session store, shared by cloning.
///
/// **One transaction at a time.** [`Store::begin`] takes the store's transaction lock and the
/// transaction holds it until it is committed or dropped, so transactions run serially: the
/// subject lock every mint takes, and the host-rows-then-subject order, hold trivially. A
/// transaction works on a copy of the committed data, so dropping it without committing leaves
/// nothing behind. The copy is the whole store: fine for the session counts of one process, not
/// for millions of rows. Reads by the change source never wait for a transaction: they see the
/// committed data, which only a commit replaces.
///
/// Never begin a second transaction while holding one on the same task: it waits for the first
/// forever. [`Self::bump_epoch`] and [`Self::forget_subject`] therefore take the caller's
/// transaction.
#[derive(Clone)]
pub struct MemoryStore {
    transactions: Arc<Mutex<()>>,
    committed: Arc<RwLock<State>>,
    claims: Arc<std::sync::Mutex<Claims>>,
    hints: broadcast::Sender<Message>,
}

impl Default for MemoryStore {
    fn default() -> Self {
        Self::new()
    }
}

impl std::fmt::Debug for MemoryStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MemoryStore").finish_non_exhaustive()
    }
}

/// A transaction: the store's lock, a working copy, and the hints to send once it commits.
pub struct MemoryTx {
    turn: OwnedMutexGuard<()>,
    pub(crate) work: State,
    hints: Vec<Event>,
}

impl MemoryTx {
    pub(crate) fn hint(&mut self, event: Event) {
        self.hints.push(event);
    }
}

impl MemoryStore {
    /// An empty store.
    #[must_use]
    pub fn new() -> Self {
        Self {
            transactions: Arc::new(Mutex::new(())),
            committed: Arc::new(RwLock::new(State::default())),
            claims: Arc::default(),
            hints: broadcast::channel(HINT_BACKLOG).0,
        }
    }

    /// Moves `subject` to its next epoch in `tx`, returning it: the host's call whenever
    /// something a token's claims depend on changes. Announced to the change feed on commit.
    pub fn bump_epoch(&self, tx: &mut MemoryTx, subject: &str) -> i64 {
        let event = tx.work.bump(subject, OffsetDateTime::now_utc());
        let epoch = match &event {
            Event::Epoch { epoch, .. } => *epoch,
            Event::SessionEnded { .. } | Event::SubjectGone { .. } => i64::MAX,
        };
        tx.hint(event);
        epoch
    }

    /// Deletes `subject`'s sessions and makes every token it holds stale for good, in `tx`: the
    /// host's call when it deletes the subject.
    pub fn forget_subject(&self, tx: &mut MemoryTx, subject: &str) {
        let event = tx.work.forget(subject, OffsetDateTime::now_utc());
        tx.hint(event);
    }

    /// Deletes what can no longer change any answer: sessions that ended or passed their absolute
    /// limit before `before`, with their tokens, and refresh tokens revoked or expired before it.
    /// Returns how many sessions and tokens went.
    ///
    /// Choose `before` at least one access-token lifetime ago: an ended session's access tokens
    /// are refused by its record until they expire. Waits for any transaction in progress.
    pub async fn prune(&self, before: OffsetDateTime) -> (u64, u64) {
        let turn = Arc::clone(&self.transactions).lock_owned().await;
        let mut state = self
            .committed
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        let pruned = state.prune(before);
        drop(state);
        drop(turn);
        pruned
    }

    /// Committed live refresh tokens of `session`, for tests and diagnostics.
    #[must_use]
    pub fn live_tokens(&self, session: Uuid) -> usize {
        self.read(|state| state.live_tokens(session))
    }

    /// Why `session` ended, if it has, for tests and diagnostics.
    #[must_use]
    pub fn end_reason(&self, session: Uuid) -> Option<EndReason> {
        self.read(|state| state.sessions.get(&session).and_then(|s| s.reason.clone()))
    }

    pub(crate) fn subscribe(&self) -> broadcast::Receiver<Message> {
        self.hints.subscribe()
    }

    pub(crate) fn announce(&self, message: Message) {
        // No receiver is not a failure: nothing is following yet.
        let _receivers = self.hints.send(message);
    }

    /// Runs `f` on the committed data. A panic while it was held left plain data behind,
    /// nothing half-written that matters: commits replace the whole value at once.
    pub(crate) fn read<T>(&self, f: impl FnOnce(&State) -> T) -> T {
        f(&self
            .committed
            .read()
            .unwrap_or_else(PoisonError::into_inner))
    }

    pub(crate) fn claims<T>(&self, f: impl FnOnce(&mut Claims) -> T) -> T {
        f(&mut self.claims.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

impl Store for MemoryStore {
    type Tx = MemoryTx;
    type Error = MemoryStoreError;

    async fn begin(&self) -> Result<MemoryTx, MemoryStoreError> {
        let turn = Arc::clone(&self.transactions).lock_owned().await;
        let work = self.read(State::clone);
        Ok(MemoryTx {
            turn,
            work,
            hints: Vec::new(),
        })
    }

    fn commit(&self, tx: MemoryTx) -> impl Future<Output = Result<(), MemoryStoreError>> + Send {
        let MemoryTx { turn, work, hints } = tx;
        *self
            .committed
            .write()
            .unwrap_or_else(PoisonError::into_inner) = work;
        drop(turn);
        // After the write and the unlock, as Postgres delivers NOTIFY after commit: a follower
        // that confirms a hint must find the change.
        for hint in hints {
            self.announce(Message::Hint(hint));
        }
        ready(Ok(()))
    }

    fn lock_subject(
        &self,
        tx: &mut MemoryTx,
        subject: &str,
    ) -> impl Future<Output = Result<i64, MemoryStoreError>> + Send {
        ready(Ok(tx.work.epoch(subject, OffsetDateTime::now_utc())))
    }

    fn epoch(
        &self,
        tx: &mut MemoryTx,
        subject: &str,
    ) -> impl Future<Output = Result<i64, MemoryStoreError>> + Send {
        ready(Ok(tx.work.current_epoch(subject)))
    }

    fn find_token(
        &self,
        tx: &mut MemoryTx,
        hash: &str,
    ) -> impl Future<Output = Result<Option<TokenRow>, MemoryStoreError>> + Send {
        ready(Ok(tx.work.token_row(hash)))
    }

    fn session(
        &self,
        tx: &mut MemoryTx,
        id: Uuid,
    ) -> impl Future<Output = Result<Option<SessionRow>, MemoryStoreError>> + Send {
        ready(Ok(tx.work.session_row(id)))
    }

    fn create_session(
        &self,
        tx: &mut MemoryTx,
        session: &NewSession<'_>,
    ) -> impl Future<Output = Result<(), MemoryStoreError>> + Send {
        tx.work.create(session);
        ready(Ok(()))
    }

    fn insert_token(
        &self,
        tx: &mut MemoryTx,
        token: &NewToken<'_>,
    ) -> impl Future<Output = Result<(), MemoryStoreError>> + Send {
        ready(if tx.work.insert(token) {
            Ok(())
        } else {
            Err(MemoryStoreError::TokenConflict)
        })
    }

    fn rotate(
        &self,
        tx: &mut MemoryTx,
        old: Uuid,
        successor: &NewToken<'_>,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<bool, MemoryStoreError>> + Send {
        ready(
            tx.work
                .rotate(old, successor, now)
                .ok_or(MemoryStoreError::TokenConflict),
        )
    }

    fn collapse(
        &self,
        tx: &mut MemoryTx,
        successor: &NewToken<'_>,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<(), MemoryStoreError>> + Send {
        ready(if tx.work.collapse(successor, now) {
            Ok(())
        } else {
            Err(MemoryStoreError::TokenConflict)
        })
    }

    fn end_session(
        &self,
        tx: &mut MemoryTx,
        id: Uuid,
        reason: &EndReason,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<bool, MemoryStoreError>> + Send {
        ready(Ok(end(tx, id, reason, now)))
    }

    fn end_all(
        &self,
        tx: &mut MemoryTx,
        subject: &str,
        reason: &EndReason,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Vec<Uuid>, MemoryStoreError>> + Send {
        let live: Vec<Uuid> = tx
            .work
            .sessions
            .iter()
            .filter(|(_, s)| s.subject == subject && s.revoked_at.is_none())
            .map(|(id, _)| *id)
            .collect();
        for id in &live {
            end(tx, *id, reason, now);
        }
        // Every outstanding access token of the subject becomes stale, not only the sessions'
        // refresh tokens.
        self.bump_epoch(tx, subject);
        ready(Ok(live))
    }

    fn list(
        &self,
        tx: &mut MemoryTx,
        subject: &str,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Vec<SessionInfo>, MemoryStoreError>> + Send {
        ready(Ok(tx.work.list(subject, now)))
    }
}

/// Ends `id` in `tx`, announcing it on commit when it was live.
fn end(tx: &mut MemoryTx, id: Uuid, reason: &EndReason, now: OffsetDateTime) -> bool {
    let ended = tx.work.end(id, reason, now);
    if ended {
        tx.hint(Event::SessionEnded {
            session: id,
            at: now,
        });
    }
    ended
}
