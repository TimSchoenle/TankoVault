//! Owns the `api` service's entrypoint: loads config, wires up infra, and calls into
//! `tankovault_api` for the route table and app state.

use secrecy::{ExposeSecret as _, SecretSlice, SecretString};
use std::sync::Arc;
use std::time::Duration;
use tankovault_api::AppState;
use tankovault_api::config::{AuthConfig, Config};
use tankovault_service::{
    CancellationToken, Health, MetricsRegistry, PostgresAuditSink, health::PostgresCheck,
};
use tracing::Instrument as _;

/// Rows deleted per audit-retention sweep.
///
/// Bounded so a first sweep over a long-neglected table cannot hold locks long enough to
/// stall the writers appending to it; the sweep simply catches up over successive runs.
const AUDIT_PRUNE_BATCH: i64 = 10_000;

/// Minimum accepted length of `jwt_secret` in a production profile.
///
/// HS256 signs access tokens with this secret as the HMAC key; anything materially shorter than
/// the 256-bit output is a weak key an attacker can attempt to brute-force offline, and an empty
/// one forges tokens outright. 32 bytes is the floor a real deployment must clear.
const MIN_JWT_SECRET_LEN: usize = 32;

/// Placeholder secrets that ship in this repository, and are therefore public.
///
/// Kept as data, not a `matches!` inside one caller, since the seed step consults
/// the same list.
const KNOWN_PLACEHOLDERS: [(&str, &str); 4] = [
    ("dev-jwt-secret-change-me", "development JWT secret"),
    (
        "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=",
        "all-zero token encryption key",
    ),
    ("changeme12345", "default seed administrator password"),
    ("change-me", "default email password"),
];

/// The session lifetimes `auth` configures.
///
/// # Errors
/// When the access lifetime is outside 5 to 60 minutes or the refresh lifetime is not positive.
fn session_policy(auth: &AuthConfig) -> anyhow::Result<tessera_core::Policy> {
    if !(5..=60).contains(&auth.access_ttl_minutes) {
        anyhow::bail!(
            "auth.access_ttl_minutes must be between 5 and 60, not {}",
            auth.access_ttl_minutes
        );
    }
    if auth.refresh_ttl_days < 1 {
        anyhow::bail!("auth.refresh_ttl_days must be at least 1");
    }
    Ok(tankovault_api::session_host::policy(
        time::Duration::minutes(auth.access_ttl_minutes),
        time::Duration::days(auth.refresh_ttl_days),
    ))
}

/// The session system for this deployment, signing with `auth.jwt_secret`.
fn build_sessions(
    pool: &tankovault_db::PgPool,
    audit: &Arc<dyn tankovault_service::AuditSink>,
    export_jobs: &tankovault_api::ExportJobs,
    auth: &AuthConfig,
    email_base_url: &str,
    policy: tessera_core::Policy,
    shutdown: &CancellationToken,
) -> anyhow::Result<Arc<tankovault_api::session_host::TankoSessions>> {
    let profile = token_profile(auth, email_base_url);
    let access_ttl = policy.access_ttl;
    let (keys, key_file) = match &auth.signing_key_path {
        Some(path) => {
            if auth.token_signing_key.is_some()
                || auth.token_previous_public_key.is_some()
                || auth.token_next_public_key.is_some()
            {
                anyhow::bail!(
                    "auth.signing_key_path rotates its own keys; unset auth.token_signing_key, \
                     token_previous_public_key and token_next_public_key"
                );
            }
            if auth.signing_key_stage_secs < 1 {
                anyhow::bail!("auth.signing_key_stage_secs must be at least 1");
            }
            let (key_file, keys) = tankovault_api::session_host::KeyFile::open(
                std::path::Path::new(path),
                profile,
                time::Duration::seconds(auth.signing_key_stage_secs),
                access_ttl,
            )?;
            (keys, Some(key_file))
        }
        None => (
            build_token_keys(auth, profile, tankovault_config::is_production())?,
            None,
        ),
    };
    let sessions = Arc::new(tankovault_api::session_host::sessions(
        pool.clone(),
        audit.clone(),
        export_jobs.clone(),
        keys,
        policy,
    ));
    if let Some(key_file) = key_file {
        tankovault_api::session_host::spawn_key_file_watch(
            Arc::clone(&sessions),
            key_file,
            KEY_FILE_POLL,
            shutdown.clone(),
        );
    }
    Ok(sessions)
}

/// How often `auth.signing_key_path` is reread: well inside its stage delay.
const KEY_FILE_POLL: Duration = Duration::from_secs(10);

/// The issuer and audience access tokens carry. The issuer defaults to the public origin.
fn token_profile(auth: &AuthConfig, email_base_url: &str) -> tessera_core::TokenProfile {
    let issuer = [
        auth.token_issuer.as_deref(),
        auth.webauthn_origin.as_deref(),
    ]
    .into_iter()
    .flatten()
    .map(str::trim)
    .find(|issuer| !issuer.is_empty())
    .unwrap_or(email_base_url)
    .to_owned();
    tessera_core::TokenProfile {
        issuer,
        audience: auth.token_audience.clone(),
    }
}

