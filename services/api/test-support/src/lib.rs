//! Owns the in-process HTTP harness for the API service: wires the real Axum router to an isolated,
//! migrated database and answers requests via `tower`'s `oneshot`, with no socket bound. Kept
//! separate from `crates/test-support` so repository-layer suites don't compile the full API
//! stack to run SQL tests.
//!
//! # On `# Panics`
//!
//! Exempt from `clippy::missing_panics_doc`: a harness helper panicking is its contract (a
//! failed test), so documenting each site would only restate that once per function.
#![expect(
    clippy::missing_panics_doc,
    reason = "a test-harness helper's failure mode is a panicking test, which is its contract"
)]

use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, Response, StatusCode};
use secrecy::ExposeSecret as _;
use tankovault_api::AppState;
use tankovault_api::stream_tickets::{MemoryStreamTickets, StreamTicketStore as _};
use tankovault_config::RateLimitConfig;
use tankovault_db::repo::users::mfa::StepUpMethod;
use tankovault_domain::{AccountStatus, Permission, UserId};
use tankovault_email::EmailService;
use tankovault_service::{FeatureGate, Health, MetricsRegistry};
use tankovault_test_support::{RecordingAuditSink, TestDb};
use tessera_core::dpop::ProofKey;
use time::Duration;
use tower::ServiceExt as _;

/// What a [`TestApp`] should be wired with, for the axes that change behaviour.
///
/// Defaults reproduce [`TestApp::spawn`] exactly, so a test names only the axis it cares
/// about.
pub struct TestConfig {
    mailer: Arc<dyn EmailService>,
    rate_limit: RateLimitConfig,
    features: FeatureGate,
    tunables: tankovault_service::TunableSet,
    webauthn: Option<tankovault_api::SharedRelyingParty>,
    legal: terrace_legal::LegalConfig,
    branding: tankovault_config::BrandingConfig,
    client: tankovault_config::ClientConfig,
    step_up_max_ttl: Duration,
    export_blob_root: String,
    revocation_feed: bool,
}

/// The origin `DPoP` proofs name in the harness.
pub const DPOP_ORIGIN: &str = "http://localhost";

/// Throwaway P-256 keys (PKCS#8 DER, base64) for signing proofs. They protect nothing.
const PROOF_KEYS: [&str; 3] = [
    "MIGHAgEAMBMGByqGSM49AgEGCCqGSM49AwEHBG0wawIBAQQgo/bg2K0F/NAbYH5esUsjRn9eEHtwj5bjmUCPKY1XtwihRANCAARA8CQxf9TtU0MNXuKmpFMbYa6CF7NBrYsx4GY0fmOCAGLhQWlIf4GUJlgD3NJe8q89wTLfFTptFp0rwLnCtDHF",
    "MIGHAgEAMBMGByqGSM49AgEGCCqGSM49AwEHBG0wawIBAQQgI+nMdASBt/qh+DPwkRD9S2zDJRMko5bD/BtRTYBj2M2hRANCAAT4JfO4CO+M8YYAYyGvSKEUFRcPu12k9231m8x8VwcNTiO6Yaaeuu8t3ZJbeTnQEk6Y+31P9l31V0XS12ekHU7J",
    "MIGHAgEAMBMGByqGSM49AgEGCCqGSM49AwEHBG0wawIBAQQgLxVUyEpztze5K2+zcnfr8hVFVopzA/RiH7qaXiX5a4OhRANCAARR8voWf/V3U6qE4YCPXTrkRA3s8VqwPjeOJg9Gs/eLw4zHfUeIMFN5dlRz4eTNSa5rchGCiOfX9RiPvuvtErO3",
];

/// The key the harness itself proves: tokens from [`TestApp::bearer`] and [`TestApp::sign_in`]
/// are bound to it and signed by [`TestApp::request`]. Never one a test names, so a test's own
/// keys stay its own.
const HARNESS_KEY: usize = 2;

/// What [`TestApp::bearer`] returns; [`TestApp::request`] replaces it with a bound token.
const ACCOUNT_MARKER: &str = "Bearer harness-account-";

/// The endpoints that start or renew a session, and so need a proof without an access token.
const SIGN_IN_PATHS: [&str; 5] = [
    "/v1/auth/login",
    "/v1/auth/register",
    "/v1/auth/mfa/verify",
    "/v1/auth/passkey/login/finish",
    "/v1/auth/refresh",
];

