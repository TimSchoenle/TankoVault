//! The loop against a scripted source: no store, so every guarantee is checked on its own.

use super::*;
use std::sync::Mutex;
use tessera_core::{Health, Verdict};
use tokio::sync::mpsc;
use uuid::Uuid;

const LAG: Duration = Duration::from_millis(400);

fn policy() -> Policy {
    Policy {
        access_ttl: time::Duration::minutes(30),
        leeway: time::Duration::seconds(30),
        idle: time::Duration::days(30),
        absolute: time::Duration::days(90),
        rotation_grace: time::Duration::seconds(60),
        revocation_lag: time::Duration::try_from(LAG).expect("lag"),
        cache_cap: 1_000,
    }
}

#[derive(Debug, thiserror::Error)]
#[error("scripted failure")]
struct Failure;

#[derive(Default)]
struct Script {
    /// What the store records.
    recorded: Vec<Event>,
    /// The `since` of every `changes_since` call.
    reads: Vec<OffsetDateTime>,
    /// The live subscription's sender; `None` drops it, which the loop sees as lost.
    sender: Option<mpsc::UnboundedSender<Message>>,
    subscriptions: u32,
    /// Whether `heartbeat` answers on the subscription.
    echo_heartbeats: bool,
    /// Whether `changes_since` panics, as a backend bug would.
    panic_on_read: bool,
}

#[derive(Clone, Default)]
struct Fake(Arc<Mutex<Script>>);

impl Fake {
    fn with(&self, f: impl FnOnce(&mut Script)) {
        f(&mut self.0.lock().expect("script"));
    }

    fn read<T>(&self, f: impl FnOnce(&Script) -> T) -> T {
        f(&self.0.lock().expect("script"))
    }

    fn send(&self, message: Message) {
        self.with(|s| {
            if let Some(sender) = &s.sender {
                let _sent = sender.send(message);
            }
        });
    }
}

struct FakeSubscription(mpsc::UnboundedReceiver<Message>);

impl Subscription for FakeSubscription {
    type Error = Failure;

    async fn recv(&mut self) -> Result<Option<Message>, Failure> {
        Ok(self.0.recv().await)
    }
}

impl ChangeSource for Fake {
    type Error = Failure;
    type Subscription = FakeSubscription;

    fn subscribe(&self) -> impl Future<Output = Result<FakeSubscription, Failure>> + Send {
        let (sender, receiver) = mpsc::unbounded_channel();
        self.with(|s| {
            s.sender = Some(sender);
            s.subscriptions += 1;
        });
        std::future::ready(Ok(FakeSubscription(receiver)))
    }

    fn heartbeat(&self) -> impl Future<Output = Result<(), Failure>> + Send {
        if self.read(|s| s.echo_heartbeats) {
            self.send(Message::Heard);
        }
        std::future::ready(Ok(()))
    }

    fn now(&self) -> impl Future<Output = Result<OffsetDateTime, Failure>> + Send {
        std::future::ready(Ok(OffsetDateTime::now_utc()))
    }

    fn changes_since(
        &self,
        since: OffsetDateTime,
    ) -> impl Future<Output = Result<Vec<Event>, Failure>> + Send {
        self.with(|s| s.reads.push(since));
        assert!(!self.read(|s| s.panic_on_read), "scripted panic");
        std::future::ready(Ok(self.read(|s| s.recorded.clone())))
    }

    fn confirm(&self, hint: &Event) -> impl Future<Output = Result<Option<Event>, Failure>> + Send {
        std::future::ready(Ok(
            self.read(|s| s.recorded.iter().find(|e| same_change(e, hint)).cloned())
        ))
    }
}

fn same_change(recorded: &Event, hint: &Event) -> bool {
    match (recorded, hint) {
        (Event::Epoch { subject: a, .. }, Event::Epoch { subject: b, .. }) => a == b,
        (Event::SessionEnded { session: a, .. }, Event::SessionEnded { session: b, .. }) => a == b,
        _ => false,
    }
}

fn config() -> FeedConfig {
    FeedConfig {
        heartbeat: Duration::from_millis(50),
        poll: Duration::from_millis(100),
        reconnect_delay: Duration::from_millis(20),
    }
}

fn start(fake: &Fake, config: FeedConfig) -> (Arc<RevocationCache>, CancellationToken) {
    let cache = Arc::new(RevocationCache::new(policy(), OffsetDateTime::now_utc()));
    let cancel = CancellationToken::new();
    tokio::spawn(run_feed(
        fake.clone(),
        Arc::clone(&cache),
        policy(),
        config,
        cancel.clone(),
    ));
    (cache, cancel)
}