/// The access-token keys `auth` configures inline, for `profile`.
///
/// # Errors
/// When no signing key is configured in production, the key does not parse, a rotation key is
/// not a public Ed25519 JWK, or the issuer is blank.
fn build_token_keys(
    auth: &AuthConfig,
    profile: tessera_core::TokenProfile,
    production: bool,
) -> anyhow::Result<tessera_core::TokenKeys> {
    let signing = match &auth.token_signing_key {
        Some(key) => decode_signing_key(key)?,
        None if production => anyhow::bail!(
            "refusing to start: no access-token signing key. Generate one with \
             `cargo run -p xtask -- keygen` and set TANKOVAULT_AUTH__TOKEN_SIGNING_KEY, or point \
             TANKOVAULT_AUTH__SIGNING_KEY_PATH at a key file."
        ),
        None => {
            tracing::warn!(
                "no access-token signing key configured; using one generated for this process, \
                 so a restart signs everyone out and replicas reject each other's tokens"
            );
            tessera_core::generate_signing_key()
        }
    };
    tankovault_api::session_host::token_keys(
        &signing,
        auth.token_previous_public_key.as_deref(),
        auth.token_next_public_key.as_deref(),
        profile,
    )
    .map_err(|error| anyhow::anyhow!("the access-token keys are unusable: {error}"))
}

/// The configured signing key's PKCS#8 DER, from its base64 (standard alphabet).
fn decode_signing_key(key: &SecretString) -> anyhow::Result<SecretSlice<u8>> {
    use base64::Engine as _;
    base64::engine::general_purpose::STANDARD
        .decode(key.expose_secret().trim())
        .map(SecretSlice::from)
        .map_err(|_| anyhow::anyhow!("auth.token_signing_key is not valid base64"))
}

/// The session system and this instance's access gate, with the change feed started.
fn start_sessions(
    cfg: &Config,
    pool: &tankovault_db::PgPool,
    audit: &Arc<dyn tankovault_service::AuditSink>,
    export_jobs: &tankovault_api::ExportJobs,
    shutdown: &CancellationToken,
) -> anyhow::Result<(
    Arc<tankovault_api::session_host::TankoSessions>,
    Arc<tankovault_api::session_host::AccessGate>,
)> {
    let policy = session_policy(&cfg.auth)?;
    let sessions = build_sessions(
        pool,
        audit,
        export_jobs,
        &cfg.auth,
        &cfg.email.base_url,
        policy,
        shutdown,
    )?;
    let access_gate = start_access_gate(cfg, pool, policy, shutdown)?;
    Ok((sessions, access_gate))
}

/// Builds this instance's access gate and starts the change feed that keeps its cache.
///
/// Until the feed has loaded, the cache defers every request to the database, so nothing waits
/// for it. The feed needs `LISTEN`, which a transaction-pooling proxy does not pass.
fn start_access_gate(
    cfg: &Config,
    pool: &tankovault_db::PgPool,
    policy: tessera_core::Policy,
    shutdown: &CancellationToken,
) -> anyhow::Result<Arc<tankovault_api::session_host::AccessGate>> {
    let gate = Arc::new(build_access_gate(
        pool,
        &cfg.auth,
        &cfg.email.base_url,
        policy,
        tankovault_config::is_production(),
    )?);
    tankovault_api::session_host::spawn_feed(pool.clone(), gate.cache(), policy, shutdown.clone());
    spawn_replay_sweep(Arc::clone(&gate), shutdown.clone());
    Ok(gate)
}

/// Prunes spent `DPoP` proofs from the shared replay store every five minutes.
fn spawn_replay_sweep(
    gate: Arc<tankovault_api::session_host::AccessGate>,
    shutdown: CancellationToken,
) {
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(Duration::from_secs(300));
        loop {
            tokio::select! {
                () = shutdown.cancelled() => return,
                _ = tick.tick() => {}
            }
            if let Err(error) = gate
                .replay_guard()
                .prune(time::OffsetDateTime::now_utc())
                .await
            {
                tracing::warn!(%error, "pruning spent DPoP proofs failed");
            }
        }
    });
}

/// The access gate for this instance: `DPoP` proofs name `auth.dpop_origin`, falling back to the
/// passkey origin, then to `email.base_url`.
///
/// # Errors
/// When the origin is not an absolute URL without a query, is not `https` in production, or the
/// nonce bucket is not positive.
fn build_access_gate(
    pool: &tankovault_db::PgPool,
    auth: &AuthConfig,
    email_base_url: &str,
    policy: tessera_core::Policy,
    production: bool,
) -> anyhow::Result<tankovault_api::session_host::AccessGate> {
    let origin = [auth.dpop_origin.as_deref(), auth.webauthn_origin.as_deref()]
        .into_iter()
        .flatten()
        .map(str::trim)
        .find(|origin| !origin.is_empty())
        .unwrap_or(email_base_url);
    let origin = url::Url::parse(origin)
        .map_err(|error| anyhow::anyhow!("auth.dpop_origin {origin:?} is not a URL: {error}"))?;
    if origin.host().is_none() || origin.query().is_some() || origin.fragment().is_some() {
        anyhow::bail!("auth.dpop_origin must be an origin with an optional path, not {origin}");
    }
    if production && origin.scheme() != "https" {
        anyhow::bail!("auth.dpop_origin must be https in production, not {origin}");
    }
    if auth.dpop_nonce_secs < 1 {
        anyhow::bail!("auth.dpop_nonce_secs must be at least 1");
    }
    Ok(tankovault_api::session_host::AccessGate::new(
        policy,
        origin,
        time::Duration::seconds(auth.dpop_nonce_secs),
        build_nonce_keys(auth, production)?,
        auth.dpop == tankovault_api::config::DpopMode::Required,
        pool.clone(),
    ))
}

