//! Owns running the data-subject-request engine's export tasks: planning each job into
//! per-section partitions, extracting each partition to a part file, sealing the parts into
//! volumes, telling the subject, and deleting it all once it expires.

use std::sync::Arc;

use tankovault_privacy::config::Config;
use tankovault_privacy::delivery::LiveBus;
use tankovault_privacy::engine::Engine;
use tankovault_service::audit::{AuditSink, NoopAuditSink, PostgresAuditSink};
use tankovault_service::health::PostgresCheck;
use tankovault_service::{CancellationToken, Health, HttpStack, MetricsRegistry};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    // First, before anything can build a rustls configuration; see `tankovault_service::crypto`.
    tankovault_service::install_crypto_provider();

    // Runs before config/telemetry: `scratch` images have no shell, so the binary probes itself.
    if tankovault_service::healthcheck::requested() {
        let cfg: Config = tankovault_config::load()?;
        tankovault_service::run_healthcheck_and_exit(&cfg.bind_addr);
    }

    let boot = tankovault_config::load_watched::<Config>()?;
    // Process-global and installed once, so `telemetry.*` and `metrics.*` do not reload.
    let _telemetry = tankovault_service::init_tracing(&boot.value.telemetry)?;
    let metrics =
        MetricsRegistry::install(&boot.value.metrics, &boot.value.telemetry.service_name)?;
    tabula_runtime::metrics::describe();
    tabula_archive::metrics::describe();
    let shutdown = tankovault_service::install_shutdown();
    tankovault_service::spawn_metrics_server(metrics.clone(), shutdown.clone());

    // Boxed: the generation's future is too large to hold inline.
    Box::pin(tankovault_service::run_reloading(
        boot,
        &shutdown,
        |cfg, generation| serve_once(cfg, metrics.clone(), generation),
    ))
    .await
}

/// Builds and runs everything a configuration change rebuilds: the pool, the ops listener and
/// the engine.
///
/// Returns when `shutdown` is cancelled; the worker then drains its in-flight tasks within its
/// grace period and hands back the leases of any that outlast it.
async fn serve_once(
    cfg: Arc<Config>,
    metrics: MetricsRegistry,
    shutdown: CancellationToken,
) -> anyhow::Result<()> {
    let db = &cfg.database;
    let pool = tankovault_db::connect(
        &db.url,
        tankovault_db::PoolSettings::new(db.max_connections, db.acquire_timeout_secs),
    )
    .await?;
    tankovault_service::metrics::spawn_pool_sampler(pool.clone(), shutdown.clone());

    let health = Health::builder()
        .check(PostgresCheck::new(pool.clone()))
        .build();
    let ops = HttpStack::new(&cfg.security, metrics.clone())
        .apply(axum::Router::new())
        .merge(tankovault_service::ops_router(health, metrics));

    let internal_auth = tankovault_service::internal_auth::resolve(&cfg.internal)?;
    let bus = live_bus(cfg.nats.as_ref(), internal_auth.tls)?;
    let audit: Arc<dyn AuditSink> = if cfg.audit.enabled {
        Arc::new(PostgresAuditSink::new(pool.clone(), &cfg.audit))
    } else {
        Arc::new(NoopAuditSink)
    };
    let redis = connect_redis(cfg.redis.as_ref()).await?;
    let stop = shutdown.child_token();
    let engine = Engine::new(&cfg.privacy, &pool, bus, redis.as_ref(), audit, &stop)?;

    Box::pin(tankovault_privacy::supervise::run(
        tankovault_service::serve(&cfg.bind_addr, ops, stop.clone()),
        engine.run(stop.clone()),
        &stop,
    ))
    .await
}

/// The broker when one is configured. An unreachable one does not stop exports: it only costs the
/// live push, since the notification row is the durable copy.
fn live_bus(
    nats: Option<&tankovault_config::NatsConfig>,
    tls: Option<tankovault_config::ResolvedTls>,
) -> anyhow::Result<Option<LiveBus>> {
    let Some(nats) = nats else {
        tracing::info!("no NATS configured; export notifications are not pushed live");
        return Ok(None);
    };
    nats.validate()?;
    Ok(Some(LiveBus::new(nats.clone(), tls)))
}

/// The API's Redis, when one is configured, for the erasure's Redis eraser. Unreachable at boot is
/// not fatal: the client reconnects, and an eraser that cannot reach it fails its task, which retries.
async fn connect_redis(
    redis: Option<&tankovault_config::RedisConfig>,
) -> anyhow::Result<Option<fred::clients::Client>> {
    use secrecy::ExposeSecret as _;

    let Some(redis) = redis else {
        tracing::info!(
            "no redis configured; erasures have no rate-limit buckets or stream tickets to delete"
        );
        return Ok(None);
    };
    let config = fred::prelude::Config::from_url(redis.url.expose_secret())?;
    let client = tankovault_service::redis::client(config)?;
    if let Err(error) = fred::prelude::ClientLike::init(&client).await {
        tracing::warn!(%error, "redis unreachable at start; erasures retry until it answers");
    }
    Ok(Some(client))
}
