//! Owns consuming `chapter.discovered` events and fanning them out to watchers: only users with
//! `notify = true` whose preferences allow the kind and the watchlist status, skipping
//! already-read chapters, deduplicated per `(user, series, chapter)` so overlapping providers
//! never double-fire, and coalesced into each reader's open row for the series.

mod channels;

// Re-exported into the binary's own root so `crate::config::…` keeps resolving in the modules
// beside this one: the type itself lives in the library, where `config-contract` can reach it.
use tankovault_notifier::config;
use tankovault_notifier::config::Config;

use std::sync::Arc;
use std::time::Duration;

use channels::{Alert, NotificationChannel};
use tankovault_bus::Bus;
use tankovault_contracts::{ChapterDiscovered, UserNotification, subjects};
use tankovault_db::PgPool;
use tankovault_db::repo::tracking::CreatedNotification;
use tankovault_domain::Feature;
use tankovault_service::health::PostgresCheck;
use tankovault_service::{
    CancellationToken, FeatureGate, Health, HttpStack, MetricsRegistry, PostgresFlagSource,
};
use time::OffsetDateTime;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    // First, before anything can build a rustls configuration: rustls cannot choose a provider
    // for itself in this graph and panics instead of erroring. See `tankovault_service::crypto`.
    tankovault_service::install_crypto_provider();

    // Runs before config/telemetry: `scratch` images have no shell or wget, so the binary
    // must probe itself for Docker's HEALTHCHECK.
    if tankovault_service::healthcheck::requested() {
        let cfg: Config = tankovault_config::load()?;
        tankovault_service::run_healthcheck_and_exit(&cfg.bind_addr);
    }

    let boot = tankovault_config::load_watched::<Config>()?;
    // Both are process-global and installed once, which is why `telemetry.*` and `metrics.*`
    // are the two blocks a configuration reload cannot apply.
    // Bound, not discarded: the guard flushes queued Sentry events on the way out, and
    // dropping it here would close the client before the service serves anything.
    let _telemetry = tankovault_service::init_tracing(&boot.value.telemetry)?;
    let metrics =
        MetricsRegistry::install(&boot.value.metrics, &boot.value.telemetry.service_name)?;
    let shutdown = tankovault_service::install_shutdown();
    // Own port keeps the scrape off the request-facing listener. Outside the reloadable
    // runtime so a reload does not rebind it.
    tankovault_service::spawn_metrics_server(metrics.clone(), shutdown.clone());

    // Boxed: the restriction copy pushed the future past `clippy::large_futures`, a
    // stack-overflow guard.
    Box::pin(tankovault_service::run_reloading(
        boot,
        &shutdown,
        |cfg, generation| serve_once(cfg, metrics.clone(), generation),
    ))
    .await
}

/// Builds and runs everything a configuration change rebuilds: the pool, the bus connection,
/// the notification channels, the ops listener and the event consumer.
///
/// Returns when `shutdown` is cancelled, by the OS signal, or by the supervisor because the
/// configuration changed and this runtime is being replaced. A rotated Discord or webhook URL
/// takes effect here, on the rebuild, not at the next restart.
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
    let internal_auth = tankovault_service::internal_auth::resolve(&cfg.internal)?;
    cfg.nats.validate()?;
    let bus = Bus::connect(&cfg.nats.url, internal_auth.tls.as_ref()).await?;
    bus.ensure_streams(cfg.nats.events_max_age()).await?;

    // Readiness names both dependencies: a notifier that can't reach Postgres or NATS
    // can't deliver anything.
    let ready_pool = pool.clone();
    let ready_bus = bus.clone();
    let health = Health::builder()
        .check(PostgresCheck::new(ready_pool))
        .check_fn("nats", move || {
            let bus = ready_bus.clone();
            async move { bus.ping().await.map_err(|e| e.to_string()) }
        })
        .build();

    let ops = HttpStack::new(&cfg.security, metrics.clone())
        .apply(axum::Router::new())
        .merge(tankovault_service::ops_router(health, metrics));
    let ops_bind = cfg.bind_addr.clone();
    let ops_shutdown = shutdown.clone();
    tokio::spawn(async move {
        if let Err(e) = tankovault_service::serve(&ops_bind, ops, ops_shutdown).await {
            tracing::error!(error = %e, "ops listener stopped");
        }
    });

    let external = Arc::new(channels::build(&cfg.channels, &cfg.email)?);
    if external.is_empty() {
        tracing::info!("no external notification channels configured (in-app only)");
    } else {
        let names: Vec<&str> = external.iter().map(|c| c.name()).collect();
        tracing::info!(?names, "external notification channels configured");
    }

    // Configuration says which channels exist; flags say which currently deliver. Loaded
    // before the consumer starts so the first post-restart event respects them.
    let features = FeatureGate::new(Arc::new(PostgresFlagSource::new(pool.clone())));
    features
        .spawn_refresh(cfg.features.refresh_interval(), shutdown.clone())
        .await;

    let restrictions = tankovault_db::Restrictions::new(pool.clone());
    tokio::spawn(restrictions.clone().run(shutdown.clone().cancelled_owned()));

    run_consumer(pool, bus, external, features, restrictions, shutdown).await
}