/// The `DPoP` nonce keys `auth` configures.
///
/// # Errors
/// When no key is configured in production, or a key is shorter than 32 bytes or repeated.
fn build_nonce_keys(
    auth: &AuthConfig,
    production: bool,
) -> anyhow::Result<tessera_core::NonceKeys> {
    let current = match &auth.dpop_nonce_key {
        Some(key) => secret_bytes(key),
        None if production => anyhow::bail!(
            "refusing to start: no DPoP nonce key. Set TANKOVAULT_AUTH__DPOP_NONCE_KEY to at \
             least 32 random bytes, the same on every replica (`openssl rand -hex 32`)."
        ),
        None => {
            tracing::warn!(
                "no DPoP nonce key configured; using one generated for this process, so \
                 replicas refuse each other's nonces"
            );
            // 32 random bytes, base64: a key's length is all `NonceKeys` asks of it.
            secret_bytes(&tessera_core::opaque::generate_handle())
        }
    };
    let previous = auth.dpop_nonce_previous_key.as_ref().map(secret_bytes);
    tessera_core::NonceKeys::new(current, previous)
        .map_err(|error| anyhow::anyhow!("the DPoP nonce keys are unusable: {error}"))
}

/// Re-wraps a configured secret as the key material `tankovault_auth` takes.
///
/// Doing this crossing here, once, for both secrets means neither the JWT key nor the
/// pepper ever exists as a bare `String` or `Vec<u8>` in this process.
fn secret_bytes(value: &SecretString) -> SecretSlice<u8> {
    SecretSlice::from(value.expose_secret().as_bytes().to_vec())
}

/// Returns the name of the placeholder `value` matches, if any.
fn known_placeholder(value: &str) -> Option<&'static str> {
    let trimmed = value.trim();
    KNOWN_PLACEHOLDERS
        .iter()
        .find(|(placeholder, _)| *placeholder == trimmed)
        .map(|(_, name)| *name)
}

/// Fails fast on a misconfigured secret **before** the edge accepts a single request.
///
/// A weak or missing `jwt_secret` in production can have every session forged, so refusing to
/// start is safer than serving with a broken trust root. An empty `password_pepper` is only
/// weakened, not broken, so it warns instead of blocking boot.
///
/// # Errors
/// Returns an error in every profile when `jwt_secret` is a known placeholder, empty, or shorter
/// than [`MIN_JWT_SECRET_LEN`]: the session system refuses to sign with such a key.
fn validate_auth_secrets(auth: &AuthConfig, production: bool) -> anyhow::Result<()> {
    // Checked in every profile: placeholder strings ship in the reference compose file.
    // Length is safe to log; the value never is (`expose_secret` only measures/compares).
    if let Some(name) = known_placeholder(auth.jwt_secret.expose_secret()) {
        anyhow::bail!(
            "refusing to start: jwt_secret is the well-known {name} placeholder, which is \
             published in this repository. Every session against it is forgeable by anyone \
             who has read deploy/docker-compose.yml. Set TANKOVAULT_AUTH__JWT_SECRET."
        );
    }

    // Every profile: the session system signs only with a key of at least this length, so a
    // shorter one would fail later with a less useful message.
    if auth.jwt_secret.expose_secret().trim().is_empty() {
        anyhow::bail!(
            "refusing to start: jwt_secret is empty; every session could be forged. Set a strong \
             random secret (at least {MIN_JWT_SECRET_LEN} bytes)."
        );
    }
    if auth.jwt_secret.expose_secret().len() < MIN_JWT_SECRET_LEN {
        anyhow::bail!(
            "refusing to start: jwt_secret is too short ({} < {MIN_JWT_SECRET_LEN}); it is \
             brute-forceable and the session system will not sign with it. Set a strong random \
             secret.",
            auth.jwt_secret.expose_secret().len()
        );
    }
    if !production {
        return Ok(());
    }
    if auth.password_pepper.expose_secret().is_empty() {
        tracing::warn!(
            "password_pepper is empty in a production profile; password hashes are un-peppered, so \
             a database leak alone can be brute-forced offline. Configure a stable pepper."
        );
    }
    Ok(())
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    // First, before anything can build a rustls configuration: rustls cannot choose a provider
    // for itself in this graph and panics instead of erroring. See `tankovault_service::crypto`.
    tankovault_service::install_crypto_provider();

    // Before anything else: this may be Docker's HEALTHCHECK invocation, not the service.
    // `scratch` images have no shell, so the binary probing itself is the only probe available.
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
    dsr_archive::metrics::describe();
    let shutdown = tankovault_service::install_shutdown();
    // Serve the metrics scrape on its own port when configured, keeping it off the
    // request-facing listener. Outside the reloadable runtime so a reload does not rebind it.
    tankovault_service::spawn_metrics_server(metrics.clone(), shutdown.clone());

    // Boxed because the future carries the config by value and is among the largest in the
    // workspace. Left on the stack it trips `clippy::large_futures`, a stack-overflow guard.
    Box::pin(tankovault_service::run_reloading(
        boot,
        &shutdown,
        |cfg, generation| serve_once(cfg, metrics.clone(), generation),
    ))
    .await
}

/// What this service needs to *call* the internal tier.
struct Internal {
    auth: tankovault_config::ResolvedInternalAuth,
    /// Presented under `identity = "token"`.
    token: Option<tankovault_service::InternalToken>,
    /// Presented under `identity = "mtls"`.
    tls: Option<tankovault_service::ClientMaterial>,
}

