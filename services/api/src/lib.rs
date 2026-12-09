//! Owns the `api` service's library surface: the route table, shared [`AppState`], and the
//! [`openapi`] schema export. `main.rs` is the thin entrypoint.

// Handlers are `pub` for the router and `openapi::ApiDoc`; containing modules stay private.
#![expect(
    unreachable_pub,
    reason = "a service crate with a thin lib target for its tests; handlers are `pub` for \
              utoipa's generated siblings, not for an external consumer"
)]

pub mod config;
pub mod openapi;

mod account_gate;
mod admin;
mod audit;
mod auth;
mod branding;
mod cache;
mod client;
mod content_gate;
mod erasure_jobs;
mod error;
mod export_jobs;
mod features;
mod legal;
mod mailer;
mod me;
mod mfa;
pub mod passkey;
mod privacy_download;
mod secret;
mod series;
pub mod session_host;
mod slug;
mod state;
mod step_up;
pub mod stream_tickets;
mod upstream;
mod views;

use axum::Router;
use axum::extract::DefaultBodyLimit;
pub use branding::Branding;
pub use cache::{ADMIN_STATS_TTL, Cached};
pub use client::ClientChannel;
pub use export_jobs::ExportJobs;
pub use legal::legal_documents;
pub use passkey::{RelyingParty, SharedRelyingParty};
pub use state::AppState;
// The header a step-up grant is presented in. Public so the test harness can set it without
// hard-coding a string that would then be free to drift from the extractor that reads it.
pub use step_up::STEP_UP_HEADER;
use tankovault_config::{RateLimitConfig, SecurityConfig};
use tankovault_domain::Feature;
use tankovault_service::{
    FeatureGate, FeatureLayer, Health, HttpStack, MetricsRegistry, RateLimiter, RouteClassifier,
    RouteFeatures,
};
pub use upstream::Upstream;
use utoipa::OpenApi as _;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use utoipa_scalar::{Scalar, Servable};

/// The whole specification, every documented route merged into [`openapi::ApiDoc`].
///
/// The router half is discarded, so this is safe to call outside a running service; it is what
/// `xtask openapi` serialises to `openapi.json`.
#[must_use]
pub fn full_openapi() -> utoipa::openapi::OpenApi {
    let mut api = reader_routes().split_for_parts().1;
    api.merge(admin_routes().split_for_parts().1);
    api
}

/// Which rate-limit budget each route family draws from.
///
/// Anything unlisted falls back to the global budget: a new route is limited from the
/// moment it exists, not unlimited until someone classifies it.
#[must_use]
pub fn route_classifier() -> RouteClassifier {
    RouteClassifier::new()
        // Online-guessing surface: `login/start` is unauthenticated and mints a row per call,
        // so leaving passkeys unclassified would let it fill `webauthn_ceremonies` freely.
        .auth("/v1/auth")
        // Verifies an argon2id hash before issuing a challenge: the same guessing surface as
        // `/v1/auth`, so a stolen access token must not buy a looser-rate password oracle.
        .auth("/v1/me/passkeys/register/start")
        // The step-up prompt takes a six-digit code, a recovery code, or a password. It is the
        // online-guessing surface of the second factor and, unlike the sign-in second leg, it
        // has no per-challenge attempt counter to fall back on: the session is already valid,
        // so there is no challenge row to exhaust. This limit is per address; the per-account
        // bound is `auth::throttle`.
        .auth("/v1/me/step-up")
        // Enrolment writes ceremony rows and issues secrets on demand, from an authenticated
        // caller. Same reasoning as `/v1/me/passkeys/register/start`.
        .auth("/v1/me/mfa")
        // Cheap to ask for, expensive to serve, however they are called.
        .expensive("/v1/me/export")
        // Starting an export job queues a read of the whole record; the reads that poll it are
        // cheap and stay on the global budget.
        .expensive_write("/v1/me/privacy/exports")
        // Decrypts and streams up to a gigabyte for whoever holds the ticket.
        .expensive("/v1/privacy/downloads")
        // A backup is the whole watchlist in one response, and an import resolves and rewrites
        // up to ten thousand entries in one transaction.
        .expensive("/v1/me/watchlist/export")
        .expensive("/v1/me/watchlist/import")
        .expensive("/v1/me/sync/{provider}/push")
        .expensive("/v1/me/sync/{provider}/pull")
        .expensive("/v1/admin/providers/{id}/test")
        .expensive("/v1/admin/series/merge")
        // A sweep re-blocks the whole catalogue; a key rebuild rewrites every normalized
        // title. These are the heaviest calls the console can make.
        .expensive("/v1/admin/merge-candidates/sweep")
        // The exhaustive run is that sweep drawn until the shortlists are dry. `_write` because
        // the console polls the `GET` of the same path every few seconds for as long as a run
        // lasts, and the whole point of the poll is that it stays cheap.
        .expensive_write("/v1/admin/merge-candidates/sweep-all")
        .expensive("/v1/admin/matching/rebuild-keys")
        // A bulk delete cascades up to 500 series into a dozen tables in one request, and a
        // purge start or cancel is a destructive act. Reads of the same family, including the
        // purge status the console polls, stay on the global budget.
        .expensive_write("/v1/admin/catalogue")
        // A model rebuild walks the whole catalogue: the same class as a merge sweep, and for
        // the same reason.
        .expensive("/v1/admin/recommendations/rebuild")
        // Only mutating admin calls draw from the tight budget, so read-heavy console pages
        // aren't throttled for merely loading.
        .expensive_write("/v1/admin/scans")
        .expensive_write("/v1/admin/sync")
        // Disclosing another person's whole record, and the erasure that follows an erasure
        // request, are as heavy as the self-service versions already classified above.
        .expensive("/v1/admin/privacy/requests/{id}/export")
        // Written out: the rule above covers it only because one path spells the other.
        .expensive("/v1/admin/privacy/requests/{id}/export-job")
        .expensive("/v1/admin/privacy/requests/{id}/fulfil-erasure")
        .expensive_write("/v1/admin/privacy/jobs")
        .expensive("/v1/admin/users/{id}")
}

