//! The change feed in process: hints go out on a broadcast when a transaction commits.

use crate::MemoryStore;
use std::convert::Infallible;
use std::future::{Future, ready};
use tessera_core::Event;
use tessera_feed::{ChangeSource, Message, Subscription};
use time::OffsetDateTime;
use tokio::sync::broadcast;

/// A [`MemoryStore`] as a [`ChangeSource`].
#[derive(Debug, Clone)]
pub struct MemoryChangeSource {
    store: MemoryStore,
}

impl MemoryChangeSource {
    /// The source for `store`.
    #[must_use]
    pub fn new(store: MemoryStore) -> Self {
        Self { store }
    }
}

/// A subscription to a [`MemoryStore`]'s hints.
pub struct MemorySubscription(broadcast::Receiver<Message>);

impl Subscription for MemorySubscription {
    type Error = Infallible;

    async fn recv(&mut self) -> Result<Option<Message>, Infallible> {
        // A subscriber that fell behind missed hints: reported as lost, so the feed reloads.
        Ok(self.0.recv().await.ok())
    }
}

impl ChangeSource for MemoryChangeSource {
    type Error = Infallible;
    type Subscription = MemorySubscription;

    fn subscribe(&self) -> impl Future<Output = Result<MemorySubscription, Infallible>> + Send {
        ready(Ok(MemorySubscription(self.store.subscribe())))
    }

    fn heartbeat(&self) -> impl Future<Output = Result<(), Infallible>> + Send {
        self.store.announce(Message::Heard);
        ready(Ok(()))
    }

    fn now(&self) -> impl Future<Output = Result<OffsetDateTime, Infallible>> + Send {
        ready(Ok(OffsetDateTime::now_utc()))
    }

    fn changes_since(
        &self,
        since: OffsetDateTime,
    ) -> impl Future<Output = Result<Vec<Event>, Infallible>> + Send {
        ready(Ok(self.store.read(|state| state.changes_since(since))))
    }

    fn confirm(
        &self,
        hint: &Event,
    ) -> impl Future<Output = Result<Option<Event>, Infallible>> + Send {
        ready(Ok(self.store.read(|state| state.confirm(hint))))
    }
}