/// Resolves and cross-checks the internal-tier identity.
///
/// The API serves no internally-authenticated route of its own (it is a caller only), so what
/// it takes from the `internal` section is whichever outbound credential the mode uses: a token
/// its peers list under `api`, or a client certificate they match by SAN.
///
/// Called before anything connects. Every check here is pure configuration, and a deployment
/// that is going to be refused should be refused before it opens a socket.
fn resolve_internal(cfg: &Config) -> anyhow::Result<Internal> {
    let auth = tankovault_service::internal_auth::resolve(&cfg.internal)?;

    // Checked here, where the URLs are, not inside the client: an `http://` upstream
    // under mtls is the one misconfiguration that produces no symptom at all.
    for (name, url) in [
        ("control-plane", &cfg.control_plane_url),
        ("sync", &cfg.sync_url),
        ("worker", &cfg.worker_url),
    ] {
        tankovault_service::internal_auth::check_upstream_scheme(auth.mode, name, url)?;
    }

    let token = auth
        .caller
        .as_ref()
        .and_then(|c| c.token.clone())
        .map(tankovault_service::InternalToken::new);
    let tls = auth
        .tls
        .as_ref()
        .map(tankovault_service::client_material)
        .transpose()?;

    Ok(Internal { auth, token, tls })
}

/// Builds and runs everything a configuration change rebuilds: the pool, the broker and Redis
/// connections, the mailer, the audit sink, the application state, the router and the listener.
///
/// Returns when `shutdown` is cancelled, by the OS signal or by the supervisor because the
/// configuration changed and this runtime is being replaced.
///
/// The secret validation runs here, not in `main`, deliberately: it has to hold for a *rotated*
/// secret too, and a rotation that fails it leaves the previous runtime serving instead of taking
/// the pod down. A successful `auth.jwt_secret` rotation stops every session signed with the old
/// key from verifying, so every user is signed out. That is correct for a compromised key and
/// surprising otherwise.
///
/// # Errors
/// Returns an error when configuration validation, a required connection, or the listener fails.
async fn serve_once(
    cfg: Arc<Config>,
    metrics: MetricsRegistry,
    shutdown: CancellationToken,
) -> anyhow::Result<()> {
    // Refuse to boot with a broken trust root: a production deployment must not serve a single
    // request against a missing or brute-forceable JWT secret.
    validate_auth_secrets(&cfg.auth, tankovault_config::is_production())?;
    // A legal document that cannot be served would 404 on a link the footer publishes from the
    // same config. Refusing here names every bad key, and on a reload keeps the previous runtime.
    let legal = tankovault_api::legal_documents(&cfg.legal)?;

    let (pool, admin_pool) = connect_pools(&cfg).await?;
    tankovault_service::metrics::spawn_pool_sampler(pool.clone(), shutdown.clone());

    // Awaited before anything serves: a deployment with no super user has no account that
    // outlives the next capability the codebase gains, and nothing in the API can mint the grant
    // afterwards.
    tankovault_api::ensure_deployment_owner(&pool).await;

    let Internal {
        auth: internal_auth,
        token: internal_token,
        tls: internal_tls,
    } = resolve_internal(&cfg)?;

    // Connect to NATS for the live SSE relay. A broker outage must not stop the public edge
    // from booting, so a failure here degrades the feature to `503` instead of aborting.
    let bus = tankovault_api::connect_bus(cfg.nats.as_ref(), internal_auth.tls.as_ref()).await;

    // Likewise Redis: it sharpens rate limiting across replicas and holds the SSE stream
    // tickets, so an outage downgrades both to per-process state instead of refusing to start.
    let redis = connect_redis(cfg.redis.as_ref()).await;
    let stream_tickets = stream_ticket_store(redis.as_ref());

    // Builds the transactional email back-end. A missing or invalid relay degrades to a no-op
    // mailer (logs and drops) so the edge still boots and login/registration keep working.
    let mailer = tankovault_email::build(&cfg.email);

    let audit = build_audit_sink(&pool, &cfg.audit);
    spawn_audit_retention(&admin_pool, &cfg.audit, shutdown.clone());

    // Awaited: the listener must not accept a request until the gate reflects the operator's
    // stored decisions, or a restart would briefly re-enable everything switched off.
    let features =
        tankovault_api::install_feature_gate(pool.clone(), &cfg.features, shutdown.clone()).await;
    // Same timer, and awaited for the same reason: a shelf built from compiled defaults while
    // the operator's tuning sits unread is a behaviour change nobody asked for.
    let tunables =
        tankovault_api::install_tunables(pool.clone(), &cfg.features, shutdown.clone()).await;

    // One client for every internal hop, with connect and request timeouts; without them, a
    // hung downstream leaks a task and a socket per request.
    let internal_http = tankovault_api::Upstream::client(internal_tls.as_ref())?;
    let internal_http_worker = internal_http.clone();

    // `None` origin is a valid "no passkeys" state; a *malformed* one is fatal, since it would
    // otherwise surface as browsers refusing every ceremony with an opaque `SecurityError`.
    let webauthn = build_relying_party(&cfg.auth, &cfg.email.base_url, &cfg.branding.name)?;
    let mfa_sealer = build_mfa_sealer(&cfg.auth)?;
    let export_jobs = tankovault_api::ExportJobs::new(pool.clone(), &cfg.privacy)?;

    // Fatal for the same reason the origin above is: a client that cannot read the ceiling
    // behaves as though there were none, so an unusable value would quietly undo the version
    // range instead of reporting it. The service's own version is the default ceiling: client and
    // server are cut from this repository at one version.
    let client_channel = tankovault_api::ClientChannel::new(&cfg.client, env!("CARGO_PKG_VERSION"))
        .map_err(|error| anyhow::anyhow!(error))?;

    // Abandoned ceremonies (a user who closed the tab at the authenticator prompt) are already
    // unusable, so this reclaims rows instead of enforcing anything. The same sweep
    // clears expired sign-in challenges and step-up grants, which have the same shape.
    spawn_credential_sweep(&admin_pool, shutdown.clone());

    let (sessions, access_gate) = start_sessions(&cfg, &pool, &audit, &export_jobs, &shutdown)?;
    let state = AppState {
        pool: pool.clone(),
        export_jobs,
        sessions,
        access_gate,
        // The only place these cross from text to key material; `Arc` because axum clones
        // state per request (see `AppState::jwt_secret`).
        jwt_secret: Arc::new(secret_bytes(&cfg.auth.jwt_secret)),
        password_pepper: Arc::new(secret_bytes(&cfg.auth.password_pepper)),
        access_ttl: time::Duration::minutes(cfg.auth.access_ttl_minutes),
        control_plane: tankovault_api::Upstream::new(
            internal_http.clone(),
            cfg.control_plane_url.clone(),
            internal_token.clone(),
            "control-plane",
        ),
        sync: tankovault_api::Upstream::new(
            internal_http.clone(),
            cfg.sync_url.clone(),
            internal_token.clone(),
            "sync",
        ),
        worker: tankovault_api::Upstream::new(
            internal_http_worker,
            cfg.worker_url.clone(),
            internal_token,
            "worker",
        ),
        bus,
        stream_tickets,
        audit,
        features,
        tunables,
        totp_issuer: cfg
            .auth
            .totp_issuer
            .clone()
            .or_else(|| cfg.auth.webauthn_rp_name.clone())
            .unwrap_or_else(|| cfg.branding.name.clone()),
        step_up_ttl: time::Duration::minutes(cfg.auth.step_up_ttl_minutes),
        step_up_max_ttl: time::Duration::minutes(cfg.auth.step_up_max_ttl_minutes),
        mfa_challenge_ttl: time::Duration::minutes(cfg.auth.mfa_challenge_ttl_minutes),
        webauthn,
        mfa_sealer,
        mailer,
        email_base_url: cfg.email.base_url.clone(),
        legal,
        branding: tankovault_api::Branding::new(cfg.branding.clone()),
        client_channel,
        system_stats: tankovault_api::Cached::new(tankovault_api::ADMIN_STATS_TTL),
        provider_stats: tankovault_api::Cached::new(tankovault_api::ADMIN_STATS_TTL),
        adult_tags: Arc::new(cfg.metadata.tags.adult_tags()),
    };

    // Readiness reflects what the edge actually needs to serve: Postgres is required, and
    // NATS is not (its absence only disables the live stream, which already degrades).
    let health = Health::builder().check(PostgresCheck::new(pool)).build();

    let app = tankovault_api::build_router(
        state,
        admin_pool,
        &cfg.security,
        &cfg.rate_limit,
        metrics,
        health,
        redis.map(tankovault_service::ratelimit::RedisStoreHandle::new),
    );

    tankovault_service::serve(&cfg.bind_addr, app, shutdown).await?;
    Ok(())
}