async fn run_consumer(
    pool: PgPool,
    bus: Bus,
    channels: Arc<Vec<Box<dyn NotificationChannel>>>,
    features: FeatureGate,
    restrictions: tankovault_db::Restrictions,
    shutdown: tokio_util::sync::CancellationToken,
) -> anyhow::Result<()> {
    let consumer = bus
        .event_consumer(
            subjects::NOTIFIER_CONSUMER,
            subjects::CHAPTER_DISCOVERED_SUBJECT,
        )
        .await?;

    // Must retry on failure: acking unconditionally is at-most-once delivery and could
    // lose notifications permanently. The dedup claim inside `fan_out` makes redelivery safe.
    let policy = tankovault_bus::ConsumePolicy {
        max_deliveries: 4,
        // Minutes, not seconds: the failures worth retrying here are a busy database or a
        // third-party webhook, and hammering either is how a blip becomes an outage.
        backoff: |deliveries| match deliveries {
            0 | 1 => Duration::from_secs(30),
            2 => Duration::from_secs(120),
            _ => Duration::from_secs(600),
        },
        // A fan-out over ten thousand watchers can outrun the ack deadline.
        heartbeat: Some(tankovault_bus::TASK_ACK_HEARTBEAT),
    };

    let stopping = shutdown.clone();
    tankovault_bus::consume(
        consumer,
        shutdown,
        policy,
        subjects::CHAPTER_DISCOVERED_SUBJECT,
        move |event: ChapterDiscovered, _msg| {
            let pool = pool.clone();
            let bus = bus.clone();
            let channels = Arc::clone(&channels);
            let features = features.clone();
            let restrictions = restrictions.clone();
            let stopping = stopping.clone();
            async move {
                // Held here while the copy is stale, so the wait spends none of the event's
                // four deliveries; a stale copy that outlived them used to drop the event.
                tokio::select! {
                    () = stopping.cancelled() => return Ok(tankovault_bus::Disposition::Retry),
                    () = restrictions.until_synced() => {}
                }
                let started = std::time::Instant::now();
                let result =
                    fan_out(&pool, &bus, &channels, &features, &restrictions, &event).await;
                metrics::histogram!("notification_fanout_duration_seconds")
                    .record(started.elapsed().as_secs_f64());
                let outcome = if result.is_ok() { "ok" } else { "error" };
                metrics::counter!("notification_events_total", "result" => outcome).increment(1);
                result?;
                Ok(tankovault_bus::Disposition::Ack)
            }
        },
    )
    .await?;
    Ok(())
}

