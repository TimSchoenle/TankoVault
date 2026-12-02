//! An in-memory [`Store`] for the session tests: each transaction works on a copy of the state
//! and commit writes it back, so an uncommitted transaction leaves nothing behind.

use super::store::{EndReason, NewSession, NewToken, SessionInfo, SessionRow, Store, TokenRow};
use crate::device::DeviceLabel;
use crate::refresh::{SessionState, TokenState};
use std::collections::HashMap;
use std::future::{Future, ready};
use std::sync::{Arc, Mutex, PoisonError};
use time::OffsetDateTime;
use uuid::Uuid;

#[derive(Debug, Clone)]
pub(super) struct Session {
    pub(super) subject: String,
    pub(super) jkt: Option<String>,
    pub(super) device: Option<DeviceLabel>,
    pub(super) created_at: OffsetDateTime,
    pub(super) absolute_expires_at: OffsetDateTime,
    pub(super) last_refreshed_at: OffsetDateTime,
    pub(super) revoked_at: Option<OffsetDateTime>,
    pub(super) reason: Option<EndReason>,
}

#[derive(Debug, Clone)]
pub(super) struct Token {
    pub(super) id: Uuid,
    pub(super) session: Uuid,
    pub(super) hash: String,
    pub(super) expires_at: OffsetDateTime,
    pub(super) revoked_at: Option<OffsetDateTime>,
    pub(super) replaced_by: Option<Uuid>,
}

#[derive(Debug, Clone, Default)]
pub(super) struct State {
    pub(super) sessions: HashMap<Uuid, Session>,
    pub(super) tokens: Vec<Token>,
    pub(super) epochs: HashMap<String, i64>,
}

#[derive(Clone, Default)]
pub(super) struct MemoryStore {
    pub(super) state: Arc<Mutex<State>>,
}