/// The interactive pool and the admin pool; see `tankovault_api::build_router` for the split.
async fn connect_pools(
    cfg: &Config,
) -> anyhow::Result<(tankovault_db::PgPool, tankovault_db::PgPool)> {
    let interactive = tankovault_db::connect(
        &cfg.database.url,
        tankovault_db::PoolSettings::new(
            cfg.database.max_connections,
            cfg.database.acquire_timeout_secs,
        )
        .with_statement_timeout_secs(cfg.statement_timeouts.interactive_secs),
    )
    .await?;
    let admin = tankovault_db::connect(
        &cfg.database.url,
        tankovault_db::PoolSettings::new(
            cfg.statement_timeouts.admin_max_connections.max(1),
            cfg.database.acquire_timeout_secs,
        )
        .with_statement_timeout_secs(cfg.statement_timeouts.admin_secs)
        // Console statements filter on optional parameters; see `PoolSettings::with_custom_plans`.
        .with_custom_plans(),
    )
    .await?;
    Ok((interactive, admin))
}

/// The audit sink named by configuration; returned as a trait object so the toggle is
/// resolved once, here.
fn build_audit_sink(
    pool: &tankovault_db::PgPool,
    cfg: &tankovault_config::AuditConfig,
) -> Arc<dyn tankovault_service::AuditSink> {
    if cfg.enabled {
        tracing::info!(
            record_ip = cfg.record_ip,
            record_user_agent = cfg.record_user_agent,
            retention_days = cfg.retention_days,
            "audit trail enabled"
        );
        Arc::new(PostgresAuditSink::new(pool.clone(), cfg))
    } else {
        tracing::warn!(
            "audit trail disabled by configuration; privileged actions are not recorded"
        );
        Arc::new(tankovault_service::NoopAuditSink)
    }
}