/// The `index`th throwaway proof key a test may use (0 or 1).
#[must_use]
pub fn proof_key(index: usize) -> ProofKey {
    use base64::Engine as _;
    let der = base64::engine::general_purpose::STANDARD
        .decode(PROOF_KEYS[index])
        .expect("the test key decodes");
    ProofKey::from_pkcs8_der(&der).expect("the test key loads")
}

impl Default for TestConfig {
    fn default() -> Self {
        Self {
            mailer: tankovault_email::build(&tankovault_config::EmailConfig::default()),
            rate_limit: RateLimitConfig::default(),
            features: FeatureGate::defaults(),
            tunables: tankovault_service::TunableSet::defaults(),
            webauthn: Some(Arc::new(
                tankovault_api::RelyingParty::from_config(
                    Some("http://localhost"),
                    None,
                    "TankoVault Test",
                )
                .expect("the harness origin builds a relying party")
                .expect("and is not empty"),
            )),
            // Empty by default, which is what most deployments run: `/v1/legal` answers with an
            // empty index instead of 404ing, and the footer publishes no Legal column.
            legal: terrace_legal::LegalConfig::default(),
            // The shipped identity, so `/v1/branding` assertions read as what a stock
            // deployment publishes.
            branding: tankovault_config::BrandingConfig::default(),
            // The upstream channel, so `/v1/client` assertions read as what a stock deployment
            // publishes.
            client: tankovault_config::ClientConfig::default(),
            step_up_max_ttl: Duration::hours(1),
            // Nowhere: only a suite that downloads an export names a directory.
            export_blob_root: "/nonexistent".to_owned(),
            revocation_feed: false,
        }
    }
}

impl TestConfig {
    /// Reads export volumes from `root`, where a privacy worker in the test writes them.
    #[must_use]
    pub fn with_export_blob_root(mut self, root: &std::path::Path) -> Self {
        self.export_blob_root = root.to_string_lossy().into_owned();
        self
    }

    /// Runs the revocation change feed, so tokens are admitted from the cache once it loads.
    #[must_use]
    pub fn with_revocation_feed(mut self) -> Self {
        self.revocation_feed = true;
        self
    }

    /// The default wiring: no mailer, production rate limits.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Wires a specific mailer; see [`tankovault_test_support::RecordingMailer`].
    #[must_use]
    pub fn with_mailer(mut self, mailer: Arc<dyn EmailService>) -> Self {
        self.mailer = mailer;
        self
    }

    /// Publishes a set of legal documents, as an operator's `[legal]` section would.
    #[must_use]
    pub fn with_legal(mut self, legal: terrace_legal::LegalConfig) -> Self {
        self.legal = legal;
        self
    }

    /// Rebrands the deployment, as an operator's `[branding]` section would.
    #[must_use]
    pub fn with_branding(mut self, branding: tankovault_config::BrandingConfig) -> Self {
        self.branding = branding;
        self
    }

    /// Names a different client channel, as an operator's `[client]` section would.
    #[must_use]
    pub fn with_client(mut self, client: tankovault_config::ClientConfig) -> Self {
        self.client = client;
        self
    }

    /// Caps how long an elevation may be honoured after it was earned, whatever it is used for.
    ///
    /// `Duration::ZERO` is the interesting setting and is not a deployment: it makes the ceiling
    /// bite the instant a grant exists, which is the only way to observe it without moving the
    /// clock; the sliding window otherwise keeps a used grant alive right up to it.
    #[must_use]
    pub fn with_step_up_lifetime(mut self, max: Duration) -> Self {
        self.step_up_max_ttl = max;
        self
    }

    /// Leaves the rate limiter unmounted.
    ///
    /// The access-control matrix alone drives every admin route three times over; left on, a
    /// throttle would be misread as an authorization failure.
    #[must_use]
    pub fn without_rate_limiting(mut self) -> Self {
        self.rate_limit.enabled = false;
        self
    }

    /// Wires the deployment that configured no `WebAuthn` origin, so every passkey route answers
    /// `503`.
    ///
    /// Distinct from a switched-off `accounts.passkeys` flag (`404`): this is an operator
    /// misconfiguration, not an absent feature.
    #[must_use]
    pub fn without_passkeys(mut self) -> Self {
        self.webauthn = None;
        self
    }