/// Which [`Feature`] each route family belongs to.
///
/// Deliberately not exhaustive: an unlisted route is ungated. That is right for the substrate
/// (credential endpoints, the features probe, the ops router), since switching those off
/// would be turning the service off, not a feature decision.
#[must_use]
pub fn route_features() -> RouteFeatures {
    // Gates come from the single declaration in `tankovault_contracts::sync`, so the API
    // and sync service cannot drift apart on which routes are gated.
    let sync = tankovault_contracts::sync::sync_route_features()
        .iter()
        .fold(RouteFeatures::new(), |table, (suffix, feature)| {
            table.gate(format!("/v1/me/sync{suffix}"), *feature)
        });

    sync
        // --- public catalogue ---
        .gate("/v1/series", Feature::CatalogueBrowse)
        // Longer prefix, so it wins over the browse gate above: similarity is the recommender's
        // surface, and an operator who switches recommendations off must not be left with a
        // "similar" rail served by a model they disabled.
        .gate("/v1/series/{id}/similar", Feature::CatalogueRecommendations)
        .gate("/v1/tags", Feature::CatalogueBrowse)
        .gate("/v1/providers", Feature::CatalogueBrowse)
        // --- accounts ---
        .gate("/v1/auth/register", Feature::AccountsRegistration)
        .gate("/v1/auth/password", Feature::AccountsPasswordReset)
        .gate("/v1/auth/verify-email", Feature::AccountsEmailVerification)
        .gate("/v1/me/profile", Feature::AccountsProfile)
        .gate("/v1/me/sessions", Feature::AccountsSessions)
        // Both halves of passkeys share one flag: switching off sign-in without also
        // disabling management would leave a live credential the owner can't revoke.
        .gate("/v1/auth/passkey", Feature::AccountsPasskeys)
        .gate("/v1/me/passkeys", Feature::AccountsPasskeys)
        // Enrolment only. Neither `/v1/auth/mfa/*` (the sign-in second leg) nor `/v1/me/step-up`
        // is gated, and that is deliberate: switching the feature off must not disarm the
        // factors already enrolled. A gated sign-in leg would let a flag flip turn "this
        // account needs a second factor" into "this account cannot finish signing in", and a
        // gated step-up would leave every sensitive action permanently refused.
        .gate("/v1/me/mfa", Feature::AccountsMfa)
        // --- privacy ---
        .gate("/v1/me/export", Feature::PrivacySelfExport)
        // Exact: `DELETE /v1/me` is self-service erasure, and `/v1/me` is the prefix of the
        // entire signed-in surface. A prefix rule would switch off the whole app.
        .gate_path("/v1/me", Feature::PrivacySelfErasure)
        .gate("/v1/me/privacy", Feature::PrivacyRequests)
        .gate("/v1/admin/privacy", Feature::PrivacyRequests)
        // Longer prefixes, so they win over the two rules above.
        .gate("/v1/me/privacy/exports", Feature::PrivacyAsyncExport)
        .gate("/v1/privacy/downloads", Feature::PrivacyAsyncExport)
        .gate(
            "/v1/admin/privacy/requests/{id}/export-job",
            Feature::PrivacyAsyncExport,
        )
        .gate("/v1/admin/privacy/jobs", Feature::PrivacyAsyncErasure)
        // --- tracking ---
        .gate("/v1/me/watchlist", Feature::TrackingWatchlist)
        // One rule covers the whole progress family, including the bulk mark-read-to write.
        // `feature_gating.rs` checks every gated prefix matches a published route.
        .gate("/v1/me/progress", Feature::TrackingProgress)
        .gate("/v1/me/feed", Feature::TrackingFeed)
        .gate("/v1/me/continue", Feature::TrackingFeed)
        .gate("/v1/me/stats", Feature::TrackingStats)
        .gate("/v1/me/recommendations", Feature::CatalogueRecommendations)
        .gate("/v1/me/taste", Feature::CatalogueRecommendations)
        // --- notifications ---
        .gate("/v1/me/notifications", Feature::NotificationsInApp)
        .gate("/v1/me/stream", Feature::NotificationsLive)
        .gate(
            "/v1/me/notification-prefs",
            Feature::NotificationsPreferences,
        )
        // --- operator surfaces ---
        .gate("/v1/admin/providers", Feature::AdminProviders)
        .gate("/v1/admin/providers/{id}/test", Feature::AdminAdapterTest)
        .gate(
            "/v1/admin/providers/{id}/resolve",
            Feature::AdminAdapterTest,
        )
        // Reads stay reachable when manual scanning is off: an operator who has just disabled
        // scan triggers still needs the history that made them do it. Exact, not a prefix, so
        // the cancellations beneath it stay reachable too: switching triggering off is usually
        // a response to a queue that is already the problem, and taking the stop button away at
        // that moment is the last thing this flag should do.
        .gate_path_writes("/v1/admin/scans", Feature::ScanningManual)
        .gate("/v1/admin/merge-candidates", Feature::ScanningMergeQueue)
        .gate("/v1/admin/series/merge", Feature::ScanningMergeQueue)
        // Longest prefix overrides the rule above for the sweeps, the routes here that delete
        // series. The control plane re-checks the same flag independently.
        .gate(
            "/v1/admin/merge-candidates/sweep",
            Feature::ScanningAutoMerge,
        )
        // Written out, not left to the rule above. Prefixes match as raw strings, so `…/sweep`
        // covers `…/sweep-all` only because one spells the other; rename the first and the
        // exhaustive run, which deletes series by the hundred, silently loses its flag.
        .gate(
            "/v1/admin/merge-candidates/sweep-all",
            Feature::ScanningAutoMerge,
        )
        // Covers the key rebuild and the automatic-merge policy. The policy deliberately does
        // *not* follow `ScanningAutoMerge`, for the reason the merge journal's reads do not:
        // an operator who has just switched automatic merging off because it over-merged is
        // exactly the one who needs to read and correct the policy before switching it back on.
        .gate("/v1/admin/matching", Feature::ScanningMergeQueue)
        .gate("/v1/admin/catalogue", Feature::AdminCatalogue)
        // The merge journal follows the sweep it records: with automatic merging switched off
        // there are no new decisions, but the ones already taken are exactly what an operator
        // switching it off wants to read, so the *reads* stay open and only the revert closes.
        .gate_writes("/v1/admin/merge-decisions", Feature::ScanningAutoMerge)
        .gate("/v1/admin/sync", Feature::AdminSync)
        .gate("/v1/admin/audit", Feature::AdminAudit)
        .gate("/v1/admin/stats", Feature::AdminStats)
        .gate("/v1/admin/users", Feature::AdminUsers)
        .gate("/v1/admin/permissions", Feature::AdminUsers)
        .gate("/v1/admin/feature-flags", Feature::AdminFeatureFlags)
        .gate("/v1/admin/recommendations", Feature::AdminRecommendations)
}