/// Starts the audit-retention sweep, unless retention is switched off.
///
/// Idempotent (a bounded `DELETE` by age), so replicas racing on it just share the work, and no
/// leader election is needed.
fn spawn_audit_retention(
    pool: &tankovault_db::PgPool,
    cfg: &tankovault_config::AuditConfig,
    shutdown: tokio_util::sync::CancellationToken,
) {
    if !cfg.retention_enabled() {
        return;
    }
    let pool = pool.clone();
    let retention_days = cfg.retention_days;
    let interval = Duration::from_secs(cfg.sweep_interval_hours.max(1) * 3600);

    tracing::info!(
        retention_days,
        sweep_interval_hours = cfg.sweep_interval_hours,
        "audit retention sweep scheduled"
    );

    tokio::spawn(async move {
        tankovault_service::shutdown::every(interval, shutdown, "audit-retention", move || {
            let pool = pool.clone();
            async move {
                // A trace root: a timer tick has no request above it, and `sentry-tracing`
                // turns a root span into one transaction.
                match tankovault_db::repo::audit::prune_older_than(
                    &pool,
                    retention_days,
                    AUDIT_PRUNE_BATCH,
                )
                .instrument(tracing::info_span!("audit_retention", "sentry.op" = "cron"))
                .await
                {
                    Ok(0) => {}
                    Ok(deleted) => tracing::info!(deleted, retention_days, "pruned audit records"),
                    Err(e) => tracing::warn!(error = %e, "audit retention sweep failed"),
                }
            }
        })
        .await;
    });
}

/// The `WebAuthn` relying party this deployment offers, if any.
///
/// Falls back to `email.base_url`: the password-reset link resolves to the same origin a
/// passkey must be bound to, so duplicating the string risks silent disagreement.
///
/// # Errors
/// Returns an error when the origin is not a URL, has no host, or isn't covered by the
/// relying-party id.
fn build_relying_party(
    auth: &AuthConfig,
    email_base_url: &str,
    brand: &str,
) -> anyhow::Result<Option<tankovault_api::SharedRelyingParty>> {
    let origin = auth
        .webauthn_origin
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(email_base_url);

    let rp = tankovault_api::RelyingParty::from_config(
        Some(origin),
        auth.webauthn_rp_id.as_deref(),
        auth.webauthn_rp_name
            .as_deref()
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .unwrap_or(brand),
    )?;

    let Some(rp) = rp else {
        tracing::warn!(
            "no webauthn origin resolved; passkeys are unavailable. Set \
             TANKOVAULT_AUTH__WEBAUTHN_ORIGIN (or TANKOVAULT_EMAIL__BASE_URL) to the \
             public origin of the web app."
        );
        return Ok(None);
    };

    tracing::info!(
        rp_id = rp.rp_id(),
        origin = rp.origin(),
        "passkeys enabled; credentials are bound to this origin"
    );
    Ok(Some(Arc::new(rp)))
}

/// Builds the sealer that protects TOTP secrets at rest, or `None` when unconfigured.
///
/// Logged loudly, not fatal, matching [`build_relying_party`]: TOTP is one factor of an
/// application that must still start without it, and security keys remain available. A bad key
/// *is* fatal, because it means the operator configured one and it will not work; silently
/// falling back to "TOTP disabled" would hide a typo behind a feature that quietly vanished.
///
/// # Errors
/// Returns an error when the value is not base64 or does not decode to exactly 32 bytes.
fn build_mfa_sealer(auth: &AuthConfig) -> anyhow::Result<Option<tankovault_auth::Sealer>> {
    let Some(key) = auth
        .mfa_encryption_key
        .as_ref()
        .filter(|k| !k.expose_secret().trim().is_empty())
    else {
        tracing::warn!(
            "no auth.mfa_encryption_key configured; authenticator-app (TOTP) enrolment is \
             unavailable. Set TANKOVAULT_AUTH__MFA_ENCRYPTION_KEY to a base64-encoded 32-byte \
             key. Security keys and recovery codes are unaffected."
        );
        return Ok(None);
    };

    let sealer = tankovault_auth::Sealer::from_base64_key(key).map_err(|e| {
        anyhow::anyhow!(
            "auth.mfa_encryption_key is not usable: {e}. Expected base64 (standard alphabet) \
             of exactly 32 bytes, e.g. `openssl rand -base64 32`"
        )
    })?;
    tracing::info!("authenticator-app (TOTP) enrolment enabled; secrets are sealed at rest");
    Ok(Some(sealer))
}

/// How often abandoned credential state is swept.
///
/// Generous: expiry is already enforced in every read (`take_ceremony`,
/// `charge_challenge_attempt` and `renew_step_up` all filter on `expires_at`), so an unswept row
/// is unusable, not dangerous; this only stops three tables growing without bound.
const CREDENTIAL_SWEEP_INTERVAL: Duration = Duration::from_mins(15);

/// Starts the sweep over abandoned `WebAuthn` ceremonies, half-finished sign-ins and expired
/// step-up grants.
///
/// Runs unconditionally: sign-in challenges and step-up grants are written whenever a second
/// factor is enrolled, which does not require a relying party (an account with TOTP alone
/// produces both). Idempotent like the audit sweep,
/// so racing replicas just share the work.
fn spawn_credential_sweep(
    pool: &tankovault_db::PgPool,
    shutdown: tokio_util::sync::CancellationToken,
) {
    let pool = pool.clone();
    tokio::spawn(async move {
        tankovault_service::shutdown::every(
            CREDENTIAL_SWEEP_INTERVAL,
            shutdown,
            "credential-state-sweep",
            move || {
                let pool = pool.clone();
                async move {
                    sweep_once(&pool)
                        .instrument(tracing::info_span!(
                            "credential_sweep",
                            "sentry.op" = "cron"
                        ))
                        .await;
                }
            },
        )
        .await;
    });
}

