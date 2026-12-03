//! The change source's contract, through `tessera_feed::run_feed`.

use crate::sessions::{policy, reader, sessions};
use std::future::Future;
use std::sync::Arc;
use std::time::Duration;
use tessera_core::{Event, Health, RevocationCache, Store, Verdict};
use tessera_feed::{ChangeSource, FeedConfig, run_feed};
use time::OffsetDateTime;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

/// A backend's store and change source over the same data, and the host's way to bump an epoch.
pub trait FeedFixture: Send + Sync + 'static {
    /// The store.
    type Store: Store + Clone + 'static;
    /// The change source over it.
    type Source: ChangeSource + Clone + 'static;

    /// The store.
    fn store(&self) -> Self::Store;

    /// A change source over the store's data.
    fn source(&self) -> Self::Source;

    /// Bumps `subject`'s epoch as the host would (a trigger, a function), committed.
    fn bump(&self, subject: &str) -> impl Future<Output = i64> + Send;
}

fn config() -> FeedConfig {
    FeedConfig {
        heartbeat: Duration::from_millis(100),
        poll: Duration::from_millis(500),
        reconnect_delay: Duration::from_millis(100),
    }
}

/// A follower: a cache kept by its own feed until `cancel` fires.
fn follow<F: FeedFixture>(fixture: &F, cancel: &CancellationToken) -> Arc<RevocationCache> {
    follow_with(fixture, cancel, config())
}

fn follow_with<F: FeedFixture>(
    fixture: &F,
    cancel: &CancellationToken,
    config: FeedConfig,
) -> Arc<RevocationCache> {
    let cache = Arc::new(RevocationCache::new(policy(), OffsetDateTime::now_utc()));
    tokio::spawn(run_feed(
        fixture.source(),
        Arc::clone(&cache),
        policy(),
        config,
        cancel.clone(),
    ));
    cache
}

async fn eventually(what: &str, check: impl Fn() -> bool) {
    for _ in 0..500 {
        if check() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("timed out waiting for {what}");
}

async fn healthy(caches: &[&Arc<RevocationCache>]) {
    eventually("every follower to load", || {
        caches.iter().all(|c| c.health() == Health::Healthy)
    })
    .await;
}

/// An epoch bump reaches every follower: two instances share one store, and a token the bump
/// made stale must be refused by both.
///
/// # Panics
/// When the bump does not arrive.
pub async fn a_bump_reaches_every_follower<F: FeedFixture>(fixture: F) {
    let cancel = CancellationToken::new();
    let (a, b) = (follow(&fixture, &cancel), follow(&fixture, &cancel));
    healthy(&[&a, &b]).await;
    let epoch = fixture.bump("reader-1").await;
    let session = Uuid::now_v7();
    eventually("the bump on both followers", || {
        let now = OffsetDateTime::now_utc();
        [&a, &b]
            .iter()
            .all(|c| c.verdict("reader-1", session, epoch - 1, now) == Verdict::Stale)
    })
    .await;
    cancel.cancel();
}

/// A bump arrives by hint, with the full re-read an hour away.
///
/// The review caught it: the other cases re-read the whole window every half second, so they
/// passed with a hint path that delivered nothing (two such bugs hid in the SQLite poller).
///
/// # Panics
/// When the hint does not arrive.
pub async fn a_bump_reaches_a_follower_by_hint_alone<F: FeedFixture>(fixture: F) {
    let cancel = CancellationToken::new();
    let cache = follow_with(
        &fixture,
        &cancel,
        FeedConfig {
            poll: Duration::from_secs(3600),
            ..config()
        },
    );
    healthy(&[&cache]).await;
    let epoch = fixture.bump("reader-1").await;
    let session = Uuid::now_v7();
    eventually("the hint", || {
        cache.verdict("reader-1", session, epoch - 1, OffsetDateTime::now_utc()) == Verdict::Stale
    })
    .await;
    cancel.cancel();
}

/// A session ended on one instance is refused by every follower.
///
/// # Panics
/// When the end does not arrive.
pub async fn an_ended_session_reaches_every_follower<F: FeedFixture>(fixture: F) {
    let cancel = CancellationToken::new();
    let (a, b) = (follow(&fixture, &cancel), follow(&fixture, &cancel));
    healthy(&[&a, &b]).await;
    let sessions = sessions(fixture.store());
    let now = OffsetDateTime::now_utc();
    let minted = sessions
        .start(&reader(), None, None, now)
        .await
        .expect("start");
    sessions.logout(&minted.refresh, now).await.expect("logout");
    eventually("the end on both followers", || {
        let now = OffsetDateTime::now_utc();
        [&a, &b]
            .iter()
            .all(|c| c.verdict("reader-1", minted.session, 1, now) == Verdict::SessionEnded)
    })
    .await;
    cancel.cancel();
}

/// Whoever can publish a hint could forge one, so the store's record, not the hint, decides.
///
/// # Panics
/// When a forged hint is confirmed or a real change is reported as the hint claimed it.
pub async fn a_forged_hint_changes_nothing<F: FeedFixture>(fixture: F) {
    let source = fixture.source();
    let now = OffsetDateTime::now_utc();
    let forged_epoch = Event::Epoch {
        subject: "nobody".to_owned(),
        epoch: 99,
        at: now,
    };
    let forged_end = Event::SessionEnded {
        session: Uuid::now_v7(),
        at: now,
    };
    assert_eq!(source.confirm(&forged_epoch).await.expect("confirm"), None);
    assert_eq!(source.confirm(&forged_end).await.expect("confirm"), None);

    let epoch = fixture.bump("reader-1").await;
    let inflated = Event::Epoch {
        subject: "reader-1".to_owned(),
        epoch: 1_000,
        at: now,
    };
    assert!(matches!(
        source.confirm(&inflated).await.expect("confirm"),
        Some(Event::Epoch { epoch: recorded, .. }) if recorded == epoch
    ));
}

/// A change made before a follower subscribed is in its first load, not lost between the two.
///
/// # Panics
/// When the reload misses it.
pub async fn a_reload_after_subscribing_sees_what_happened_before<F: FeedFixture>(fixture: F) {
    let epoch = fixture.bump("reader-1").await;
    let cancel = CancellationToken::new();
    let cache = follow(&fixture, &cancel);
    healthy(&[&cache]).await;
    assert_eq!(
        cache.verdict(
            "reader-1",
            Uuid::now_v7(),
            epoch - 1,
            OffsetDateTime::now_utc()
        ),
        Verdict::Stale
    );
    cancel.cancel();
}