/// Assembles the full route table and the shared middleware stack.
///
/// The ops probes (`/health`, `/ready`, metrics) are merged in **outside** the middleware
/// stack: a rate limit or body cap must never make a healthy replica look unhealthy.
///
/// `admin_pool` serves every `/v1/admin` route; `state.pool` serves the rest. They are separate
/// pools because Postgres's `statement_timeout` is fixed per connection: a reader's route and an
/// operator's aggregate cannot share a ceiling without one of them being wrong, and a console
/// query exhausting connections must not queue a reader's Home load behind it.
pub fn build_router(
    state: AppState,
    admin_pool: tankovault_db::PgPool,
    security: &SecurityConfig,
    rate_limit: &RateLimitConfig,
    metrics: MetricsRegistry,
    health: Health,
    redis: Option<tankovault_service::ratelimit::RedisStoreHandle>,
) -> Router {
    let (readers, mut api) = reader_routes().split_for_parts();
    let (admin, admin_api) = admin_routes().split_for_parts();
    api.merge(admin_api);
    let admin_state = AppState {
        export_jobs: state.export_jobs.on_pool(admin_pool.clone()),
        pool: admin_pool,
        ..state.clone()
    };
    let router = readers
        .with_state(state.clone())
        .merge(admin.with_state(admin_state));

    let limiter = RateLimiter::from_config(rate_limit, route_classifier(), redis);
    let features = FeatureLayer::new(state.features.clone(), route_features());

    // Feature enforcement runs inside the shared stack: a refused request must still count
    // against the rate limit and get a request id.
    //
    // `/scalar` publishes every admin path and exact request bodies with no auth gate; off
    // by default in production.
    let router = if security.expose_api_docs {
        router.merge(Scalar::with_url("/scalar", api))
    } else {
        router
    };

    let principal = bearer_principal_resolver(state.sessions.clone());

    let app = HttpStack::new(security, metrics.clone())
        .with_rate_limit(limiter)
        .with_principal(Some(principal))
        .with_secret_path_prefix(tankovault_service::http::EXPORT_DOWNLOAD_PREFIX)
        .apply(
            router
                .layer(axum::middleware::from_fn_with_state(
                    features,
                    tankovault_service::flags::enforce,
                ))
                // Outside the feature gate, so it runs first: a deployment that admits no
                // anonymous callers must not answer one with an inventory of the features it
                // has switched off. See `crate::account_gate`.
                .layer(axum::middleware::from_fn_with_state(
                    state,
                    account_gate::enforce,
                )),
        );

    app.merge(tankovault_service::ops_router(health, metrics))
}