/// Runs one pass of the credential sweep. Each table is independent: a failure on one is logged and
/// the others still run, because a sweep that gives up on the first error leaves the *others*
/// growing for reasons nothing names.
async fn sweep_once(pool: &tankovault_db::PgPool) {
    use tankovault_db::repo::users::{mfa, webauthn};

    match webauthn::prune_expired_ceremonies(pool).await {
        Ok(0) => {}
        Ok(deleted) => tracing::debug!(deleted, "pruned abandoned webauthn ceremonies"),
        Err(e) => tracing::warn!(error = %e, "webauthn ceremony sweep failed"),
    }
    match mfa::prune_expired_challenges(pool).await {
        Ok(0) => {}
        Ok(deleted) => tracing::debug!(deleted, "pruned expired sign-in challenges"),
        Err(e) => tracing::warn!(error = %e, "sign-in challenge sweep failed"),
    }
    match mfa::prune_expired_step_ups(pool).await {
        Ok(0) => {}
        Ok(deleted) => tracing::debug!(deleted, "pruned expired step-up grants"),
        Err(e) => tracing::warn!(error = %e, "step-up grant sweep failed"),
    }
    match tankovault_db::repo::sync::prune_expired_link_states(pool).await {
        Ok(0) => {}
        Ok(deleted) => tracing::debug!(deleted, "pruned abandoned oauth link states"),
        Err(e) => tracing::warn!(error = %e, "oauth link state sweep failed"),
    }
}

/// Connects Redis, or returns `None` when unconfigured or unreachable.
///
/// One client shared by both Redis users (rate-limit counters, stream tickets). Neither is
/// worth refusing to boot over: both degrade to per-replica or per-process state with a warning.
async fn connect_redis(
    cfg: Option<&tankovault_config::RedisConfig>,
) -> Option<fred::clients::Client> {
    let cfg = cfg?;
    match tankovault_service::redis::client(
        fred::prelude::Config::from_url(cfg.url.expose_secret()).ok()?,
    ) {
        Ok(client) => match fred::prelude::ClientLike::init(&client).await {
            Ok(_) => {
                tracing::info!("connected to redis for rate-limit counters and stream tickets");
                Some(client)
            }
            Err(e) => {
                tracing::warn!(
                    error = %e,
                    "redis unreachable; rate limits stay per replica and stream tickets per process"
                );
                None
            }
        },
        Err(e) => {
            tracing::warn!(
                error = %e,
                "invalid redis configuration; rate limits stay per replica and stream tickets per process"
            );
            None
        }
    }
}

/// Returns the stream-ticket store this deployment gets: Redis where available, this process
/// otherwise.
///
/// The fallback is wrong across replicas (a ticket minted on one is unknown to others), so it
/// warns loudly instead of degrading silently.
fn stream_ticket_store(
    redis: Option<&fred::clients::Client>,
) -> std::sync::Arc<dyn tankovault_api::stream_tickets::StreamTicketStore> {
    if let Some(client) = redis {
        return std::sync::Arc::new(tankovault_api::stream_tickets::RedisStreamTickets::new(
            client.clone(),
        ));
    }
    tracing::warn!(
        "no redis: SSE stream tickets are per-process, so /v1/me/stream will fail to open \
         behind more than one api replica"
    );
    std::sync::Arc::new(tankovault_api::stream_tickets::MemoryStreamTickets::new())
}

#[cfg(test)]
mod tests {
    use super::{AuthConfig, MIN_JWT_SECRET_LEN, validate_auth_secrets};
    use secrecy::SecretString;

    fn auth(jwt_secret: &str, pepper: &str) -> AuthConfig {
        AuthConfig {
            jwt_secret: SecretString::from(jwt_secret),
            password_pepper: SecretString::from(pepper),
            access_ttl_minutes: 30,
            refresh_ttl_days: 30,
            webauthn_origin: None,
            webauthn_rp_id: None,
            webauthn_rp_name: None,
            mfa_encryption_key: None,
            totp_issuer: None,
            step_up_ttl_minutes: 5,
            step_up_max_ttl_minutes: 60,
            mfa_challenge_ttl_minutes: 5,
            dpop: tankovault_api::config::DpopMode::Optional,
            dpop_origin: None,
            dpop_nonce_secs: 120,
            dpop_nonce_key: None,
            dpop_nonce_previous_key: None,
            token_signing_key: None,
            token_previous_public_key: None,
            token_next_public_key: None,
            token_issuer: None,
            token_audience: "tankovault-api".to_owned(),
            signing_key_path: None,
            signing_key_stage_secs: 120,
        }
    }

    /// The published placeholder must be refused **outside** production too. A check an
    /// operator can skip by forgetting `TANKOVAULT_PROFILE` is not a check, and every string in
    /// [`KNOWN_PLACEHOLDERS`] is public in this repository.
    #[test]
    fn the_published_placeholder_secret_is_refused_in_every_profile() {
        for production in [true, false] {
            let err =
                validate_auth_secrets(&auth("dev-jwt-secret-change-me", "pepper"), production)
                    .unwrap_err();
            assert!(
                err.to_string().contains("placeholder"),
                "production={production}, got: {err}"
            );
        }
        // Surrounding whitespace must not smuggle it past the comparison.
        assert!(
            validate_auth_secrets(&auth("  dev-jwt-secret-change-me  ", "pepper"), false).is_err()
        );
    }