async fn fan_out(
    pool: &PgPool,
    bus: &Bus,
    channels: &[Box<dyn NotificationChannel>],
    features: &FeatureGate,
    restrictions: &tankovault_db::Restrictions,
    event: &ChapterDiscovered,
) -> anyhow::Result<()> {
    // In-app off still runs the dedup claim: it's the system's announcement record, and
    // skipping it would make external channels re-fire every rescan.
    let in_app = features.is_enabled(Feature::NotificationsInApp);

    // Three set-based statements for the whole fan-out, not one per watcher: at ten
    // thousand watchers, per-watcher statements cost ~30 000 round trips for one chapter.
    // A stale restriction copy fails here, before the dedup claim, so the event is redelivered
    // rather than announced on a guess.
    let watchers =
        tankovault_db::repo::tracking::watchers_for_series(pool, event.series_id, restrictions)
            .await?;

    // Rescan safety: never notify an already-read chapter. Must use `ReadProgress::covers`,
    // not `chapter_number > last_read_number`: a part release (`152.5`) belongs to the
    // chapter it floors to, so a direct comparison would announce it as new again.
    let unread_by: Vec<tankovault_domain::UserId> = watchers
        .iter()
        .filter(|w| {
            w.progress
                .is_none_or(|progress| !progress.covers(event.chapter_number))
        })
        .map(|w| w.user_id)
        .collect();

    // Dedup across overlapping providers: `claimed` is exactly the users this chapter is
    // genuinely new to.
    let claimed = tankovault_db::repo::tracking::dedup_claim_many(
        pool,
        &unread_by,
        event.series_id,
        event.chapter_number,
    )
    .await?;
    let notified_any = !claimed.is_empty();

    // A paywalled chapter is announced only to the readers who bought that provider's early
    // access. To everyone else it is not news: the page answers with a paywall, and the unread
    // predicate already refuses to count it. Announcing it anyway is the exact failure migration
    // 0047 exists to prevent, and this path is the one that migration does not reach.
    //
    // Announcing on unlock is deliberately *not* a second event. The stated unlock time is
    // compared against `now()` by the read paths, so a chapter opens in the reader's unread
    // counts the moment it opens, with no rescan and no notification round trip.
    let opted_in = if event.access == tankovault_domain::ChapterAccess::Free {
        // No lookup for the common case: a free chapter is announced to everyone, so the answer
        // cannot change what happens next.
        Vec::new()
    } else {
        tankovault_db::repo::tracking::early_access_opted_in(pool, &claimed, event.provider_id)
            .await?
    };

    // Preferences are applied *after* the claim, for the same reason the in-app flag is: the
    // claim is the announcement record. Filtering before it would leave the slot unclaimed, so
    // re-enabling a muted watchlist status later would replay every chapter released while it
    // was off as a fresh flood. The early-access gate sits here for the same reason: opting a
    // provider in should not replay every locked chapter released before it.
    let recipients: Vec<tankovault_domain::UserId> = watchers
        .iter()
        .filter(|w| claimed.contains(&w.user_id))
        .filter(|w| announceable(event.access, &opted_in, w.user_id))
        .filter(|w| inbox_allows(w))
        .map(|w| w.user_id)
        .collect();

    if in_app && !recipients.is_empty() {
        // One immutable document for the whole fan-out; only `user_id` varies. Display fields
        // are snapshotted, not joined at read time: a notification is a record of what
        // was announced, and a later rename should not rewrite what the reader was told.
        let context = tankovault_db::repo::tracking::notification_context(
            pool,
            event.series_id,
            &event.provider_slug,
        )
        .await?;
        let payload = chapter_payload(event, context.as_ref());
        let created = tankovault_db::repo::tracking::notifications_upsert_many(
            pool,
            &recipients,
            tankovault_domain::NotificationKind::NewChapter.as_str(),
            Some(&group_key(event.series_id)),
            &payload,
        )
        .await?;
        metrics::counter!("notifications_created_total").increment(created.len() as u64);

        // The live push is a separate feature from the durable row: a deployment can keep the
        // notification list while shedding the SSE fan-out under load.
        if features.is_enabled(Feature::NotificationsLive) {
            let live: Vec<&tankovault_db::repo::tracking::CreatedNotification> = created
                .iter()
                .filter(|c| {
                    watchers
                        .iter()
                        .find(|w| w.user_id == c.user_id)
                        .is_some_and(|w| live_allows(w, OffsetDateTime::now_utc()))
                })
                .collect();
            push_live(pool, bus, &live).await;
        }
    }

    // Fire external channels once per genuinely-new chapter (i.e. when at least one
    // watcher got a fresh in-app notification), so rescans never re-alert operators.
    //
    // A locked chapter never reaches them. These channels are broadcasts (one webhook, one
    // room, no per-reader opt-in to consult), so "chapter N is out" would be posted to an
    // audience for whom it is not.
    if notified_any && broadcastable(event.access) && !channels.is_empty() {
        let alert = Alert {
            series_id: event.series_id,
            chapter_number: event.chapter_number,
            chapter_title: event.chapter_title.clone(),
            chapter_path: event.chapter_path.clone(),
            provider_slug: event.provider_slug.clone(),
        };
        dispatch_external(channels, features, &alert).await;
    }
    Ok(())
}

