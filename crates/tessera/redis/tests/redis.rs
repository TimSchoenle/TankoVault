//! The Redis change source against a real Redis (a container), confirming against SQLite, and
//! the Redis replay guard.

#![cfg(feature = "integration")]

use secrecy::SecretString;
use sqlx::SqlitePool;
use sqlx::sqlite::SqlitePoolOptions;
use std::sync::Arc;
use std::time::Duration;
use tessera_core::dpop::ReplayGuard as _;
use tessera_core::{Event, Health, RevocationCache, Store as _, Verdict};
use tessera_feed::{FeedConfig, run_feed};
use tessera_redis::{RedisChangeSource, RedisHints, RedisReplayGuard};
use tessera_sqlite::{SqliteChangeSource, SqliteStore};
use tessera_testkit::FeedFixture;
use testcontainers::runners::AsyncRunner;
use testcontainers::{ContainerAsync, ImageExt as _};
use testcontainers_modules::redis::Redis;
use time::OffsetDateTime;
use tokio::sync::OnceCell;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

struct Shared {
    _container: ContainerAsync<Redis>,
    url: SecretString,
}

static REDIS: OnceCell<Shared> = OnceCell::const_new();

async fn redis_url() -> SecretString {
    let shared = REDIS
        .get_or_init(|| async {
            let container = Redis::default()
                .with_tag("7-alpine")
                .start()
                .await
                .expect("start redis (is Docker running?)");
            let host = container.get_host().await.expect("host").to_string();
            let host = if host == "localhost" {
                "127.0.0.1".to_owned()
            } else {
                host
            };
            let port = container.get_host_port_ipv4(6379).await.expect("port");
            Shared {
                _container: container,
                url: SecretString::from(format!("redis://{host}:{port}")),
            }
        })
        .await;
    shared.url.clone()
}

async fn sqlite() -> SqlitePool {
    let path = std::env::temp_dir().join(format!("tessera-redis-{}.db", Uuid::new_v4().simple()));
    let pool = SqlitePoolOptions::new()
        .max_connections(8)
        .connect_with(tessera_sqlite::connect_options(path))
        .await
        .expect("open sqlite");
    tessera_sqlite::migrate(&pool).await.expect("migrate");
    pool
}

/// A channel per test, so concurrent tests' hints never cross.
fn channel() -> String {
    format!("tessera_test_{}", Uuid::new_v4().simple())
}

struct Fixture {
    pool: SqlitePool,
    hints: RedisHints,
}

async fn fixture() -> Fixture {
    Fixture {
        pool: sqlite().await,
        hints: RedisHints::connect(&redis_url().await, &channel())
            .await
            .expect("connect to redis"),
    }
}

impl FeedFixture for Fixture {
    type Store = SqliteStore;
    type Source = RedisChangeSource<SqliteChangeSource>;

    fn store(&self) -> SqliteStore {
        SqliteStore::new(self.pool.clone())
    }

    fn source(&self) -> Self::Source {
        // The inner source's own poller is never used: hints come from Redis.
        RedisChangeSource::new(
            SqliteChangeSource::new(self.pool.clone(), Duration::from_secs(3600)).expect("source"),
            self.hints.clone(),
        )
    }

    /// Bumps in SQLite, then publishes the hint after the commit, as a host must.
    async fn bump(&self, subject: &str) -> i64 {
        let store = self.store();
        let mut tx = store.begin().await.expect("begin");
        let epoch = store.bump_epoch(&mut tx, subject).await.expect("bump");
        store.commit(tx).await.expect("commit");
        self.hints
            .publish(&Event::Epoch {
                subject: subject.to_owned(),
                epoch,
                at: OffsetDateTime::now_utc(),
            })
            .await
            .expect("publish");
        epoch
    }
}

// `an_ended_session_reaches_every_follower` ends its session through `Sessions` with a host that
// publishes nothing, so it passes through the feed's re-read: the documented fallback for a
// publish that never happened.
mod feed {
    tessera_testkit::feed_suite!(super::fixture());
}