    #[test]
    fn known_placeholders_are_named_in_the_refusal() {
        assert_eq!(
            super::known_placeholder("changeme12345"),
            Some("default seed administrator password")
        );
        assert_eq!(
            super::known_placeholder("AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA="),
            Some("all-zero token encryption key")
        );
        assert_eq!(super::known_placeholder("a-real-looking-secret"), None);
    }

    #[test]
    fn production_rejects_an_empty_secret() {
        let err = validate_auth_secrets(&auth("", "pepper"), true).unwrap_err();
        assert!(err.to_string().contains("empty"), "got: {err}");
    }

    #[test]
    fn production_rejects_a_short_secret() {
        let short = "x".repeat(MIN_JWT_SECRET_LEN - 1);
        let err = validate_auth_secrets(&auth(&short, "pepper"), true).unwrap_err();
        assert!(err.to_string().contains("too short"), "got: {err}");
    }

    #[test]
    fn production_accepts_a_strong_secret() {
        let strong = "x".repeat(MIN_JWT_SECRET_LEN);
        assert!(validate_auth_secrets(&auth(&strong, "pepper"), true).is_ok());
    }

    #[test]
    fn production_tolerates_an_empty_pepper() {
        // An empty pepper is weaker, not broken: it must warn, never block a boot.
        let strong = "x".repeat(MIN_JWT_SECRET_LEN);
        assert!(validate_auth_secrets(&auth(&strong, ""), true).is_ok());
    }

    /// The bug this pins: development accepted a short secret with a warning, then the session
    /// system refused to sign with it and startup failed with "the session signing key is
    /// unusable", which names neither the setting nor the rule.
    #[test]
    fn a_secret_the_session_system_cannot_sign_with_is_refused_in_every_profile() {
        for production in [false, true] {
            let err = validate_auth_secrets(&auth("", ""), production).unwrap_err();
            assert!(err.to_string().contains("empty"), "got: {err}");
            let short = "x".repeat(MIN_JWT_SECRET_LEN - 1);
            let err = validate_auth_secrets(&auth(&short, ""), production).unwrap_err();
            assert!(err.to_string().contains("too short"), "got: {err}");
        }
        let strong = "x".repeat(MIN_JWT_SECRET_LEN);
        assert!(validate_auth_secrets(&auth(&strong, ""), false).is_ok());
    }

    /// A production deployment without a signing key refuses to start.
    ///
    /// The bug this pins: falling back to a per-process key there would sign every reader out at
    /// each restart and have replicas refuse each other's tokens, with only a warning to show.
    #[test]
    fn production_refuses_to_start_without_a_signing_key() {
        let config = auth(&"x".repeat(MIN_JWT_SECRET_LEN), "");
        let err = super::build_token_keys(
            &config,
            super::token_profile(&config, "https://tanko.example"),
            true,
        )
        .unwrap_err();
        assert!(err.to_string().contains("keygen"), "got: {err}");
        assert!(
            super::build_token_keys(
                &config,
                super::token_profile(&config, "https://tanko.example"),
                false
            )
            .is_ok()
        );
    }

    /// The issuer is the public origin unless set, and a configured key is the one that signs.
    #[test]
    fn a_configured_key_signs_for_the_public_origin() {
        use base64::Engine as _;
        use secrecy::ExposeSecret as _;
        let key = tessera_core::generate_signing_key();
        let mut config = auth(&"x".repeat(MIN_JWT_SECRET_LEN), "");
        config.token_signing_key = Some(SecretString::from(
            base64::engine::general_purpose::STANDARD.encode(key.expose_secret()),
        ));
        let keys = super::build_token_keys(
            &config,
            super::token_profile(&config, "https://tanko.example"),
            true,
        )
        .expect("keys");
        assert_eq!(keys.profile().issuer, "https://tanko.example");
        assert_eq!(keys.profile().audience, "tankovault-api");
        let signer = tessera_core::Ed25519Signer::from_pkcs8_der(&key).expect("signer");
        assert_eq!(
            keys.current().kid(),
            tessera_core::TokenSigner::public_key(&signer).kid()
        );

        config.token_signing_key = Some(SecretString::from("not base64!"));
        assert!(
            super::build_token_keys(
                &config,
                super::token_profile(&config, "https://tanko.example"),
                true
            )
            .is_err()
        );
    }

    /// A production deployment without a `DPoP` nonce key refuses to start.
    ///
    /// The bug this pins: a per-process key there makes every replica refuse every other's
    /// nonces, so a client behind a load balancer retries nonce after nonce.
    #[test]
    fn production_refuses_to_start_without_a_nonce_key() {
        let mut config = auth(&"x".repeat(MIN_JWT_SECRET_LEN), "");
        let err = super::build_nonce_keys(&config, true).unwrap_err();
        assert!(err.to_string().contains("DPOP_NONCE_KEY"), "got: {err}");
        assert!(super::build_nonce_keys(&config, false).is_ok());
        config.dpop_nonce_key = Some(SecretString::from("too short"));
        assert!(super::build_nonce_keys(&config, false).is_err());
        config.dpop_nonce_key = Some(SecretString::from("n".repeat(32)));
        assert!(super::build_nonce_keys(&config, true).is_ok());
    }
}