/// Whether `watcher` may get an inbox row for a new chapter, once it is news to them.
///
/// Art. 18/21: a reader who restricted `notify.in_app` gets no inbox row, and so no live push
/// either, since the push carries the row. Applied after the claim like the preferences, so a
/// lift does not replay what was released meanwhile.
fn inbox_allows(watcher: &tankovault_db::repo::tracking::Watcher) -> bool {
    !watcher.in_app_restricted
        && watcher.prefs.allows(
            tankovault_domain::NotificationKind::NewChapter,
            watcher.status,
        )
}

/// Whether `watcher`'s new inbox row may also be pushed live at `now`; `notify.push` restricted
/// keeps the row and drops only the push.
fn live_allows(watcher: &tankovault_db::repo::tracking::Watcher, now: OffsetDateTime) -> bool {
    !watcher.push_restricted && watcher.prefs.allows_live(now)
}

/// Whether this chapter is news to `user`.
///
/// A free chapter is news to every watcher. A paywalled one is news only to the readers who
/// bought that provider's early access: to anyone else the link answers with a paywall, and the
/// unread predicate already refuses to count it, so announcing it contradicts every other
/// surface at once.
fn announceable(
    access: tankovault_domain::ChapterAccess,
    opted_in: &[tankovault_domain::UserId],
    user: tankovault_domain::UserId,
) -> bool {
    access == tankovault_domain::ChapterAccess::Free || opted_in.contains(&user)
}

/// Whether this chapter may go to the external broadcast channels.
///
/// They have no per-reader opt-in to consult (one webhook, one room), so a locked chapter would
/// be posted as "chapter N is out" to an audience for whom it is not.
fn broadcastable(access: tankovault_domain::ChapterAccess) -> bool {
    access == tankovault_domain::ChapterAccess::Free
}

/// The coalescing key: one open row per watched series, per reader.
fn group_key(series_id: tankovault_domain::SeriesId) -> String {
    format!("series:{}", series_id.as_uuid())
}

/// Builds the `v2` chapter payload: everything a row needs to read without being opened.
///
/// `context` is `None` only when the series or provider vanished between the scan and here; the
/// row is still written, just undecorated, because losing the announcement is worse than losing
/// the title.
fn chapter_payload(
    event: &ChapterDiscovered,
    context: Option<&tankovault_db::repo::tracking::NotificationContext>,
) -> serde_json::Value {
    let url = context.and_then(|c| {
        tankovault_domain::resolve_link(&c.base_url, &event.chapter_path)
            .inspect_err(|e| tracing::warn!(error = %e, "unresolvable chapter link"))
            .ok()
    });
    serde_json::json!({
        "v": 2,
        "series_id": event.series_id,
        "series_title": context.map(|c| c.series_title.as_str()),
        "cover_url": context.and_then(|c| c.cover_url.as_deref()),
        "provider_slug": event.provider_slug,
        "count": 1,
        "first_number": event.chapter_number,
        "last_number": event.chapter_number,
        "latest": {
            "number": event.chapter_number,
            "title": event.chapter_title,
            "url": url,
        },
    })
}

/// Best-effort live push of freshly-created in-app notifications to users' SSE streams,
/// each carrying the user's current unread count. Never affects the durable notification
/// rows on failure.
///
/// Counts come from one grouped query for the batch. A miss (a race with a concurrent
/// "mark all read") is treated as `0` instead of panicking.
async fn push_live(pool: &PgPool, bus: &Bus, created: &[&CreatedNotification]) {
    if created.is_empty() {
        return;
    }
    let users: Vec<tankovault_domain::UserId> = created.iter().map(|c| c.user_id).collect();
    let counts =
        match tankovault_db::repo::tracking::notifications_unread_counts(pool, &users).await {
            Ok(c) => c,
            Err(e) => {
                tracing::warn!(error = %e, "unread-count query failed; skipping live push");
                return;
            }
        };
    let created_at = OffsetDateTime::now_utc();
    // The payload is the *stored* document, not the one this event contributed: a coalesced row
    // reads "12 new", and pushing the single-chapter document would put a stale line on
    // screen that only a reload would correct.
    for entry in created {
        let live = UserNotification {
            user_id: entry.user_id,
            notification_id: entry.notification_id.as_uuid(),
            kind: tankovault_domain::NotificationKind::NewChapter.to_string(),
            payload: entry.payload.clone(),
            created_at,
            unread_count: counts.get(&entry.user_id).copied().unwrap_or(0),
        };
        if let Err(e) = bus.publish_user_notification(&live).await {
            tracing::warn!(error = %e, "live notification push failed");
        }
    }
}