    /// Switches `disabled` off, as an operator would on the feature-flag page.
    ///
    /// Lets a test drive a route whose feature is off: `flags.rs`'s unit tests cover resolution
    /// logic only, not that the gate is mounted on a real router.
    #[must_use]
    pub fn with_features_disabled(mut self, disabled: &[tankovault_domain::Feature]) -> Self {
        self.features = FeatureGate::with_disabled(disabled);
        self
    }

    /// Forces named features on. Needed for the three that ship off, which no test can otherwise
    /// reach from the compiled defaults.
    #[must_use]
    pub fn with_features_enabled(mut self, enabled: &[tankovault_domain::Feature]) -> Self {
        self.features = FeatureGate::with_enabled(enabled);
        self
    }

    /// Moves named tuning values, so a test can prove a knob reaches the thing it configures
    /// without going through the admin endpoint and a refresh.
    #[must_use]
    pub fn with_tunables(mut self, values: &[(tankovault_domain::Tunable, f64)]) -> Self {
        self.tunables = tankovault_service::TunableSet::with_values(values);
        self
    }
}

/// The real router wired to an isolated database, ready to answer `oneshot` requests.
///
/// Holds the [`RecordingAuditSink`] the router was built with so tests can assert
/// audit-on-deny, and mints tokens under the same secret it signed [`AppState`] with.
pub struct TestApp {
    /// The isolated database, exposed so tests can seed and inspect rows directly.
    pub db: TestDb,
    /// The in-memory audit sink capturing every emitted event.
    pub audit: Arc<RecordingAuditSink>,
    router: axum::Router,
    /// The same store the router was built with, so [`Self::stream_ticket`] can mint one.
    stream_tickets: Arc<MemoryStreamTickets>,
    /// The session system the router issues through, so [`Self::sign_in`] can start one.
    sessions: Arc<tankovault_api::session_host::TankoSessions>,
    /// The gate the router admits through, for nonces and the revocation cache.
    access_gate: Arc<tankovault_api::session_host::AccessGate>,
    /// The key the harness proves its own tokens and sign-ins with.
    harness_key: ProofKey,
}

/// A session started as a sign-in starts one.
pub struct SignedIn {
    /// The session's id.
    pub session: uuid::Uuid,
    /// An `Authorization` header value carrying its access token as a bearer token.
    pub bearer: String,
    /// The access token alone, for a `DPoP` header or proof.
    pub token: String,
    /// A `Cookie` header value carrying its refresh token.
    pub cookie: String,
}

/// The `privacy` block the harness opens export volumes with, over `blob_root`; a suite that
/// writes volumes runs the worker under the same one.
#[must_use]
pub fn test_privacy(blob_root: impl Into<std::path::PathBuf>) -> tankovault_config::PrivacyConfig {
    // Base64 of the bytes 0 to 31: an all-zero key is refused as a placeholder.
    let key = secrecy::SecretString::from(
        ["AAECAwQFBgcICQoL", "DA0ODxAREhMUFRYX", "GBkaGxwdHh8="].concat(),
    );
    let mut cfg = tankovault_config::PrivacyConfig {
        blob: tabula_blob::BlobStoreSettings::filesystem(blob_root).with_fanout(true),
        ticket_key: key.clone(),
        ledger_key: key.clone(),
        ..tankovault_config::PrivacyConfig::default()
    };
    cfg.keys.current = Some("test".to_owned());
    cfg.keys.keys = [("test".to_owned(), key)].into();
    cfg.host.backup_retention_days = Some(30);
    cfg
}

/// The issuer and audience the harness's access tokens carry.
pub const TOKEN_ISSUER: &str = "http://localhost";

/// Access-token keys for one harness: a fresh signing key each time, so no suite can rely on
/// another's tokens.
fn harness_token_keys() -> tessera_core::TokenKeys {
    tankovault_api::session_host::token_keys(
        &tessera_core::generate_signing_key(),
        None,
        None,
        tessera_core::TokenProfile {
            issuer: TOKEN_ISSUER.to_owned(),
            audience: "tankovault-api".to_owned(),
        },
    )
    .expect("a generated key is usable")
}

