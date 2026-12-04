//! What the host application supplies: its subjects, its claims, and its audit trail.

use super::store::{EndReason, Store};
use crate::subject::Subject;
use crate::token::VersionedClaims;
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::fmt::Debug;
use std::future::Future;
use uuid::Uuid;

/// Whether the host lets a subject hold a session, and with what claims.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Admission<C, R> {
    /// Admitted, with the claims its tokens carry.
    Admit(C),
    /// Refused, for the host's reason (suspended, erasing).
    Refuse(R),
    /// The subject no longer exists.
    Gone,
}

/// A security-relevant session event, for the host's audit trail.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AuditEvent {
    /// A session began.
    SessionStarted {
        /// Whose.
        subject: String,
        /// Which.
        session: Uuid,
    },
    /// A session ended.
    SessionEnded {
        /// Whose.
        subject: String,
        /// Which.
        session: Uuid,
        /// Why.
        reason: EndReason,
    },
    /// A rotated refresh token was replayed and its session ended: two parties hold one
    /// credential. The highest-signal event this system emits.
    ReuseDetected {
        /// Whose.
        subject: String,
        /// Which.
        session: Uuid,
    },
    /// A refresh token rotated moments ago was presented again by a client that never received
    /// its successor, and the session was recovered. Reported apart from reuse so that one
    /// always means what it says.
    RaceRecovered {
        /// Whose.
        subject: String,
        /// Which.
        session: Uuid,
    },
}

/// The host application's side of the session system.
pub trait Host<S: Store>: Send + Sync {
    /// The host's subject.
    type Subject: Subject;
    /// The claims the host puts in every token.
    type Claims: Serialize + DeserializeOwned + VersionedClaims + Clone + Send + Sync;
    /// Why the host refuses a subject.
    type Refusal: Debug + Send + Sync;

    /// Whether `subject` may hold a session, and its claims.
    ///
    /// Runs inside the session system's transaction, after it took the subject lock: it must
    /// only read, and must not lock host rows (the lock order is host rows, then subject).
    fn load_claims(
        &self,
        tx: &mut S::Tx,
        subject: &Self::Subject,
    ) -> impl Future<Output = Result<Admission<Self::Claims, Self::Refusal>, S::Error>> + Send;

    /// Records `event`. After the commit it describes.
    fn audit(&self, event: AuditEvent) -> impl Future<Output = ()> + Send;

    /// Called after any commit that ended one of `subject`'s sessions, and after every
    /// [`Sessions::end_all`](crate::Sessions::end_all) even when none was left, for host-side state
    /// tied to a session (download tickets, stream tickets).
    fn sessions_ended(&self, subject: &Self::Subject) -> impl Future<Output = ()> + Send {
        let _ = subject;
        async {}
    }
}