/// Identifies the caller from a `Bearer` access token, for per-account rate limiting.
///
/// The signature is verified first: an unverified header would let any caller mint unlimited
/// fresh buckets. Cheaper than [`crate::state::AuthUser`] (no DB round trip or permission
/// check), since this only needs to name a bucket; the handler refuses a suspended account.
fn bearer_principal_resolver(
    sessions: std::sync::Arc<crate::session_host::TankoSessions>,
) -> tankovault_service::http::PrincipalResolver {
    std::sync::Arc::new(move |headers: &axum::http::HeaderMap| {
        let token = crate::session_host::presented_token(headers)?;
        let user = crate::session_host::token_subject(&sessions, token)?;
        Some(user.as_uuid().to_string())
    })
}

/// Loads the deployment's flag overrides and keeps them fresh for the lifetime of the process.
///
/// Awaited before the listener binds, so the first request after a deploy sees the operator's
/// stored decisions instead of briefly reverting to compiled defaults.
pub async fn install_feature_gate(
    pool: tankovault_db::PgPool,
    cfg: &tankovault_config::FeaturesConfig,
    shutdown: tokio_util::sync::CancellationToken,
) -> FeatureGate {
    let gate = FeatureGate::new(std::sync::Arc::new(
        tankovault_service::PostgresFlagSource::new(pool),
    ));
    gate.spawn_refresh(cfg.refresh_interval(), shutdown).await;
    gate
}

/// Loads the deployment's tuning overrides and keeps them fresh for the lifetime of the process.
///
/// Shares [`tankovault_config::FeaturesConfig`]'s interval instead of adding a second one: both
/// snapshots answer "what did the operator decide", both are cheap single-table reads, and a
/// second knob would only create a window where the two disagree.
pub async fn install_tunables(
    pool: tankovault_db::PgPool,
    cfg: &tankovault_config::FeaturesConfig,
    shutdown: tokio_util::sync::CancellationToken,
) -> tankovault_service::TunableSet {
    let set = tankovault_service::TunableSet::new(std::sync::Arc::new(
        tankovault_service::PostgresTunableSource::new(pool),
    ));
    set.spawn_refresh(cfg.refresh_interval(), shutdown).await;
    set
}

/// Reconciles the deployment's owner at boot: promotes an account to super user if none holds the
/// grant, then gives whoever holds it a stored row for every grantable capability it lacks.
///
/// The promotion runs here because the installer's claim only covers an empty database. Any
/// deployment that gained accounts before it was seeded, or that erased its owner, has no route
/// back to an owner otherwise: the grant is deliberately unforgeable through the API, so no
/// administrator can restore it, and the console gives no sign that it is missing.
///
/// The top-up runs here because the seed that writes an owner's grants is create-only. A capability
/// added after an account is created is one the console would never show against it, so the owner's
/// checklist reads as a shrinking subset of the deployment while their actual access is unchanged.
/// Boot is the one moment the set of capabilities this build defines is known and the database is
/// reachable.
///
/// A failure of either is logged and does not abort the boot. Every permission check keeps
/// working, since the super user grant answers them by implication, and refusing to serve the
/// whole edge over a reconciliation query would turn a cosmetic gap into an outage.
pub async fn ensure_deployment_owner(pool: &tankovault_db::PgPool) {
    match tankovault_db::repo::permissions::ensure_super_user(pool).await {
        Ok(Some(user_id)) => tracing::warn!(
            user_id = %user_id.as_uuid(),
            "this deployment had no super user; promoted its earliest active administrator"
        ),
        Ok(None) => {}
        Err(error) => tracing::error!(
            %error,
            "could not reconcile the deployment's super user; continuing without it"
        ),
    }

    // Attempted even when the step above failed: that failure may just mean an owner already
    // exists, and the top-up is what makes a capability added this release visible on the
    // owner's account.
    match tankovault_db::repo::permissions::grant_all_to_super_user(pool).await {
        Ok(added) if !added.is_empty() => tracing::info!(
            granted = ?added,
            "granted the super user the capabilities added since their account was created"
        ),
        Ok(_) => {}
        Err(error) => tracing::error!(
            %error,
            "could not top up the super user's stored grants; their access is unaffected"
        ),
    }
}