impl MemoryStore {
    pub(super) fn snapshot(&self) -> State {
        self.state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

pub(super) struct Tx {
    state: State,
}

#[derive(Debug, thiserror::Error)]
#[error("memory store failure")]
pub(super) struct Never;

/// The operations, on a transaction's copy of the state. Synchronous: the store's futures are
/// already complete when returned.
impl State {
    fn token_row(&self, hash: &str) -> Option<TokenRow> {
        self.tokens.iter().find(|t| t.hash == hash).and_then(|t| {
            let successor_live = t.replaced_by.is_some_and(|next| {
                self.tokens
                    .iter()
                    .any(|other| other.id == next && other.revoked_at.is_none())
            });
            self.sessions.get(&t.session).map(|s| TokenRow {
                id: t.id,
                session: t.session,
                subject: s.subject.clone(),
                state: TokenState {
                    revoked_at: t.revoked_at,
                    replaced_by: t.replaced_by,
                    successor_live,
                    expires_at: t.expires_at,
                },
            })
        })
    }

    fn session_row(&self, id: Uuid) -> Option<SessionRow> {
        let has_live_token = self
            .tokens
            .iter()
            .any(|t| t.session == id && t.revoked_at.is_none());
        self.sessions.get(&id).map(|s| SessionRow {
            id,
            subject: s.subject.clone(),
            jkt: s.jkt.clone(),
            state: SessionState {
                revoked_at: s.revoked_at,
                absolute_expires_at: s.absolute_expires_at,
                last_refreshed_at: s.last_refreshed_at,
                has_live_token,
            },
        })
    }

    fn create(&mut self, session: &NewSession<'_>) {
        self.sessions.insert(
            session.id,
            Session {
                subject: session.subject.to_owned(),
                jkt: session.jkt.map(str::to_owned),
                device: session.device,
                created_at: session.now,
                absolute_expires_at: session.absolute_expires_at,
                last_refreshed_at: session.now,
                revoked_at: None,
                reason: None,
            },
        );
    }

    fn insert(&mut self, token: &NewToken<'_>) {
        self.tokens.push(Token {
            id: token.id,
            session: token.session,
            hash: token.hash.to_owned(),
            expires_at: token.expires_at,
            revoked_at: None,
            replaced_by: None,
        });
    }

    fn touch(&mut self, session: Uuid, now: OffsetDateTime) {
        if let Some(session) = self.sessions.get_mut(&session) {
            session.last_refreshed_at = now;
        }
    }

    fn rotate(&mut self, old: Uuid, successor: &NewToken<'_>, now: OffsetDateTime) -> bool {
        let Some(token) = self
            .tokens
            .iter_mut()
            .find(|t| t.id == old && t.revoked_at.is_none())
        else {
            return false;
        };
        token.revoked_at = Some(now);
        token.replaced_by = Some(successor.id);
        self.insert(successor);
        self.touch(successor.session, now);
        true
    }

    fn collapse(&mut self, successor: &NewToken<'_>, now: OffsetDateTime) {
        for token in &mut self.tokens {
            if token.session == successor.session && token.revoked_at.is_none() {
                token.revoked_at = Some(now);
                token.replaced_by = Some(successor.id);
            }
        }
        self.insert(successor);
        self.touch(successor.session, now);
    }

    fn end(&mut self, id: Uuid, reason: EndReason, now: OffsetDateTime) -> bool {
        let Some(session) = self.sessions.get_mut(&id) else {
            return false;
        };
        if session.revoked_at.is_some() {
            return false;
        }
        session.revoked_at = Some(now);
        session.reason = Some(reason);
        for token in &mut self.tokens {
            if token.session == id && token.revoked_at.is_none() {
                token.revoked_at = Some(now);
            }
        }
        true
    }

    fn end_all(&mut self, subject: &str, reason: EndReason, now: OffsetDateTime) -> u64 {
        let ids: Vec<Uuid> = self
            .sessions
            .iter()
            .filter(|(_, s)| s.subject == subject && s.revoked_at.is_none())
            .map(|(id, _)| *id)
            .collect();
        for id in &ids {
            self.end(*id, reason, now);
        }
        *self.epochs.entry(subject.to_owned()).or_insert(1) += 1;
        ids.len() as u64
    }

    fn list(&self, subject: &str, now: OffsetDateTime) -> Vec<SessionInfo> {
        let mut live: Vec<SessionInfo> = self
            .sessions
            .iter()
            .filter(|(_, s)| {
                s.subject == subject && s.revoked_at.is_none() && s.absolute_expires_at > now
            })
            .map(|(id, s)| SessionInfo {
                id: *id,
                created_at: s.created_at,
                last_refreshed_at: s.last_refreshed_at,
                absolute_expires_at: s.absolute_expires_at,
                device: s.device,
            })
            .collect();
        live.sort_by_key(|s| std::cmp::Reverse(s.created_at));
        live
    }
}

impl Store for MemoryStore {
    type Tx = Tx;
    type Error = Never;

    fn begin(&self) -> impl Future<Output = Result<Tx, Never>> + Send {
        ready(Ok(Tx {
            state: self.snapshot(),
        }))
    }

    fn commit(&self, tx: Tx) -> impl Future<Output = Result<(), Never>> + Send {
        *self.state.lock().unwrap_or_else(PoisonError::into_inner) = tx.state;
        ready(Ok(()))
    }

    fn lock_subject(
        &self,
        tx: &mut Tx,
        subject: &str,
    ) -> impl Future<Output = Result<i64, Never>> + Send {
        ready(Ok(*tx.state.epochs.entry(subject.to_owned()).or_insert(1)))
    }

    fn find_token(
        &self,
        tx: &mut Tx,
        hash: &str,
    ) -> impl Future<Output = Result<Option<TokenRow>, Never>> + Send {
        ready(Ok(tx.state.token_row(hash)))
    }

    fn session(
        &self,
        tx: &mut Tx,
        id: Uuid,
    ) -> impl Future<Output = Result<Option<SessionRow>, Never>> + Send {
        ready(Ok(tx.state.session_row(id)))
    }

    fn create_session(
        &self,
        tx: &mut Tx,
        session: &NewSession<'_>,
    ) -> impl Future<Output = Result<(), Never>> + Send {
        tx.state.create(session);
        ready(Ok(()))
    }

    fn insert_token(
        &self,
        tx: &mut Tx,
        token: &NewToken<'_>,
    ) -> impl Future<Output = Result<(), Never>> + Send {
        tx.state.insert(token);
        ready(Ok(()))
    }

    fn rotate(
        &self,
        tx: &mut Tx,
        old: Uuid,
        successor: &NewToken<'_>,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<bool, Never>> + Send {
        ready(Ok(tx.state.rotate(old, successor, now)))
    }

    fn collapse(
        &self,
        tx: &mut Tx,
        successor: &NewToken<'_>,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<(), Never>> + Send {
        tx.state.collapse(successor, now);
        ready(Ok(()))
    }

    fn end_session(
        &self,
        tx: &mut Tx,
        id: Uuid,
        reason: EndReason,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<bool, Never>> + Send {
        ready(Ok(tx.state.end(id, reason, now)))
    }

    fn end_all(
        &self,
        tx: &mut Tx,
        subject: &str,
        reason: EndReason,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<u64, Never>> + Send {
        ready(Ok(tx.state.end_all(subject, reason, now)))
    }

    fn list(
        &self,
        tx: &mut Tx,
        subject: &str,
        now: OffsetDateTime,
    ) -> impl Future<Output = Result<Vec<SessionInfo>, Never>> + Send {
        ready(Ok(tx.state.list(subject, now)))
    }
}