/// A hint reaches the cache through Redis long before the next re-read would find it.
#[tokio::test]
async fn a_published_hint_reaches_the_cache_before_the_reread() {
    let fixture = fixture().await;
    let cache = Arc::new(RevocationCache::new(
        tessera_testkit::sessions::policy(),
        OffsetDateTime::now_utc(),
    ));
    let cancel = CancellationToken::new();
    tokio::spawn(run_feed(
        fixture.source(),
        Arc::clone(&cache),
        tessera_testkit::sessions::policy(),
        FeedConfig {
            heartbeat: Duration::from_millis(200),
            poll: Duration::from_secs(3600),
            reconnect_delay: Duration::from_millis(100),
        },
        cancel.clone(),
    ));
    for _ in 0..250 {
        if cache.health() == Health::Healthy {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(cache.health(), Health::Healthy);
    let epoch = fixture.bump("reader-1").await;
    let mut seen = false;
    for _ in 0..250 {
        if cache.verdict(
            "reader-1",
            Uuid::now_v7(),
            epoch - 1,
            OffsetDateTime::now_utc(),
        ) == Verdict::Stale
        {
            seen = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    cancel.cancel();
    assert!(seen, "the hint never arrived");
}

/// Drops every other client connection on the server with a raw `CLIENT KILL`, sent on a
/// connection of its own, which `SKIPME` spares.
async fn kill_every_client(host: &str, port: u16) {
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
    let mut admin = tokio::net::TcpStream::connect((host, port))
        .await
        .expect("connect the admin connection");
    for kind in ["normal", "pubsub"] {
        let command = format!(
            "*4\r\n$6\r\nCLIENT\r\n$4\r\nKILL\r\n$4\r\nTYPE\r\n${}\r\n{kind}\r\n",
            kind.len()
        );
        admin
            .write_all(command.as_bytes())
            .await
            .expect("send CLIENT KILL");
        let mut reply = [0u8; 64];
        let read = admin.read(&mut reply).await.expect("read the reply");
        assert!(
            reply[..read].starts_with(b":"),
            "CLIENT KILL answers with a count"
        );
    }
}

/// The review caught it: neither connection had a reconnect policy, so one Redis outage left
/// every follower degraded until the process restarted. After Redis comes back the feed must
/// return to `Healthy` and hints must flow again.
#[tokio::test]
async fn the_feed_recovers_after_redis_comes_back() {
    let container = Redis::default()
        .with_tag("7-alpine")
        .start()
        .await
        .expect("start redis (is Docker running?)");
    let host = container.get_host().await.expect("host").to_string();
    let host = if host == "localhost" {
        "127.0.0.1".to_owned()
    } else {
        host
    };
    let port = container.get_host_port_ipv4(6379).await.expect("port");
    let url = SecretString::from(format!("redis://{host}:{port}"));
    let fixture = Fixture {
        pool: sqlite().await,
        hints: RedisHints::connect(&url, &channel())
            .await
            .expect("connect"),
    };
    let policy = tessera_testkit::sessions::policy();
    let cache = Arc::new(RevocationCache::new(policy, OffsetDateTime::now_utc()));
    let cancel = CancellationToken::new();
    tokio::spawn(run_feed(
        fixture.source(),
        Arc::clone(&cache),
        policy,
        FeedConfig {
            heartbeat: Duration::from_millis(200),
            poll: Duration::from_secs(3600),
            reconnect_delay: Duration::from_millis(200),
        },
        cancel.clone(),
    ));
    let wait_for = |want: fn(Health) -> bool, what: &'static str| {
        let cache = Arc::clone(&cache);
        async move {
            for _ in 0..1_000 {
                if want(cache.health()) {
                    return;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            panic!("timed out waiting for {what}");
        }
    };
    wait_for(|h| h == Health::Healthy, "the first load").await;
    // Every client connection dropped, as a Redis restart drops them.
    kill_every_client(&host, port).await;
    wait_for(
        |h| matches!(h, Health::Degraded { .. }),
        "the drop to degrade the cache",
    )
    .await;
    wait_for(|h| h == Health::Healthy, "recovery").await;

    let epoch = fixture.bump("reader-1").await;
    let mut seen = false;
    for _ in 0..250 {
        if cache.verdict(
            "reader-1",
            Uuid::now_v7(),
            epoch - 1,
            OffsetDateTime::now_utc(),
        ) == Verdict::Stale
        {
            seen = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    cancel.cancel();
    assert!(seen, "no hint arrived after recovery");
}

/// A guard under a prefix of its own, so concurrent tests' claims never collide.
async fn guard() -> RedisReplayGuard {
    RedisReplayGuard::connect(
        &redis_url().await,
        &format!("tessera_test_{}:", Uuid::new_v4().simple()),
    )
    .await
    .expect("connect to redis")
}

mod replay {
    tessera_testkit::replay_suite!(super::guard());
}

/// A claim lasts until its expiry and no longer, so the keyspace holds only live claims.
#[tokio::test]
async fn a_claim_expires_when_it_says() {
    let guard = guard().await;
    let expires = OffsetDateTime::now_utc() + time::Duration::seconds(2);
    assert!(guard.claim([7; 32], expires).await.expect("claim"));
    assert!(!guard.claim([7; 32], expires).await.expect("claim"));
    tokio::time::sleep(Duration::from_millis(2_500)).await;
    let later = OffsetDateTime::now_utc() + time::Duration::minutes(4);
    assert!(
        guard
            .claim([7; 32], later)
            .await
            .expect("claim after expiry")
    );
}

/// Guards under different prefixes share nothing, and two clients under one prefix share
/// everything: the second instance must see the first one's claim.
#[tokio::test]
async fn instances_under_one_prefix_share_claims() {
    let url = redis_url().await;
    let prefix = format!("tessera_test_{}:", Uuid::new_v4().simple());
    let first = RedisReplayGuard::connect(&url, &prefix)
        .await
        .expect("connect");
    let second = RedisReplayGuard::connect(&url, &prefix)
        .await
        .expect("connect");
    let expires = OffsetDateTime::now_utc() + time::Duration::minutes(4);
    assert!(first.claim([9; 32], expires).await.expect("claim"));
    assert!(!second.claim([9; 32], expires).await.expect("claim"));
    assert!(guard().await.claim([9; 32], expires).await.expect("claim"));
}