/// `/v1/me/watchlist`: the list, its entries, bulk edits, and backup and restore.
fn watchlist_routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(me::watchlist))
        .routes(routes!(me::watchlist_summary))
        // Bulk sits before the `{series_id}` sibling for readability only: `matchit` prefers the
        // static segment regardless, and a `series_id` is a uuid, so `bulk` can never be one.
        .routes(routes!(
            me::bulk_update_watchlist,
            me::bulk_remove_watchlist
        ))
        .routes(routes!(
            me::get_watchlist_entry,
            me::put_watchlist,
            me::delete_watchlist
        ))
        .routes(routes!(me::export_watchlist))
        .routes(routes!(
            me::watchlist_import_pending,
            me::clear_watchlist_import_pending
        ))
        // A router of their own so the raised body limit reaches these two routes and no other;
        // see `me::IMPORT_BODY_LIMIT`.
        .merge(
            OpenApiRouter::new()
                .routes(routes!(me::preview_watchlist_import))
                .routes(routes!(me::import_watchlist))
                .layer(DefaultBodyLimit::max(me::IMPORT_BODY_LIMIT)),
        )
}

/// Every route a reader, a signed-out visitor or the native client reaches, served from the
/// interactive pool. With [`admin_routes`], shared by [`full_openapi`] and [`build_router`] so
/// the specification and the served routes cannot drift apart.
fn reader_routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::with_openapi(openapi::ApiDoc::openapi())
        // auth
        .routes(routes!(auth::register))
        .routes(routes!(auth::login))
        .routes(routes!(auth::refresh))
        .routes(routes!(auth::logout))
        .routes(routes!(auth::forgot_password))
        .routes(routes!(auth::reset_password))
        .routes(routes!(auth::verify_email))
        .routes(routes!(auth::resend_verification))
        // auth: passkey login (two legs: challenge, then signed assertion)
        .routes(routes!(auth::passkey_login_start))
        .routes(routes!(auth::passkey_login_finish))
        .routes(routes!(auth::mfa_security_key_start))
        .routes(routes!(auth::mfa_verify))
        // public series
        .routes(routes!(series::list))
        .routes(routes!(series::detail))
        .routes(routes!(series::chapters))
        .routes(routes!(series::chapters_by_source))
        .routes(routes!(series::similar))
        .routes(routes!(series::tags))
        // public provider list for the Discover filter (§9.3)
        .routes(routes!(series::providers))
        // Legal documents, deliberately unauthenticated: registering is the act of accepting
        // the Terms, so the register form has to be able to link them to a signed-out reader.
        .routes(routes!(legal::legal_index))
        .routes(routes!(legal::legal_document))
        // What this deployment calls itself. Unauthenticated for the same reason: the sign-in
        // card carries the wordmark, and it renders before anyone has a session.
        .routes(routes!(branding::branding))
        .routes(routes!(features::features))
        // Which releases the native client may move to, and how far. Unauthenticated because the
        // updater runs from the moment the app starts, session or not.
        .routes(routes!(client::client_channel))
        // me
        .merge(watchlist_routes())
        // The per-series half of the source preference; the global half is under
        // `/v1/me/source-preferences` with the other account settings.
        .routes(routes!(me::put_source_pin, me::delete_source_pin))
        .routes(routes!(me::get_progress, me::put_progress))
        .routes(routes!(me::put_chapter_progress))
        .routes(routes!(me::mark_read_to))
        .routes(routes!(me::bulk_mark_read))
        .routes(routes!(me::put_sync_excluded))
        .routes(routes!(me::put_sync_override))
        .routes(routes!(me::feed))
        // reading dashboard, recommendations and stats (§9.3)
        .routes(routes!(me::continue_reading))
        .routes(routes!(me::recommendations))
        .routes(routes!(me::feedback))
        .routes(routes!(me::taste))
        .routes(routes!(me::stats))
        // account settings (§9.4)
        .routes(routes!(me::patch_profile))
        .routes(routes!(me::change_password))
        .routes(routes!(me::sessions))
        .routes(routes!(me::delete_session))
        // account settings: passkeys the caller has registered, and the ceremony that adds one
        .routes(routes!(me::list_passkeys))
        .routes(routes!(me::passkey_register_start))
        .routes(routes!(me::passkey_register_finish))
        .routes(routes!(me::rename_passkey, me::delete_passkey))
        .routes(routes!(me::mfa_status))
        .routes(routes!(me::begin_totp, me::delete_totp))
        .routes(routes!(me::confirm_totp))
        .routes(routes!(me::security_key_register_start))
        .routes(routes!(me::security_key_register_finish))
        .routes(routes!(me::rename_security_key, me::delete_security_key))
        .routes(routes!(me::regenerate_recovery_codes))
        .routes(routes!(me::step_up))
        .routes(routes!(me::step_up_security_key_start))
        .routes(routes!(me::step_up_security_key_finish))
        .routes(routes!(me::notification_prefs, me::put_notification_prefs))
        .routes(routes!(me::source_preferences, me::put_source_preferences))
        // The reader's half of the adult gate. Ungated on purpose; see `me::content`.
        .routes(routes!(me::content_prefs, me::put_content_prefs))
        .routes(routes!(me::notifications))
        .routes(routes!(me::mark_read))
        // GDPR data-subject rights: portability (Art. 20) and erasure (Art. 17), plus the
        // tracked request queue that covers the rights those two cannot serve directly
        .routes(routes!(me::export_data))
        .routes(routes!(me::delete_account))
        .routes(routes!(
            me::list_privacy_requests,
            me::create_privacy_request
        ))
        .routes(routes!(me::cancel_privacy_request))
        .routes(routes!(me::list_processing_restrictions))
        .routes(routes!(me::list_export_jobs, me::start_export_job))
        .routes(routes!(me::get_export_job, me::delete_export_job))
        .routes(routes!(me::export_download_ticket))
        .routes(routes!(privacy_download::download_export_volume))
        // live SSE stream and the mint for its query credential (a single-use ticket, not the
        // access token). Both gated by the one `/v1/me/stream` prefix rule below.
        .routes(routes!(me::stream, me::stream_ticket))
        // me: external sync, provider-keyed (proxied to the sync service)
        .routes(routes!(me::sync_providers))
        .routes(routes!(me::sync_authorize_url))
        .routes(routes!(me::sync_status))
        .routes(routes!(me::sync_disconnect))
        .routes(routes!(me::sync_callback))
        .routes(routes!(me::sync_push))
        .routes(routes!(me::sync_pull))
        // me: automatic-sync policy, conflicts and history
        .routes(routes!(me::sync_settings, me::sync_settings_patch))
        .routes(routes!(me::sync_conflicts))
        .routes(routes!(me::sync_resolve_conflict))
        .routes(routes!(me::sync_history))
}

