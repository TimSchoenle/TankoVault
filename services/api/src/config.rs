//! Owns what the `api` binary reads from its configuration.
//!
//! Public, and in the library instead of beside `main`, because it is the root
//! `config-contract` describes for this image: the contract has to be generated from the very
//! type the binary deserialises, or it is a claim about something else.

use secrecy::SecretString;
use terrace_config::schema::{Describe, Schema};
use terrace_legal::CatalogBuilder;

use crate::legal::{LEGAL_SECTION, legal_rules};

/// The schema this image publishes: what [`Config`]'s types state, tightened by the runtime
/// checks they cannot state, wherever a check can be stated exactly.
///
/// # Errors
/// Returns an error for a refinement terrace-config refuses: an unknown path, a key that is not a
/// map, or an entry name some layer cannot spell.
pub fn published_schema() -> Result<Schema, terrace_config::Error> {
    published_schema_with(&legal_rules())
}

/// Returns [`published_schema`] with the `[legal]` section refined by `legal` instead of the
/// shipped rules.
pub(crate) fn published_schema_with(
    legal: &CatalogBuilder,
) -> Result<Schema, terrace_config::Error> {
    tankovault_config::terrace()
        .schema::<Config>()
        .refine_with(LEGAL_SECTION, legal)
}

/// Top-level API config.
#[derive(Debug, serde::Deserialize, serde::Serialize, Describe)]
pub struct Config {
    /// Where the catalogue lives, and how many connections this service may hold open.
    #[config(nested)]
    pub database: tankovault_config::DatabaseConfig,
    /// How long one statement may run, per route class, and the admin routes' own pool.
    #[serde(default)]
    #[config(nested)]
    pub statement_timeouts: StatementTimeoutsConfig,
    /// Log filter, log format and Sentry reporting.
    #[config(nested)]
    pub telemetry: tankovault_config::TelemetryConfig,
    /// Token lifetimes, signing and hashing keys, and the passkey relying-party identity.
    #[serde(default)]
    #[config(nested)]
    pub auth: AuthConfig,
    /// The public listener. Everything a reader's browser and the native client reach is
    /// served from here, behind whatever terminates TLS.
    #[serde(default = "default_bind")]
    pub bind_addr: String,
    /// Where the admin console's scan triggers and flag writes are forwarded, no trailing
    /// slash. Every call to it carries the shared internal secret.
    #[serde(default = "default_control_plane")]
    pub control_plane_url: String,
    /// Where the `/v1/me/sync/*` proxies forward to, no trailing slash.
    #[serde(default = "default_sync")]
    pub sync_url: String,
    /// Where the admin console's provider dry-run is forwarded, no trailing slash.
    #[serde(default = "default_worker")]
    pub worker_url: String,
    /// NATS for the live SSE relay; absent or unreachable only degrades `/v1/me/stream`.
    #[serde(default)]
    #[config(nested)]
    pub nats: Option<tankovault_config::NatsConfig>,
    /// Redis for cross-replica rate-limit counters; falls back to per-replica in-memory without it.
    #[serde(default)]
    #[config(nested)]
    pub redis: Option<tankovault_config::RedisConfig>,
    /// Transactional email (registration, password reset); unconfigured falls back to a no-op
    /// mailer.
    #[serde(default)]
    #[config(nested)]
    pub email: tankovault_config::EmailConfig,
    /// Edge hardening: CORS allowlist, body cap, request timeout, security headers.
    #[serde(default)]
    #[config(nested)]
    pub security: tankovault_config::SecurityConfig,
    /// Inbound rate limiting. Togglable; see `tankovault_config::RateLimitConfig`.
    #[serde(default)]
    #[config(nested)]
    pub rate_limit: tankovault_config::RateLimitConfig,
    /// Prometheus metrics. Togglable; disabling installs no recorder at all.
    #[serde(default)]
    #[config(nested)]
    pub metrics: tankovault_config::MetricsConfig,
    /// Audit trail. Togglable; disabling installs a no-op sink.
    #[serde(default)]
    #[config(nested)]
    pub audit: tankovault_config::AuditConfig,
    /// Runtime feature flags; only refresh cadence lives here, since on/off is an operator
    /// decision made in the control plane at runtime.
    #[serde(default)]
    #[config(nested)]
    pub features: tankovault_config::FeaturesConfig,
    /// Shared secret presented to `sync`, `control-plane` and `challenge-solver`; must match
    /// across every service in the internal tier.
    #[serde(default)]
    #[config(nested)]
    pub internal: tankovault_config::InternalAuthConfig,
    /// Operator-published legal documents (Terms, Data Policy, Imprint, ...). An absent
    /// section publishes nothing, which is a valid deployment.
    #[serde(default)]
    #[config(nested)]
    pub legal: terrace_legal::LegalConfig,
    /// What this deployment calls itself: name, wordmark, copyright, links. Served to the
    /// client at `/v1/branding` and stamped into email and the authenticator prompts.
    #[serde(default)]
    #[config(nested)]
    pub branding: tankovault_config::BrandingConfig,
    /// Which repository the native client updates from, and the client versions this
    /// deployment supports. Served at `/v1/client`; an absent section publishes the upstream
    /// channel with this build's own version as the ceiling.
    #[serde(default)]
    #[config(nested)]
    pub client: tankovault_config::ClientConfig,
    /// Metadata intake rules, cut to what a reader consults: the adult classifier alone, shared
    /// with the worker so the genres the public tag facet withholds are exactly the ones that put
    /// a series behind the gate. The API writes no metadata, so `metadata.priority` stays out of
    /// its contract; see [`tankovault_config::MetadataReadConfig`].
    #[serde(default)]
    #[config(nested)]
    pub metadata: tankovault_config::MetadataReadConfig,
    /// The privacy engine's settings: this service creates export and erasure jobs and serves the
    /// downloads; the `privacy` service runs them.
    #[serde(default)]
    #[config(nested)]
    pub privacy: tankovault_config::PrivacyConfig,
}