async fn eventually(what: &str, check: impl Fn() -> bool) {
    for _ in 0..200 {
        if check() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("timed out waiting for {what}");
}

fn epoch(subject: &str, epoch: i64) -> Event {
    Event::Epoch {
        subject: subject.to_owned(),
        epoch,
        at: OffsetDateTime::now_utc(),
    }
}

/// The review caught it: each call had a fresh lag of its own, so a heartbeat started late in
/// the lag could run a whole second lag before the cache degraded.
#[test]
fn a_call_started_partway_through_the_lag_gets_only_what_is_left() {
    let lag = Duration::from_secs(5);
    assert_eq!(budget::<Failure>(Duration::ZERO, lag).ok(), Some(lag));
    assert_eq!(
        budget::<Failure>(Duration::from_secs(4), lag).ok(),
        Some(Duration::from_secs(1))
    );
    for spent in [lag, Duration::from_secs(9)] {
        assert!(matches!(
            budget::<Failure>(spent, lag),
            Err(FeedError::Stalled)
        ));
    }
}

/// The review caught it: subtracting an extreme window from the store's time overflowed.
#[test]
fn an_extreme_window_starts_at_the_unix_epoch() {
    let now = OffsetDateTime::from_unix_timestamp(1_800_000_000).expect("timestamp");
    assert_eq!(
        window_start(now, time::Duration::MAX),
        OffsetDateTime::UNIX_EPOCH
    );
    assert_eq!(
        window_start(now, time::Duration::hours(1)),
        now - time::Duration::hours(1)
    );
}

/// The review caught it: `tokio::time::interval` panics on a zero period.
#[tokio::test]
async fn a_zero_interval_is_refused_instead_of_panicking() {
    for zeroed in [
        FeedConfig {
            heartbeat: Duration::ZERO,
            ..config()
        },
        FeedConfig {
            poll: Duration::ZERO,
            ..config()
        },
    ] {
        let cache = Arc::new(RevocationCache::new(policy(), OffsetDateTime::now_utc()));
        let refused = run_feed(
            Fake::default(),
            cache,
            policy(),
            zeroed,
            CancellationToken::new(),
        )
        .await;
        assert!(matches!(refused, Err(FeedError::ZeroInterval(_))));
    }
}

/// The review caught it: `Instant + Duration` panics on overflow, and a policy with an extreme
/// revocation lag (a public field, unchecked) reached that panic at the silence deadline.
#[tokio::test]
async fn an_unschedulable_lag_is_refused_instead_of_panicking() {
    let mut extreme = policy();
    extreme.revocation_lag = time::Duration::MAX;
    let cache = Arc::new(RevocationCache::new(extreme, OffsetDateTime::now_utc()));
    let refused = run_feed(
        Fake::default(),
        cache,
        extreme,
        config(),
        CancellationToken::new(),
    )
    .await;
    assert!(matches!(refused, Err(FeedError::LagOutOfRange)));
}

/// A forged hint changes nothing: only what the store confirms reaches the cache.
#[tokio::test]
async fn a_hint_reaches_the_cache_only_once_the_store_confirms_it() {
    let fake = Fake::default();
    fake.with(|s| s.echo_heartbeats = true);
    let (cache, cancel) = start(&fake, config());
    eventually("the load", || cache.health() == Health::Healthy).await;

    let session = Uuid::now_v7();
    let now = OffsetDateTime::now_utc();
    fake.send(Message::Hint(epoch("forged", 9)));
    fake.send(Message::Hint(Event::SessionEnded { session, at: now }));
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(cache.verdict("forged", session, 1, now), Verdict::Current);

    fake.with(|s| s.recorded.push(Event::SessionEnded { session, at: now }));
    fake.send(Message::Hint(Event::SessionEnded { session, at: now }));
    eventually("the confirmed hint", || {
        cache.verdict("x", session, 1, now) == Verdict::SessionEnded
    })
    .await;
    cancel.cancel();
}

/// The review caught it: silence was only noticed on a heartbeat tick, so with ticks slower
/// than the lag the cache stayed trusted past its promise.
#[tokio::test]
async fn silence_degrades_the_cache_within_the_lag_even_between_heartbeats() {
    let fake = Fake::default();
    let slow = FeedConfig {
        heartbeat: Duration::from_secs(60),
        poll: Duration::from_secs(60),
        // Long enough that the degraded cache is not reloaded before it is looked at.
        reconnect_delay: Duration::from_secs(60),
    };
    let (cache, cancel) = start(&fake, slow);
    eventually("the load", || cache.health() == Health::Healthy).await;
    tokio::time::sleep(LAG / 2).await;
    assert_eq!(
        cache.health(),
        Health::Healthy,
        "not before the lag runs out"
    );
    tokio::time::sleep(LAG / 2 + Duration::from_millis(150)).await;
    assert!(matches!(cache.health(), Health::Degraded { .. }));
    cancel.cancel();
}

/// A lost subscription degrades the cache, and the feed resubscribes and reloads.
#[tokio::test]
async fn a_lost_subscription_degrades_then_resubscribes_and_reloads() {
    let fake = Fake::default();
    fake.with(|s| s.echo_heartbeats = true);
    let (cache, cancel) = start(&fake, config());
    eventually("the load", || cache.health() == Health::Healthy).await;

    fake.with(|s| s.recorded.push(epoch("reader", 4)));
    fake.with(|s| s.sender = None);
    eventually("a second subscription", || {
        fake.read(|s| s.subscriptions) >= 2
    })
    .await;
    eventually("the reload", || {
        cache.verdict("reader", Uuid::now_v7(), 3, OffsetDateTime::now_utc()) == Verdict::Stale
    })
    .await;
    cancel.cancel();
}

/// Every poll re-reads the whole marker window, not just what is new since the last read: a
/// change timestamped before it committed would otherwise fall behind a forward-only cursor.
#[tokio::test]
async fn every_poll_rereads_the_whole_marker_window() {
    let fake = Fake::default();
    fake.with(|s| s.echo_heartbeats = true);
    let (cache, cancel) = start(&fake, config());
    eventually("three reads", || fake.read(|s| s.reads.len()) >= 3).await;
    cancel.cancel();
    let window = policy().marker_window();
    let tolerance = time::Duration::seconds(5);
    for since in fake.read(|s| s.reads.clone()) {
        let expected = OffsetDateTime::now_utc() - window;
        assert!(
            (since - expected).abs() < tolerance,
            "a read started at {since}, not at the window's start"
        );
    }
    assert_eq!(cache.health(), Health::Healthy);
}

/// A feed that panicked used to leave the cache healthy and frozen, vouching for sessions that
/// had since ended until their tokens expired; each host had to guard the task itself.
#[tokio::test]
async fn a_panicking_feed_degrades_the_cache() {
    let fake = Fake::default();
    fake.with(|s| s.echo_heartbeats = true);
    let (cache, cancel) = start(&fake, config());
    eventually("the load", || cache.health() == Health::Healthy).await;
    fake.with(|s| s.panic_on_read = true);
    eventually("the degrade", || {
        matches!(cache.health(), Health::Degraded { .. })
    })
    .await;
    cancel.cancel();
}

/// Aborting the task running the feed is a stop like any other, not a cancellation.
#[tokio::test]
async fn an_aborted_feed_degrades_the_cache() {
    let fake = Fake::default();
    fake.with(|s| s.echo_heartbeats = true);
    let cache = Arc::new(RevocationCache::new(policy(), OffsetDateTime::now_utc()));
    let task = tokio::spawn(run_feed(
        fake.clone(),
        Arc::clone(&cache),
        policy(),
        config(),
        CancellationToken::new(),
    ));
    eventually("the load", || cache.health() == Health::Healthy).await;
    task.abort();
    assert!(task.await.is_err_and(|error| error.is_cancelled()));
    assert!(matches!(cache.health(), Health::Degraded { .. }));
}

#[tokio::test]
async fn a_cancelled_feed_leaves_the_cache_as_it_was() {
    let fake = Fake::default();
    fake.with(|s| s.echo_heartbeats = true);
    let cache = Arc::new(RevocationCache::new(policy(), OffsetDateTime::now_utc()));
    let cancel = CancellationToken::new();
    let task = tokio::spawn(run_feed(
        fake.clone(),
        Arc::clone(&cache),
        policy(),
        config(),
        cancel.clone(),
    ));
    eventually("the load", || cache.health() == Health::Healthy).await;
    cancel.cancel();
    assert!(task.await.expect("the feed ends").is_ok());
    assert_eq!(cache.health(), Health::Healthy);
}

/// `tessera_pg::start` took the default 2 s heartbeat whatever the policy said, so a 1 s
/// revocation lag degraded a healthy, quiet feed between every pair of beats.
#[test]
fn the_heartbeat_fits_inside_a_short_revocation_lag() {
    let mut short = policy();
    short.revocation_lag = time::Duration::seconds(1);
    assert_eq!(
        FeedConfig::for_policy(&short).heartbeat,
        Duration::from_millis(500)
    );
    let mut long = policy();
    long.revocation_lag = time::Duration::seconds(30);
    let config = FeedConfig::for_policy(&long);
    assert_eq!(config.heartbeat, FeedConfig::default().heartbeat);
    assert_eq!(config.poll, FeedConfig::default().poll);
}