/// Every `/v1/admin` route, served from the admin pool.
fn admin_routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        // admin: sync visibility and operator actions
        .routes(routes!(admin::list_sync_accounts))
        .routes(routes!(
            admin::list_sync_mappings,
            admin::upsert_sync_mapping
        ))
        .routes(routes!(admin::list_sync_mappings_for_series))
        .routes(routes!(admin::list_unmapped_series))
        .routes(routes!(admin::list_unmatched_remote))
        .routes(routes!(admin::list_suggestions))
        .routes(routes!(admin::assign_remote_entry))
        .routes(routes!(admin::admin_sync_pull))
        .routes(routes!(admin::admin_sync_push))
        .routes(routes!(admin::admin_sync_unlink))
        .routes(routes!(admin::clear_sync_mapping))
        .routes(routes!(admin::enrichment_status))
        .routes(routes!(
            admin::mapping_reverify_status,
            admin::start_mapping_reverify
        ))
        // admin
        .routes(routes!(admin::system_stats))
        .routes(routes!(admin::audit_log))
        .routes(routes!(admin::list_providers, admin::create_provider))
        .routes(routes!(admin::provider_stats))
        .routes(routes!(admin::update_provider, admin::delete_provider))
        .routes(routes!(admin::set_provider_state))
        .routes(routes!(admin::list_provider_presets))
        .routes(routes!(admin::set_provider_preset_lock))
        .routes(routes!(admin::test_adapter))
        .routes(routes!(admin::resolve_provider))
        // admin: user administration (directory, identity, suspension, sessions, grants,
        // erasure, and the catalogue of what can be granted)
        .routes(routes!(admin::list_users))
        .routes(routes!(
            admin::get_user,
            admin::update_user,
            admin::delete_user
        ))
        .routes(routes!(admin::set_user_status))
        .routes(routes!(admin::set_user_permissions))
        .routes(routes!(admin::revoke_user_sessions))
        .routes(routes!(admin::verify_user_email))
        .routes(routes!(admin::permission_catalogue))
        // admin: the deployment control plane, every feature and its switch
        .routes(routes!(admin::list_flags))
        .routes(routes!(admin::set_flag, admin::reset_flag))
        // admin: the recommender's control plane (model health, tuning, and the rebuild that
        // makes a change to a build-time value take effect)
        .routes(routes!(admin::model_health))
        .routes(routes!(admin::list_tunables))
        .routes(routes!(admin::set_tunable, admin::reset_tunable))
        .routes(routes!(admin::rebuild_model))
        // admin: the GDPR data-subject request queue and its fulfilment
        .routes(routes!(admin::list_privacy_queue))
        .routes(routes!(admin::claim_privacy_request))
        .routes(routes!(admin::resolve_privacy_request))
        .routes(routes!(admin::extend_privacy_request))
        .routes(routes!(admin::lift_restriction))
        .routes(routes!(admin::export_subject_data))
        .routes(routes!(admin::start_subject_export_job))
        .routes(routes!(admin::fulfil_erasure))
        .routes(routes!(admin::list_erasure_jobs))
        .routes(routes!(admin::get_erasure_job))
        .routes(routes!(admin::retry_erasure_job))
        .routes(routes!(admin::audit_actions))
        .routes(routes!(admin::list_scans, admin::trigger_scan))
        .routes(routes!(admin::scan_failures))
        .routes(routes!(admin::scan_failure_groups))
        .routes(routes!(admin::clear_scan_failures))
        // Registered before `get_scan`, whose `{run_id}` would otherwise swallow the literals.
        .routes(routes!(admin::scan_summary))
        .routes(routes!(admin::scan_activity))
        .routes(routes!(admin::cancel_scans))
        .routes(routes!(admin::cancel_scan))
        .routes(routes!(admin::scan_run_detail))
        // The console's one live stream. Deliberately absent from the feature-gate table
        // above: it carries two payloads behind two different features, and one prefix rule
        // would close the whole stream when either is off. The handler gates per event.
        .routes(routes!(admin::admin_stream))
        .routes(routes!(admin::scan_stream))
        .routes(routes!(admin::get_scan))
        // admin: catalogue maintenance (the operator's series list, bulk deletion, the purge)
        .routes(routes!(admin::list_catalogue))
        .routes(routes!(admin::catalogue_summary))
        .routes(routes!(admin::bulk_delete_series))
        .routes(routes!(
            admin::purge_catalogue,
            admin::catalogue_purge_status
        ))
        .routes(routes!(admin::cancel_catalogue_purge))
        .merge(merge_routes())
        .routes(routes!(admin::list_sync_decisions))
        .routes(routes!(admin::revert_sync_decision))
        .routes(routes!(admin::flag_sync_decision))
}