/// Best-effort delivery to every *currently enabled* external channel; failures are logged,
/// never fatal.
///
/// A disabled channel is skipped at `debug`, not `warn`: it's a deliberate operator
/// decision, and warning on it would bury genuine delivery failures.
async fn dispatch_external(
    channels: &[Box<dyn NotificationChannel>],
    features: &FeatureGate,
    alert: &Alert,
) {
    for channel in channels {
        if !features.is_enabled(channel.feature()) {
            tracing::debug!(
                channel = channel.name(),
                "channel is switched off; skipping"
            );
            delivered(channel.name(), "skipped");
            continue;
        }
        let started = std::time::Instant::now();
        let result = channel.deliver(alert).await;
        metrics::histogram!(
            "notification_channel_duration_seconds",
            "channel" => channel.name()
        )
        .record(started.elapsed().as_secs_f64());

        if let Err(e) = result {
            tracing::warn!(channel = channel.name(), error = %e, "external delivery failed");
            delivered(channel.name(), "error");
        } else {
            delivered(channel.name(), "ok");
        }
    }
}

/// Counts one channel's delivery attempt.
///
/// The only signal a *fast-failing* relay produces. A relay that hangs stalls the consumer and
/// shows up as an undraining backlog; one that refuses immediately is logged, acked and
/// forgotten, so without this, "delivering nothing" and "nothing to deliver" are identical
/// from outside the process.
fn delivered(channel: &'static str, result: &'static str) {
    metrics::counter!(
        "notifications_delivered_total",
        "channel" => channel,
        "result" => result,
    )
    .increment(1);
}

#[cfg(test)]
mod tests {
    use super::{announceable, broadcastable, inbox_allows, live_allows};
    use tankovault_domain::{ChapterAccess, UserId};
    use time::OffsetDateTime;

    fn watcher(
        in_app_restricted: bool,
        push_restricted: bool,
    ) -> tankovault_db::repo::tracking::Watcher {
        tankovault_db::repo::tracking::Watcher {
            user_id: UserId::new(),
            status: tankovault_domain::WatchStatus::Reading,
            prefs: tankovault_domain::NotificationPrefs::default(),
            progress: None,
            in_app_restricted,
            push_restricted,
        }
    }

    /// Pins the two notification purposes as independent: restricting `notify.push` keeps the
    /// inbox row and drops only the live push, and restricting `notify.in_app` drops the row.
    #[test]
    fn each_notification_purpose_is_honoured_on_its_own() {
        let now = OffsetDateTime::now_utc();
        let free = watcher(false, false);
        assert!(inbox_allows(&free) && live_allows(&free, now));
        let push = watcher(false, true);
        assert!(inbox_allows(&push));
        assert!(!live_allows(&push, now));
        let in_app = watcher(true, false);
        assert!(!inbox_allows(&in_app));
    }

    /// The bug: the fan-out never looked at `access`, so a chapter the provider had published
    /// behind a paywall fired a "new chapter" notification at every watcher, the exact failure
    /// migration `0047` was written to prevent, on the one surface that migration did not reach.
    /// A reader with no early-access opt-in for the provider was sent to a page that answers with
    /// a paywall, for a chapter their unread count correctly refused to show.
    #[test]
    fn a_paywalled_chapter_is_announced_only_to_the_readers_who_bought_it() {
        let paid = UserId::new();
        let unpaid = UserId::new();
        let opted_in = [paid];

        assert!(announceable(ChapterAccess::EarlyAccess, &opted_in, paid));
        assert!(!announceable(ChapterAccess::EarlyAccess, &opted_in, unpaid));
        // A free chapter needs no opt-in and does not consult the list.
        assert!(announceable(ChapterAccess::Free, &[], unpaid));
    }

    /// The external channels are broadcasts with no reader behind them to check, so a locked
    /// chapter must not reach them at all: there is no "only the payers" to narrow to.
    #[test]
    fn a_paywalled_chapter_never_reaches_a_broadcast_channel() {
        assert!(broadcastable(ChapterAccess::Free));
        assert!(!broadcastable(ChapterAccess::EarlyAccess));
    }
}