/// Everything the API needs to issue a credential and to recognise one it issued.
#[derive(Debug, serde::Deserialize, serde::Serialize, Describe)]
pub struct AuthConfig {
    /// Server-side password pepper: mixed into every argon2id hash so a leak alone can't be
    /// brute-forced offline. Empty (default) is un-peppered and offers no such protection;
    /// once configured it must stay stable or passwords stop verifying.
    #[serde(default)]
    #[config(secret)]
    #[serde(skip_serializing)]
    pub password_pepper: SecretString,
    /// Token and session lifetimes, as durations such as `30m` or `30d`. `access_ttl` must be 5
    /// to 60 minutes: a revocation refuses a token on the next request anyway, so the lifetime
    /// bounds only how long a copied token stays usable. `idle` is how long an unused session can
    /// come back, `absolute` the longest any session lives. Setting any key here requires all.
    #[serde(default = "default_session")]
    #[config(nested)]
    pub session: tessera_core::Policy,
    /// The revocation change feed's intervals. `heartbeat` must be at most half of
    /// `session.revocation_lag`.
    #[serde(default)]
    #[config(nested)]
    pub feed: tessera_feed::FeedConfig,
    /// Public origin of the web app, for passkeys, such as `https://tanko.example.com`.
    ///
    /// Cannot be inferred from a request: `Host` is attacker-controlled, and trusting it
    /// would let anyone mint credentials under a domain of their choosing. Unset falls back
    /// to [`tankovault_config::EmailConfig::base_url`] and disables only passkeys.
    #[serde(default)]
    pub webauthn_origin: Option<String>,
    /// Relying-party id: the registrable domain credentials are bound to. Defaults to
    /// [`Self::webauthn_origin`]'s host. Set to a parent domain only if the app moves between
    /// subdomains and keys must survive the move.
    #[serde(default)]
    pub webauthn_rp_id: Option<String>,
    /// The name the authenticator shows in its prompt ("Save a passkey for …"); purely cosmetic.
    #[serde(default)]
    pub webauthn_rp_name: Option<String>,
    /// Base64 (standard alphabet) 32-byte key that seals TOTP secrets at rest.
    ///
    /// Deliberately *not* derived from [`Self::token_signing_key`]: rotating the signing key is a
    /// routine operation, and deriving from it would silently invalidate every enrolled
    /// authenticator app, the same class of failure as rotating `password_pepper` and
    /// stranding the seeded admin. Unset disables TOTP enrolment only; security keys and
    /// recovery codes are unaffected, since neither stores a symmetric secret.
    #[serde(default)]
    #[config(secret)]
    #[serde(skip_serializing)]
    pub mfa_encryption_key: Option<SecretString>,
    /// The issuer name an authenticator app files the entry under. Defaults to
    /// [`Self::webauthn_rp_name`], then to the product name: one label for both prompts.
    #[serde(default)]
    pub totp_issuer: Option<String>,
    /// How long a step-up elevation survives **unused** before a sensitive action prompts again.
    /// Every elevated request slides it forward.
    #[serde(default = "default_step_up_minutes")]
    pub step_up_ttl_minutes: i64,
    /// The ceiling on that sliding: the longest an elevation is honoured after it was earned,
    /// however continuously it is used.
    #[serde(default = "default_step_up_max_minutes")]
    pub step_up_max_ttl_minutes: i64,
    /// How long a half-finished sign-in (password accepted, second factor still owed) may
    /// sit before the user has to start again.
    #[serde(default = "default_mfa_challenge_minutes")]
    pub mfa_challenge_ttl_minutes: i64,
    /// The Ed25519 key that signs access tokens: PKCS#8 DER in base64 (standard alphabet), as
    /// `cargo run -p xtask -- keygen` prints it. Required in production; elsewhere an unset key
    /// is generated at start, and every restart signs everyone out.
    #[serde(default)]
    #[config(secret)]
    #[serde(skip_serializing)]
    pub token_signing_key: Option<SecretString>,
    /// A file holding the Ed25519 key that signs access tokens, PKCS#8 as PEM (what cert-manager
    /// writes to `tls.key`) or DER, instead of [`Self::token_signing_key`]. The file is reread
    /// every few seconds: a renewed key verifies as soon as it is read and signs
    /// [`Self::signing_key_stage_secs`] later, so a key rotates with no deploy at all.
    #[serde(default)]
    pub signing_key_path: Option<String>,
    /// Seconds a renewed key from [`Self::signing_key_path`] only verifies before it signs: longer
    /// than the slowest replica takes to see the renewed file (for a Kubernetes Secret, the
    /// kubelet's sync period, about a minute).
    #[serde(default = "default_signing_key_stage_secs")]
    pub signing_key_stage_secs: i64,
    /// During a key rotation's last phase: the public JWK of the key the current one replaced,
    /// which still verifies the tokens it signed until they expire.
    #[serde(default)]
    pub token_previous_public_key: Option<String>,
    /// During a key rotation's first phase: the public JWK of the key that will replace the
    /// current one, so every instance accepts its tokens before any instance signs with it.
    #[serde(default)]
    pub token_next_public_key: Option<String>,
    /// The `iss` every access token carries and must carry: this deployment's public origin.
    /// Defaults to [`Self::webauthn_origin`], then to `email.base_url`.
    #[serde(default)]
    pub token_issuer: Option<String>,
    /// The `aud` every access token carries and must carry: the service tokens are for.
    #[serde(default = "default_token_audience")]
    pub token_audience: String,
    /// `DPoP` proof verification: the public `origin` proofs name, such as
    /// `https://tanko.example.com` with any path prefix a proxy strips, the `iat_window` a proof's
    /// issue time may be off by, and the `nonce_bucket` (a nonce is accepted for two). Unset, the
    /// origin is [`Self::webauthn_origin`], then `email.base_url`, with tessera's default windows;
    /// set, `origin` is required. Never read from the request's `Host`, which the client controls.
    #[serde(default)]
    #[config(nested)]
    pub dpop: Option<tessera_core::dpop::DpopSettings>,
    /// The key `DPoP` nonces are derived with, at least 32 bytes and the same on every replica,
    /// so a nonce one issues every other accepts. Required in production; elsewhere an unset key
    /// is generated per process.
    #[serde(default)]
    #[config(secret)]
    #[serde(skip_serializing)]
    pub dpop_nonce_key: Option<SecretString>,
    /// During a rotation of [`Self::dpop_nonce_key`]: the key it replaced, whose nonces are still
    /// accepted until two nonce buckets have passed.
    #[serde(default)]
    #[config(secret)]
    #[serde(skip_serializing)]
    pub dpop_nonce_previous_key: Option<SecretString>,
    /// Key refresh tokens are stored under, as HMAC-SHA-256 digests instead of plain SHA-256, at
    /// least 32 bytes. Unset keeps plain SHA-256. Once set, tokens stored under SHA-256 are still
    /// found, so no session ends; keep it stable, or every session signs out.
    #[serde(default)]
    #[config(secret)]
    #[serde(skip_serializing)]
    pub refresh_token_key: Option<SecretString>,
    /// During a rotation of [`Self::refresh_token_key`]: the key it replaced, whose tokens are
    /// still found. Set, it replaces the SHA-256 lookup, so set it only once `session.absolute`
    /// has passed since the first key was configured.
    #[serde(default)]
    #[config(secret)]
    #[serde(skip_serializing)]
    pub refresh_token_previous_key: Option<SecretString>,
}