/// The session system and access gate the harness router runs, with the change feed when
/// `revocation_feed` is set.
fn session_system(
    db: &TestDb,
    audit: &Arc<RecordingAuditSink>,
    export_jobs: &tankovault_api::ExportJobs,
    revocation_feed: bool,
) -> (
    Arc<tankovault_api::session_host::TankoSessions>,
    Arc<tankovault_api::session_host::AccessGate>,
) {
    let policy = tankovault_api::session_host::policy(Duration::minutes(30), Duration::days(30));
    let sessions = Arc::new(tankovault_api::session_host::sessions(
        db.pool.clone(),
        audit.clone(),
        export_jobs.clone(),
        harness_token_keys(),
        policy,
    ));
    // The harness runs no change feed unless asked: the cache stays degraded and every
    // request is checked against the database, as before the feed first loads.
    let access_gate = Arc::new(tankovault_api::session_host::AccessGate::new(
        &sessions,
        tessera_core::dpop::DpopSettings::new(
            url::Url::parse(DPOP_ORIGIN).expect("the harness origin parses"),
        )
        .into_config(
            tessera_core::NonceKeys::new(
                secrecy::SecretSlice::from(b"harness-dpop-nonce-key-0123456789".to_vec()),
                None,
            )
            .expect("the harness nonce key is usable"),
        ),
        db.pool.clone(),
    ));
    if revocation_feed {
        tankovault_api::session_host::spawn_feed(
            db.pool.clone(),
            access_gate.cache(),
            policy,
            tessera_feed::FeedConfig::for_policy(&policy),
            tokio_util::sync::CancellationToken::new(),
        );
    }
    (sessions, access_gate)
}

impl TestApp {
    /// Stands up an ephemeral database and the fully-wired router against it.
    pub async fn spawn() -> Self {
        Self::spawn_with(TestConfig::new()).await
    }

