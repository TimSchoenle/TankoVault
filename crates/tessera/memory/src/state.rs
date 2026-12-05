//! The data a [`crate::MemoryStore`] holds, and the operations on it. Synchronous: the store
//! runs them on a transaction's copy.

use std::collections::HashMap;
use tessera_core::{
    DeviceLabel, EndReason, Event, NewSession, NewToken, SessionInfo, SessionRow, SessionState,
    TokenRow, TokenState,
};
use time::OffsetDateTime;
use uuid::Uuid;

#[derive(Debug, Clone)]
pub(crate) struct Session {
    pub(crate) subject: String,
    pub(crate) jkt: Option<String>,
    pub(crate) device: Option<DeviceLabel>,
    pub(crate) created_at: OffsetDateTime,
    pub(crate) absolute_expires_at: OffsetDateTime,
    pub(crate) last_refreshed_at: OffsetDateTime,
    pub(crate) revoked_at: Option<OffsetDateTime>,
    pub(crate) reason: Option<EndReason>,
    pub(crate) tokens: Vec<Uuid>,
}

#[derive(Debug, Clone)]
pub(crate) struct Token {
    pub(crate) session: Uuid,
    pub(crate) expires_at: OffsetDateTime,
    pub(crate) revoked_at: Option<OffsetDateTime>,
    pub(crate) replaced_by: Option<Uuid>,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Epoch {
    pub(crate) value: i64,
    pub(crate) bumped_at: OffsetDateTime,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct State {
    pub(crate) sessions: HashMap<Uuid, Session>,
    pub(crate) tokens: HashMap<Uuid, Token>,
    pub(crate) by_hash: HashMap<String, Uuid>,
    pub(crate) epochs: HashMap<String, Epoch>,
}

impl State {
    pub(crate) fn epoch(&mut self, subject: &str, now: OffsetDateTime) -> i64 {
        self.epochs
            .entry(subject.to_owned())
            .or_insert(Epoch {
                value: 1,
                bumped_at: now,
            })
            .value
    }

    /// `subject`'s epoch, `1` when nothing has bumped it, recording nothing.
    pub(crate) fn current_epoch(&self, subject: &str) -> i64 {
        self.epochs.get(subject).map_or(1, |epoch| epoch.value)
    }

    /// Moves `subject` to its next epoch, as `tessera.bump_epoch` does.
    pub(crate) fn bump(&mut self, subject: &str, now: OffsetDateTime) -> Event {
        let epoch = self
            .epochs
            .entry(subject.to_owned())
            .and_modify(|e| {
                e.value = e.value.saturating_add(1);
                e.bumped_at = now;
            })
            .or_insert(Epoch {
                value: 2,
                bumped_at: now,
            });
        Event::Epoch {
            subject: subject.to_owned(),
            epoch: epoch.value,
            at: now,
        }
    }

    /// Ends `subject` for good, as `tessera.forget_subject` does: its sessions go and its epoch
    /// becomes unreachable.
    pub(crate) fn forget(&mut self, subject: &str, now: OffsetDateTime) -> Event {
        self.epochs.insert(
            subject.to_owned(),
            Epoch {
                value: i64::MAX,
                bumped_at: now,
            },
        );
        let gone: Vec<Uuid> = self
            .sessions
            .iter()
            .filter(|(_, s)| s.subject == subject)
            .map(|(id, _)| *id)
            .collect();
        for id in gone {
            if let Some(session) = self.sessions.remove(&id) {
                for token in session.tokens {
                    self.tokens.remove(&token);
                }
            }
        }
        self.by_hash.retain(|_, id| self.tokens.contains_key(id));
        Event::SubjectGone {
            subject: subject.to_owned(),
            at: now,
        }
    }

    /// Deletes sessions that ended or passed their absolute limit before `before`, with their
    /// tokens, and tokens that expired before it; returns how many sessions and tokens went.
    ///
    /// A live session's rotated token stays until it expires: its replay is what reuse detection
    /// ends the session on.
    pub(crate) fn prune(&mut self, before: OffsetDateTime) -> (u64, u64) {
        let sessions_before = self.sessions.len();
        let tokens_before = self.tokens.len();
        let ended: Vec<Uuid> = self
            .sessions
            .iter()
            .filter(|(_, s)| {
                s.revoked_at.is_some_and(|at| at < before) || s.absolute_expires_at < before
            })
            .map(|(id, _)| *id)
            .collect();
        for id in ended {
            if let Some(session) = self.sessions.remove(&id) {
                for token in session.tokens {
                    self.tokens.remove(&token);
                }
            }
        }
        self.tokens.retain(|_, t| t.expires_at >= before);
        let tokens = &self.tokens;
        for session in self.sessions.values_mut() {
            session.tokens.retain(|id| tokens.contains_key(id));
        }
        self.by_hash.retain(|_, id| tokens.contains_key(id));
        (
            (sessions_before - self.sessions.len()) as u64,
            (tokens_before - self.tokens.len()) as u64,
        )
    }

    pub(crate) fn token_row(&self, hash: &str) -> Option<TokenRow> {
        let id = *self.by_hash.get(hash)?;
        let token = self.tokens.get(&id)?;
        let session = self.sessions.get(&token.session)?;
        let successor_live = token.replaced_by.is_some_and(|next| {
            self.tokens
                .get(&next)
                .is_some_and(|next| next.revoked_at.is_none())
        });
        Some(TokenRow {
            id,
            session: token.session,
            subject: session.subject.clone(),
            state: TokenState {
                revoked_at: token.revoked_at,
                replaced_by: token.replaced_by,
                successor_live,
                expires_at: token.expires_at,
            },
        })
    }

    pub(crate) fn live_tokens(&self, session: Uuid) -> usize {
        self.sessions.get(&session).map_or(0, |s| {
            s.tokens
                .iter()
                .filter(|id| self.tokens.get(id).is_some_and(|t| t.revoked_at.is_none()))
                .count()
        })
    }

    pub(crate) fn session_row(&self, id: Uuid) -> Option<SessionRow> {
        let has_live_token = self.live_tokens(id) > 0;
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

    pub(crate) fn create(&mut self, session: &NewSession<'_>) {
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
                tokens: Vec::new(),
            },
        );
    }

    /// `false` when the session does not exist or the hash is taken, which the database
    /// backends refuse as a constraint violation.
    pub(crate) fn insert(&mut self, token: &NewToken<'_>) -> bool {
        if self.by_hash.contains_key(token.hash) || self.tokens.contains_key(&token.id) {
            return false;
        }
        let Some(session) = self.sessions.get_mut(&token.session) else {
            return false;
        };
        session.tokens.push(token.id);
        self.by_hash.insert(token.hash.to_owned(), token.id);
        self.tokens.insert(
            token.id,
            Token {
                session: token.session,
                expires_at: token.expires_at,
                revoked_at: None,
                replaced_by: None,
            },
        );
        true
    }

    pub(crate) fn touch(&mut self, session: Uuid, now: OffsetDateTime) {
        if let Some(session) = self.sessions.get_mut(&session) {
            session.last_refreshed_at = now;
        }
    }

    fn revoke_live(&mut self, session: Uuid, now: OffsetDateTime) {
        let Some(session) = self.sessions.get(&session) else {
            return;
        };
        for id in &session.tokens {
            if let Some(token) = self.tokens.get_mut(id)
                && token.revoked_at.is_none()
            {
                token.revoked_at = Some(now);
            }
        }
    }

    pub(crate) fn rotate(
        &mut self,
        old: Uuid,
        successor: &NewToken<'_>,
        now: OffsetDateTime,
    ) -> Option<bool> {
        let Some(token) = self.tokens.get_mut(&old).filter(|t| t.revoked_at.is_none()) else {
            return Some(false);
        };
        token.revoked_at = Some(now);
        token.replaced_by = Some(successor.id);
        if !self.insert(successor) {
            return None;
        }
        self.touch(successor.session, now);
        Some(true)
    }

    /// `false` when the successor could not be stored.
    pub(crate) fn collapse(&mut self, successor: &NewToken<'_>, now: OffsetDateTime) -> bool {
        // No successor link on these: one of them read as rotated could be recovered in turn.
        self.revoke_live(successor.session, now);
        if !self.insert(successor) {
            return false;
        }
        self.touch(successor.session, now);
        true
    }

    pub(crate) fn end(&mut self, id: Uuid, reason: &EndReason, now: OffsetDateTime) -> bool {
        let Some(session) = self.sessions.get_mut(&id) else {
            return false;
        };
        let ended = session.revoked_at.is_none();
        if ended {
            session.revoked_at = Some(now);
            session.reason = Some(reason.clone());
        }
        self.revoke_live(id, now);
        ended
    }

    pub(crate) fn list(&self, subject: &str, now: OffsetDateTime) -> Vec<SessionInfo> {
        let mut live: Vec<SessionInfo> = self
            .sessions
            .iter()
            .filter(|(_, s)| {
                s.subject == subject && s.revoked_at.is_none() && s.absolute_expires_at > now
            })
            .filter_map(|(id, s)| {
                let latest = s
                    .tokens
                    .iter()
                    .filter_map(|t| self.tokens.get(t))
                    .filter(|t| t.revoked_at.is_none() && t.expires_at > now)
                    .map(|t| t.expires_at)
                    .max()?;
                Some(SessionInfo {
                    id: *id,
                    created_at: s.created_at,
                    last_refreshed_at: s.last_refreshed_at,
                    absolute_expires_at: s.absolute_expires_at,
                    renewable_until: latest.min(s.absolute_expires_at),
                    device: s.device,
                })
            })
            .collect();
        live.sort_by_key(|s| std::cmp::Reverse(s.created_at));
        live
    }

    /// Every epoch bump and ended session after `since`.
    pub(crate) fn changes_since(&self, since: OffsetDateTime) -> Vec<Event> {
        self.epochs
            .iter()
            .filter(|(_, e)| e.bumped_at > since)
            .map(|(subject, e)| Event::Epoch {
                subject: subject.clone(),
                epoch: e.value,
                at: e.bumped_at,
            })
            .chain(self.sessions.iter().filter_map(|(id, s)| {
                s.revoked_at
                    .filter(|at| *at > since)
                    .map(|at| Event::SessionEnded { session: *id, at })
            }))
            .collect()
    }

    /// The change `hint` claims, as recorded.
    pub(crate) fn confirm(&self, hint: &Event) -> Option<Event> {
        match hint {
            Event::Epoch { subject, .. } | Event::SubjectGone { subject, .. } => {
                self.epochs.get(subject).map(|e| Event::Epoch {
                    subject: subject.clone(),
                    epoch: e.value,
                    at: e.bumped_at,
                })
            }
            Event::SessionEnded { session, .. } => self
                .sessions
                .get(session)
                .and_then(|s| s.revoked_at)
                .map(|at| Event::SessionEnded {
                    session: *session,
                    at,
                }),
        }
    }
}