impl Default for AuthConfig {
    /// Every key's own default: the block may be left out entirely.
    fn default() -> Self {
        Self {
            password_pepper: SecretString::default(),
            session: default_session(),
            feed: tessera_feed::FeedConfig::default(),
            webauthn_origin: None,
            webauthn_rp_id: None,
            webauthn_rp_name: None,
            mfa_encryption_key: None,
            totp_issuer: None,
            step_up_ttl_minutes: default_step_up_minutes(),
            step_up_max_ttl_minutes: default_step_up_max_minutes(),
            mfa_challenge_ttl_minutes: default_mfa_challenge_minutes(),
            token_signing_key: None,
            token_previous_public_key: None,
            token_next_public_key: None,
            token_issuer: None,
            token_audience: default_token_audience(),
            signing_key_path: None,
            signing_key_stage_secs: default_signing_key_stage_secs(),
            dpop: None,
            dpop_nonce_key: None,
            dpop_nonce_previous_key: None,
            refresh_token_key: None,
            refresh_token_previous_key: None,
        }
    }
}

/// Server-side statement ceilings for the two route classes.
///
/// A statement past its request's own deadline (`security.request_timeout_secs`) is work nobody
/// will read, and without a ceiling it keeps its pooled connection busy after the request has
/// already answered `408`. Each ceiling is fixed per connection, which is why admin routes draw
/// from a separate pool.
#[derive(Debug, Clone, Copy, serde::Deserialize, serde::Serialize, Describe)]
pub struct StatementTimeoutsConfig {
    /// Seconds one statement may run on every non-admin route: `/v1/me`, the public catalogue and
    /// sign-in. `0` removes the ceiling.
    #[serde(default = "default_interactive_statement_secs")]
    pub interactive_secs: u64,
    /// Seconds one statement may run on a `/v1/admin` route or in the API's background sweeps.
    /// `0` removes the ceiling.
    #[serde(default = "default_admin_statement_secs")]
    pub admin_secs: u64,
    /// Connections the admin pool may hold, on top of `database.max_connections`.
    #[serde(default = "default_admin_max_connections")]
    pub admin_max_connections: u32,
}