    /// As [`Self::spawn`], with the wiring axes in `cfg` overridden.
    #[expect(
        clippy::disallowed_methods,
        reason = "the three upstreams point at `.invalid` hosts that resolve nowhere: this \
                  harness never issues a request through them, so the timeouts the ban exists \
                  to require have nothing to bound"
    )]
    pub async fn spawn_with(cfg: TestConfig) -> Self {
        let db = TestDb::spawn().await;
        let audit = Arc::new(RecordingAuditSink::default());
        // Held separately so a test can mint a ticket for an arbitrary account, including a
        // suspended one the mint endpoint itself would refuse. See `Self::stream_ticket`.
        let stream_tickets = Arc::new(MemoryStreamTickets::new());

        let export_jobs =
            tankovault_api::ExportJobs::new(
                db.pool.clone(),
                &test_privacy(cfg.export_blob_root),
                &tokio_util::sync::CancellationToken::new(),
            )
            .expect("the harness export key set validates");
        let (sessions, access_gate) =
            session_system(&db, &audit, &export_jobs, cfg.revocation_feed);
        let state = AppState {
            pool: db.pool.clone(),
            export_jobs,
            sessions: Arc::clone(&sessions),
            access_gate: Arc::clone(&access_gate),
            // Empty: the harness hashes un-peppered, matching a deployment that configured
            // no pepper. `SecretSlice::default()` is an empty slice, not a missing one.
            password_pepper: Arc::new(secrecy::SecretSlice::default()),
            access_ttl: Duration::minutes(15),
            control_plane: tankovault_api::Upstream::new(
                reqwest::Client::new(),
                "http://control-plane.invalid",
                None,
                "control-plane",
            ),
            sync: tankovault_api::Upstream::new(
                reqwest::Client::new(),
                "http://sync.invalid",
                None,
                "sync",
            ),
            worker: tankovault_api::Upstream::new(
                reqwest::Client::new(),
                "http://worker.invalid",
                None,
                "worker",
            ),
            bus: None,
            stream_tickets: stream_tickets.clone(),
            audit: audit.clone(),
            features: cfg.features.clone(),
            tunables: cfg.tunables.clone(),
            // A real relying party, so passkey routes answer their genuine statuses instead of
            // a blanket `503`. No test drives a browser, so nothing here verifies a signature;
            // only the surrounding surface (auth gates, feature flags, ownership scoping) is
            // exercised.
            webauthn: cfg.webauthn,
            // A fixed key, so TOTP enrolment answers its real statuses instead of the `503` an
            // unconfigured deployment gets. Fixed, not random, because a suite that seals
            // a secret in one request and opens it in the next needs both to use the same key.
            mfa_sealer: Some(test_sealer()),
            totp_issuer: "TankoVault Test".to_owned(),
            step_up_ttl: Duration::minutes(5),
            step_up_max_ttl: cfg.step_up_max_ttl,
            mfa_challenge_ttl: Duration::minutes(5),
            mailer: cfg.mailer,
            email_base_url: "http://localhost".to_owned(),
            legal: tankovault_api::legal_documents(&cfg.legal)
                .expect("the harness legal section validates"),
            branding: tankovault_api::Branding::new(cfg.branding.clone()),
            client_channel: tankovault_api::ClientChannel::new(&cfg.client, "0.0.0")
                .expect("the harness client channel resolves"),
            // Pass-through, not a short TTL: a test that seeds rows and reads a console rollup
            // back must see its own writes.
            system_stats: tankovault_api::Cached::uncached(),
            provider_stats: tankovault_api::Cached::uncached(),
            adult_tags: Arc::new(tankovault_domain::AdultTagSet::defaults()),
        };

        // One pool for both route classes: the harness asserts behaviour, not ceilings.
        let admin_pool = state.pool.clone();
        let router = tankovault_api::build_router(
            state,
            admin_pool,
            &tankovault_config::SecurityConfig::default(),
            &cfg.rate_limit,
            MetricsRegistry::disabled(),
            Health::builder().build(),
            None,
        );

        Self {
            db,
            audit,
            router,
            stream_tickets,
            sessions,
            access_gate,
            harness_key: proof_key(HARNESS_KEY),
        }
    }

    /// Starts a session for `user` through the session system, bypassing the sign-in endpoints.
    ///
    /// Bound to the harness's own key: [`Self::request`] presents its token as a `DPoP` token
    /// with a proof, so `bearer` is sent as a test would write it.
    pub async fn sign_in(&self, user: UserId) -> SignedIn {
        self.start_session(user, Some(&self.harness_jkt())).await
    }

    /// The thumbprint of the key the harness proves with, for a fixture that writes a session
    /// the harness then refreshes.
    #[must_use]
    pub fn harness_jkt(&self) -> String {
        self.harness_key
            .thumbprint()
            .expect("the harness key has a thumbprint")
    }

    /// An access token for `user` that names no key, as no sign-in mints any more: for the test
    /// that it is refused.
    pub async fn unbound_token(&self, user: UserId) -> String {
        self.mint_for_session(user, uuid::Uuid::now_v7(), None)
            .await
    }

    /// As [`Self::sign_in`], with the session bound to `key`.
    pub async fn sign_in_bound(&self, user: UserId, key: &ProofKey) -> SignedIn {
        let jkt = key.thumbprint().expect("the test key has a thumbprint");
        self.start_session(user, Some(&jkt)).await
    }

    /// A proof by `key` for `method` `path`, bound to `token` when one is presented, carrying a
    /// current nonce.
    #[must_use]
    pub fn proof(&self, key: &ProofKey, method: &str, path: &str, token: Option<&str>) -> String {
        let jkt = key.thumbprint().expect("the test key has a thumbprint");
        let nonce = self.access_gate.nonce(&jkt);
        key.sign(
            method,
            &format!("{DPOP_ORIGIN}{path}"),
            token,
            Some(&nonce),
            time::OffsetDateTime::now_utc(),
        )
        .expect("the test key signs")
    }

    /// Whether this instance's revocation cache has loaded and is following the feed.
    #[must_use]
    pub fn revocation_cache_healthy(&self) -> bool {
        self.access_gate.cache().health() == tessera_core::Health::Healthy
    }

    /// The session system the router runs, so a suite ends and lists sessions as the API does.
    #[must_use]
    pub fn sessions(&self) -> &tankovault_api::session_host::TankoSessions {
        &self.sessions
    }

    /// Ends `session` as its owner `user` would, through the router's own session system,
    /// returning how many sessions ended.
    pub async fn end_session(&self, user: UserId, session: uuid::Uuid) -> usize {
        let mut tx = tankovault_db::begin(&self.db.pool).await.expect("begin");
        tankovault_api::session_host::lock_sessions(&self.sessions, &mut tx, user)
            .await
            .expect("lock");
        let ended = self
            .sessions
            .end_session(
                &mut tx,
                &tankovault_api::session_host::SessionSubject(user),
                session,
                tankovault_api::session_host::SessionEnd::UserRevoked.into(),
                time::OffsetDateTime::now_utc(),
            )
            .await
            .expect("end session");
        tankovault_db::commit(tx).await.expect("commit");
        let count = ended.count();
        self.sessions.finish(ended).await;
        count
    }

    async fn start_session(&self, user: UserId, jkt: Option<&str>) -> SignedIn {
        let minted = self
            .sessions
            .start(
                &tankovault_api::session_host::SessionSubject(user),
                jkt,
                None,
                time::OffsetDateTime::now_utc(),
            )
            .await
            .expect("the harness starts a session");
        let name = tessera_axum::RefreshCookie::default().name().to_owned();
        // Unwrapped here because both values are going into headers a test will send.
        SignedIn {
            session: minted.session,
            bearer: format!("Bearer {}", minted.access.expose_secret()),
            token: minted.access.expose_secret().to_owned(),
            cookie: format!("{name}={}", minted.refresh.expose_secret()),
        }
    }

    /// Mints a single-use stream ticket for `user`, bypassing `POST /v1/me/stream-ticket`.
    ///
    /// The mint endpoint is gated by `AuthUser`, which refuses a suspended account; going
    /// through the store directly keeps that leg of the access matrix testable.
    pub async fn stream_ticket(&self, user: UserId) -> String {
        // Unwrapped here because a test's next move is to put it in a query string.
        self.stream_tickets
            .mint(tankovault_api::stream_tickets::StreamGrant::account(user))
            .await
            .expect("the in-memory ticket store cannot fail")
            .expose_secret()
            .to_owned()
    }

    /// Seeds a user with the given capabilities and status. See [`TestDb::seed_user`].
    pub async fn seed_user(
        &self,
        username: &str,
        perms: &[Permission],
        status: AccountStatus,
    ) -> UserId {
        self.db.seed_user(username, perms, status).await
    }

    /// Returns an `Authorization` value [`Self::request`] turns into a token for `user`, bound to
    /// the harness key, from a session started for that one request.
    ///
    /// A fresh session per request, so the token is always current: a suite that changes the
    /// account between two requests sees the change, as it would after a refresh. The session is
    /// written directly, past the account checks a sign-in makes, so a suspended account still
    /// presents one and is refused by the route, which is what the matrices assert. It is deleted
    /// once the response is in, so it leaves nothing an assertion could count.
    #[must_use]
    pub fn bearer(&self, user: UserId) -> String {
        format!("{ACCOUNT_MARKER}{}", user.as_uuid())
    }

    /// The token behind [`Self::bearer`], and the session it belongs to.
    async fn account_token(&self, user: UserId) -> (String, uuid::Uuid) {
        let session = uuid::Uuid::now_v7();
        let token = self
            .mint_for_session(user, session, Some(&self.harness_jkt()))
            .await;
        (token, session)
    }

    /// Writes a session `session` for `user` bound to the harness key, past the sign-in checks,
    /// and mints an access token for it at the account's current epoch, naming `token_jkt` as its
    /// key.
    async fn mint_for_session(
        &self,
        user: UserId,
        session: uuid::Uuid,
        token_jkt: Option<&str>,
    ) -> String {
        let jkt = self.harness_jkt();
        sqlx::query(
            "INSERT INTO tessera.sessions \
                 (id, subject, jkt, created_at, absolute_expires_at, last_refreshed_at) \
             VALUES ($1, $2::uuid::text, $3, now(), now() + interval '1 day', now())",
        )
        .bind(session)
        .bind(user.as_uuid())
        .bind(&jkt)
        .execute(&self.db.pool)
        .await
        .expect("the harness writes a session");
        let epoch = {
            use tessera_core::Store as _;
            let store = self.sessions.store();
            let mut tx = store.begin().await.expect("begin");
            let epoch = store
                .epoch(&mut tx, &user.as_uuid().to_string())
                .await
                .expect("the harness reads the epoch");
            store.commit(tx).await.expect("commit");
            epoch
        };
        let claims = tankovault_api::session_host::TankoClaims {
            name: "harness".to_owned(),
            perms: Vec::new(),
            mfa: false,
            adult: false,
        };
        // Unwrapped here because it is going into a header a test will send.
        tessera_core::mint(
            &self.sessions.keys(),
            &tessera_core::MintRequest {
                subject: &user.as_uuid().to_string(),
                session,
                epoch,
                jkt: token_jkt,
                claims: &claims,
                ttl: Duration::minutes(15),
            },
            time::OffsetDateTime::now_utc(),
        )
        .await
        .expect("the harness mints a token")
        .expose_secret()
        .to_owned()
    }

    /// Turns a harness credential into what a client sends: the token under the `DPoP` scheme,
    /// with a proof by the harness key for this request. A sign-in or refresh without a proof
    /// gets one by the harness key. Any other credential is left as written. Returns the session
    /// written for this one request, if any.
    async fn present_harness_credential(&self, request: &mut Request<Body>) -> Option<uuid::Uuid> {
        let authorization = request
            .headers()
            .get(axum::http::header::AUTHORIZATION)
            .and_then(|value| value.to_str().ok())
            .map(str::to_owned);
        let mut ephemeral = None;
        let token = match authorization.as_deref() {
            Some(value) if value.starts_with(ACCOUNT_MARKER) => {
                let user = uuid::Uuid::parse_str(&value[ACCOUNT_MARKER.len()..])
                    .expect("a harness marker names a user");
                let (token, session) = self.account_token(UserId::from_uuid(user)).await;
                ephemeral = Some(session);
                Some(token)
            }
            Some(value) => match value.strip_prefix("Bearer ") {
                Some(token) if self.bound_to_harness(token) => Some(token.to_owned()),
                _ => return None,
            },
            None => None,
        };
        let path = request.uri().path().to_owned();
        if token.is_none()
            && !(request.method() == axum::http::Method::POST
                && SIGN_IN_PATHS.contains(&path.as_str())
                && !request.headers().contains_key("dpop"))
        {
            return None;
        }
        let proof = self.proof(
            &self.harness_key,
            request.method().as_str(),
            &path,
            token.as_deref(),
        );
        let headers = request.headers_mut();
        if let Some(token) = token {
            headers.insert(
                axum::http::header::AUTHORIZATION,
                format!("DPoP {token}")
                    .parse()
                    .expect("a token is a header value"),
            );
        }
        headers.insert("dpop", proof.parse().expect("a proof is a header value"));
        ephemeral
    }

    /// Whether `token` is one of this harness's, bound to the harness key.
    fn bound_to_harness(&self, token: &str) -> bool {
        let Ok(tessera_core::Verified::Current(claims) | tessera_core::Verified::Stale(claims)) =
            tessera_core::verify::<serde_json::Value>(
                &self.sessions.keys(),
                token,
                time::Duration::seconds(30),
                time::OffsetDateTime::now_utc(),
            )
        else {
            return false;
        };
        claims.cnf.is_some_and(|cnf| cnf.jkt == self.harness_jkt())
    }

    /// Enrols a confirmed authenticator app for `user`, returning its secret.
    ///
    /// Goes through the repository, not the HTTP surface, because the HTTP surface is
    /// often the thing under test: a suite checking that admin writes demand a step-up should
    /// not have to drive four enrolment requests first, and a failure in one of those would
    /// surface as a confusing failure in the other.
    ///
    /// The secret is sealed with the same fixed key `spawn_with` hands `AppState`, so codes
    /// produced from the returned value are codes the server will accept. Feed it to
    /// [`totp_code`].
    pub async fn seed_totp(&self, user: UserId) -> secrecy::SecretSlice<u8> {
        use secrecy::ExposeSecret as _;
        let secret = tankovault_auth::totp::generate_secret();
        let sealed = test_sealer()
            .seal(secret.expose_secret())
            .expect("seal a test TOTP secret");
        tankovault_db::repo::users::mfa::begin_totp_enrolment(&self.db.pool, user, &sealed, "test")
            .await
            .expect("store the enrolment");
        // Step `0`, i.e. the Unix epoch, is far enough in the past to be no replay floor at all.
        tankovault_db::repo::users::mfa::confirm_totp(&self.db.pool, user, 0)
            .await
            .expect("confirm the enrolment");
        secret
    }

    /// Mints a live step-up grant for `user`, returning the `X-Step-Up` header value.
    ///
    /// Minted through the store, not `POST /v1/me/step-up`, for the same reason
    /// [`Self::seed_totp`] bypasses the enrolment endpoints, and because the endpoint's own
    /// gate would mask the check under test on the route the grant is being used for.
    ///
    /// `method` decides whether the grant survives enrolment: a `Password` grant stops counting
    /// the moment a factor exists, which is itself a thing worth testing.
    pub async fn step_up(&self, user: UserId, method: StepUpMethod) -> String {
        self.step_up_expiring_at(
            user,
            method,
            time::OffsetDateTime::now_utc() + Duration::minutes(5),
        )
        .await
    }

    /// [`Self::step_up`] with the lapse time chosen, including one already in the past.
    ///
    /// The window is the only thing bounding a stolen grant, and it is enforced by a predicate
    /// in one `SELECT`: drop it and every elevation ever issued becomes permanent, with no
    /// functional test noticing. Reaching the expired case needs a grant minted old, since
    /// nothing else can move the clock.
    pub async fn step_up_expiring_at(
        &self,
        user: UserId,
        method: StepUpMethod,
        expires_at: time::OffsetDateTime,
    ) -> String {
        use secrecy::ExposeSecret as _;
        let token = tankovault_auth::generate_handle();
        tankovault_db::repo::users::mfa::insert_step_up(
            &self.db.pool,
            user,
            &tankovault_auth::hash_handle(&token),
            method,
            expires_at,
        )
        .await
        .expect("store the step-up grant");
        token.expose_secret().to_owned()
    }

    /// Enrols a factor **and** elevates in one call, which is what most suites want, since almost
    /// every sensitive route needs both and neither is what they are testing.
    pub async fn enrolled_and_elevated(&self, user: UserId) -> String {
        self.seed_totp(user).await;
        self.step_up(user, StepUpMethod::Totp).await
    }

    /// Drives a raw request through the real router, presenting a harness credential the way a
    /// client would (see [`Self::bearer`] and [`Self::sign_in`]).
    pub async fn request(&self, mut req: Request<Body>) -> Response<Body> {
        let ephemeral = self.present_harness_credential(&mut req).await;
        let response = self.request_as_written(req).await;
        if let Some(session) = ephemeral {
            sqlx::query("DELETE FROM tessera.sessions WHERE id = $1")
                .bind(session)
                .execute(&self.db.pool)
                .await
                .expect("the harness removes its session");
        }
        response
    }

    /// Drives `req` through the router exactly as written, with no harness credential or proof
    /// added: for a test of what happens without one.
    pub async fn request_as_written(&self, req: Request<Body>) -> Response<Body> {
        self.router
            .clone()
            .oneshot(req)
            .await
            .expect("router is infallible")
    }

    /// Issues a request and returns the status and JSON body (or [`serde_json::Value::Null`] when
    /// the body is empty), so a test reads as a single assertion.
    pub async fn call(
        &self,
        method: &str,
        path: &str,
        bearer: Option<&str>,
        body: Option<serde_json::Value>,
    ) -> (StatusCode, serde_json::Value) {
        self.call_elevated(method, path, bearer, None, body).await
    }

    /// [`Self::call`], additionally presenting a step-up grant in `X-Step-Up`.
    ///
    /// A separate entry point, not a sixth parameter on `call`, because the overwhelming
    /// majority of calls carry no elevation and a `None` in every one of them would be noise.
    pub async fn call_elevated(
        &self,
        method: &str,
        path: &str,
        bearer: Option<&str>,
        step_up: Option<&str>,
        body: Option<serde_json::Value>,
    ) -> (StatusCode, serde_json::Value) {
        let mut builder = Request::builder().method(method).uri(path);
        if let Some(bearer) = bearer {
            builder = builder.header(axum::http::header::AUTHORIZATION, bearer);
        }
        if let Some(step_up) = step_up {
            builder = builder.header(tankovault_api::STEP_UP_HEADER, step_up);
        }
        let request = match body {
            Some(json) => builder
                .header(axum::http::header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    serde_json::to_vec(&json).expect("serialize body"),
                ))
                .expect("build request"),
            None => builder.body(Body::empty()).expect("build request"),
        };

        let response = self.request(request).await;
        let status = response.status();
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("read response body");
        let json = if bytes.is_empty() {
            serde_json::Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null)
        };
        (status, json)
    }
}

/// The fixed sealing key every harness instance uses for TOTP secrets.
///
/// Fixed, not random, because a suite that seals a secret through [`TestApp::seed_totp`] and
/// opens it through a request in the next line needs both halves to agree, and because a failure
/// caused by two different random keys reads as "the code was wrong", the least diagnosable
/// outcome available.
fn test_sealer() -> tankovault_auth::Sealer {
    tankovault_auth::Sealer::new(&[0x2a; 32])
}

/// The code `secret` produces right now, for driving a sign-in or a step-up.
///
/// Computed with the server's own implementation, not a second one written for tests: a
/// hand-rolled copy that agreed with the RFC but disagreed with this build would fail every
/// suite with "wrong code" and point at nothing.
#[must_use]
pub fn totp_code(secret: &secrecy::SecretSlice<u8>) -> String {
    use secrecy::ExposeSecret as _;
    let step = tankovault_auth::totp::step_at(time::OffsetDateTime::now_utc());
    tankovault_auth::totp::code_at_step(secret, step)
        .expose_secret()
        .to_owned()
}