/// The canonicalisation routes: review queue, merges, splits and the merge journal.
fn merge_routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(admin::list_merge_candidates))
        .routes(routes!(admin::dismiss_merge_candidate))
        .routes(routes!(admin::dismiss_merge_candidates))
        .routes(routes!(admin::label_merge_candidate))
        .routes(routes!(admin::merge_series))
        .routes(routes!(admin::split_series))
        .routes(routes!(admin::sweep_merge_candidates))
        .routes(routes!(
            admin::sweep_all_merge_candidates,
            admin::full_merge_sweep_status
        ))
        .routes(routes!(admin::rebuild_matching_keys))
        .routes(routes!(admin::get_merge_policy))
        .routes(routes!(admin::set_merge_policy, admin::reset_merge_policy))
        .routes(routes!(admin::list_merge_decisions))
        .routes(routes!(admin::get_merge_decision))
        .routes(routes!(admin::revert_merge_decision))
        .routes(routes!(admin::revert_merge_decisions))
        .routes(routes!(admin::flag_merge_decision))
}

/// Connects to NATS, best effort, for the live notification relay. Returns `None` when
/// unconfigured or unreachable, so `/v1/me/stream` degrades to `503` while the edge keeps serving.
pub async fn connect_bus(
    nats: Option<&tankovault_config::NatsConfig>,
    tls: Option<&tankovault_config::ResolvedTls>,
) -> Option<tankovault_bus::Bus> {
    let Some(nats) = nats else {
        tracing::info!("no NATS configured; /v1/me/stream disabled");
        return None;
    };
    match tankovault_bus::Bus::connect(&nats.url, tls).await {
        Ok(bus) => {
            tracing::info!("connected to NATS for live notification relay");
            Some(bus)
        }
        Err(e) => {
            tracing::warn!(error = %e, "NATS unreachable; /v1/me/stream disabled");
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::Method;
    use tankovault_service::RouteClass;

    #[test]
    fn credential_routes_draw_from_the_auth_budget() {
        let classifier = route_classifier();
        assert_eq!(
            classifier.classify(&Method::POST, "/v1/auth/login"),
            RouteClass::Auth
        );
        assert_eq!(
            classifier.classify(&Method::POST, "/v1/auth/register"),
            RouteClass::Auth
        );
        assert_eq!(
            classifier.classify(&Method::POST, "/v1/auth/password/reset"),
            RouteClass::Auth
        );
    }

    #[test]
    fn the_data_export_is_expensive_not_ordinary() {
        // `/v1/me` is otherwise unclassified; longest-prefix is what keeps this in budget.
        assert_eq!(
            route_classifier().classify(&Method::GET, "/v1/me/export"),
            RouteClass::Expensive
        );
    }

    #[test]
    fn disclosing_or_erasing_another_person_is_expensive() {
        let classifier = route_classifier();
        assert_eq!(
            classifier.classify(&Method::GET, "/v1/admin/privacy/requests/{id}/export"),
            RouteClass::Expensive
        );
        assert_eq!(
            classifier.classify(&Method::DELETE, "/v1/admin/users/{id}"),
            RouteClass::Expensive
        );
    }

    #[test]
    fn ordinary_reads_fall_back_to_the_global_budget() {
        let classifier = route_classifier();
        assert_eq!(
            classifier.classify(&Method::GET, "/v1/series"),
            RouteClass::Global
        );
        assert_eq!(
            classifier.classify(&Method::GET, "/v1/me/watchlist"),
            RouteClass::Global
        );
    }

    #[test]
    fn the_substrate_is_never_behind_a_flag() {
        // Turning off sign-in, the features probe or ops is turning the service off,
        // not a product decision, so these must have no rule at all.
        let features = route_features();
        for path in [
            "/v1/auth/login",
            "/v1/auth/refresh",
            "/v1/auth/logout",
            "/v1/features",
            "/health",
            "/ready",
        ] {
            assert_eq!(
                features.required(&Method::POST, path),
                None,
                "{path} must not be gated"
            );
        }
    }

    #[test]
    fn the_scan_history_survives_disabling_manual_scans() {
        let features = route_features();
        assert_eq!(features.required(&Method::GET, "/v1/admin/scans"), None);
        assert_eq!(
            features.required(&Method::POST, "/v1/admin/scans"),
            Some(Feature::ScanningManual)
        );
    }

    #[test]
    fn the_finer_sync_routes_beat_the_broad_one() {
        let features = route_features();
        assert_eq!(
            features.required(&Method::GET, "/v1/me/sync/providers"),
            Some(Feature::SyncExternal)
        );
        assert_eq!(
            features.required(&Method::GET, "/v1/me/sync/conflicts"),
            Some(Feature::SyncConflictReview)
        );
        assert_eq!(
            features.required(&Method::GET, "/v1/me/sync/history"),
            Some(Feature::SyncHistory)
        );
    }

    /// Every suffix in the shared declaration is actually gated under this tier's prefix.
    ///
    /// The bug: the two tiers kept independent tables that drifted apart, gating `/conflicts` and
    /// `/history` but not `/push-series`, with nothing asserting they agreed. `services/sync`
    /// carries the mirror of this test.
    #[test]
    fn the_shared_sync_declaration_is_applied_under_this_tier_s_prefix() {
        let features = route_features();
        for (suffix, expected) in tankovault_contracts::sync::sync_route_features() {
            let path = format!("/v1/me/sync{suffix}");
            assert_eq!(
                features.required(&Method::GET, &path),
                Some(*expected),
                "{path} is not gated by the feature the shared declaration names"
            );
        }
    }

    #[test]
    fn the_recovery_paths_are_gated_only_by_features_that_cannot_be_switched_off() {
        // Both surfaces *are* declared, so the table is complete, but their features are
        // locked, so declaring them cannot lock anybody out.
        let features = route_features();
        for (path, expected) in [
            ("/v1/admin/users", Feature::AdminUsers),
            ("/v1/admin/feature-flags", Feature::AdminFeatureFlags),
        ] {
            assert_eq!(features.required(&Method::GET, path), Some(expected));
            assert!(expected.is_locked(), "{expected} must be locked");
        }
    }

    #[test]
    fn every_route_backed_feature_is_actually_reachable() {
        // A feature nobody gates is a switch that does nothing. These are enforced elsewhere:
        // background loops, outbound channels, behaviour decided inside a handler.
        let declared = route_features().declared_features();
        let enforced_elsewhere = [
            Feature::CatalogueSearch,
            // Not a route: it narrows what several routes *return*, and switching it off must
            // leave every one of them answering. See `crate::content_gate`.
            Feature::CatalogueAdultContent,
            Feature::NotificationsEmail,
            Feature::NotificationsWebhook,
            Feature::NotificationsDiscord,
            Feature::SyncAutoPush,
            Feature::SyncScheduledPull,
            Feature::ScanningScheduler,
            Feature::ScanningFull,
            // Not a route either, and deliberately not: it is a *requirement placed on the
            // caller*, checked in the `AuthUser` extractor for every authenticated route at
            // once. Gating a path would be the opposite of what it does: the enrolment
            // surface has to stay reachable precisely when the flag is on, or turning it on
            // confines every account to a page it cannot reach. See `crate::state`.
            Feature::AccountsMfaRequired,
            // The same shape, one layer out: a requirement on the caller, not a route,
            // enforced for every route at once by `crate::account_gate`. A rule here would have
            // to name every public path, and the one nobody named would be the hole.
            Feature::AccountsRequired,
        ];
        for feature in Feature::all() {
            assert!(
                declared.contains(feature) || enforced_elsewhere.contains(feature),
                "{feature} is switchable but nothing enforces it"
            );
        }
    }

    /// Every `/v1/admin` path is served from the admin pool and nothing else is.
    ///
    /// The pool decides a route's statement ceiling. An admin route registered in the reader
    /// table would cancel a console aggregate at the reader's five seconds; a reader route in the
    /// admin table would let a Home query hold a connection for fifteen.
    #[test]
    fn the_admin_pool_serves_exactly_the_admin_routes() {
        let admin = admin_routes().split_for_parts().1;
        let readers = reader_routes().split_for_parts().1;
        assert!(!admin.paths.paths.is_empty());
        for path in admin.paths.paths.keys() {
            assert!(
                path.starts_with("/v1/admin/"),
                "{path} is served by the admin pool"
            );
        }
        for path in readers.paths.paths.keys() {
            assert!(
                !path.starts_with("/v1/admin"),
                "{path} is served by the reader pool"
            );
        }
    }
}