impl Default for StatementTimeoutsConfig {
    fn default() -> Self {
        Self {
            interactive_secs: default_interactive_statement_secs(),
            admin_secs: default_admin_statement_secs(),
            admin_max_connections: default_admin_max_connections(),
        }
    }
}

fn default_interactive_statement_secs() -> u64 {
    5
}

fn default_admin_statement_secs() -> u64 {
    15
}

fn default_admin_max_connections() -> u32 {
    4
}

fn default_bind() -> String {
    "0.0.0.0:8080".to_owned()
}

fn default_control_plane() -> String {
    "http://control-plane:8081".to_owned()
}

fn default_sync() -> String {
    "http://sync:8083".to_owned()
}

/// The worker's ops listener, which also serves the internally-authenticated dry-run.
///
/// Port 8085 is the worker's own default; either compose replica may answer since a dry
/// run is stateless.
fn default_worker() -> String {
    "http://worker:8085".to_owned()
}

/// Thirty-minute access tokens, sessions that end after 30 idle days.
fn default_session() -> tessera_core::Policy {
    crate::session_host::policy(time::Duration::minutes(30), time::Duration::days(30))
}

/// Two minutes: past the kubelet's default Secret sync, so every replica holds a renewed key
/// before any signs with it.
fn default_signing_key_stage_secs() -> i64 {
    120
}

fn default_token_audience() -> String {
    "tankovault-api".to_owned()
}

/// Thirty minutes of *inactivity*. The window slides on every elevated request, so this is how
/// long an operator may leave a console panel alone before it asks again. A window measured from
/// the confirmation would re-prompt in the middle of the very task it was earned for.
fn default_step_up_minutes() -> i64 {
    30
}

/// Four hours, and nothing extends it: this is the bound a shift at the console cannot slide
/// past, so a walked-away-from machine stops being elevated even if something on the page keeps
/// touching a guarded route.
fn default_step_up_max_minutes() -> i64 {
    240
}

/// Five minutes, matching the `WebAuthn` ceremony timeout: a sign-in that offers a security
/// key must not expire its own challenge before the authenticator prompt does.
fn default_mfa_challenge_minutes() -> i64 {
    5
}
