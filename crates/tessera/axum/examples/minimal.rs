//! The smallest complete tessera application: sign in with a `DPoP` proof, call a protected
//! route, refresh, sign out. Everything lives in memory, so it runs with no database:
//!
//! ```text
//! cargo run -p tessera-axum --example minimal
//! ```
//!
//! Then open <http://127.0.0.1:3000>: the page there is a browser client that signs its `DPoP`
//! proofs with the browser's Web Crypto API and drives every route below.
//!
//! A real deployment swaps `tessera-memory` for `tessera-pg` (`tessera_pg::start`) and loads the
//! signing key and the nonce key from its secret store instead of generating them.

use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use axum_extra::extract::CookieJar;
use secrecy::{ExposeSecret as _, SecretSlice, SecretString};
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::sync::Arc;
use tessera_axum::{AuthLayer, Authenticated, Authenticator, RefreshCookie};
use tessera_core::dpop::{DpopConfig, Nonces};
use tessera_core::{
    Admission, AuditEvent, Ed25519Signer, Host, NonceKeys, Policy, RevocationCache, Rotation,
    Sessions, Standing, Store as _, Subject, TokenKeys, TokenProfile, VersionedClaims,
    generate_signing_key,
};
use tessera_memory::{MemoryChangeSource, MemoryReplayGuard, MemoryStore, MemoryStoreError};
use time::{Duration, OffsetDateTime};

/// The origin `DPoP` proofs name: where the client sends its requests.
const ORIGIN: &str = "http://127.0.0.1:3000";

/// Who a session belongs to: here, a user name.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct User(String);

impl Subject for User {
    fn to_ref(&self) -> Cow<'_, str> {
        Cow::Borrowed(&self.0)
    }

    fn from_ref(subject_ref: &str) -> Option<Self> {
        Some(Self(subject_ref.to_owned()))
    }
}

/// What every access token carries besides tessera's own claims.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Claims {
    name: String,
}

impl VersionedClaims for Claims {
    const VERSION: u16 = 1;
}

/// The application's side of the session system: who may sign in, and where audit goes.
struct App;

impl Host<MemoryStore> for App {
    type Subject = User;
    type Claims = Claims;
    type Refusal = &'static str;

    fn load_claims(
        &self,
        _tx: &mut tessera_memory::MemoryTx,
        user: &User,
    ) -> impl Future<Output = Result<Admission<Claims, &'static str>, MemoryStoreError>> + Send
    {
        // A real host reads its account row here, in the session system's transaction.
        std::future::ready(Ok(Admission::Admit(Claims {
            name: user.0.clone(),
        })))
    }

    fn audit(&self, event: AuditEvent) -> impl Future<Output = ()> + Send {
        println!("audit: {event:?}");
        std::future::ready(())
    }
}

type AppSessions = Sessions<App, MemoryStore>;

#[derive(Clone)]
struct AppState {
    sessions: Arc<AppSessions>,
    authenticator: Arc<Authenticator<MemoryReplayGuard>>,
    cookie: Arc<RefreshCookie>,
}

#[derive(Deserialize)]
struct SignIn {
    name: String,
}

#[derive(Serialize)]
struct Issued {
    // The one place the access token leaves its `SecretString`: onto the wire, to its holder.
    #[serde(serialize_with = "expose")]
    access_token: SecretString,
    token_type: &'static str,
    expires_in: i64,
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let app = app()?;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:3000").await?;
    println!("listening on {ORIGIN}");
    axum::serve(listener, app).await?;
    Ok(())
}

/// The whole application; spawns its change feed, so it needs a Tokio runtime.
fn app() -> Result<Router, Box<dyn std::error::Error>> {
    let policy = Policy {
        access_ttl: Duration::minutes(15),
        leeway: Duration::seconds(30),
        idle: Duration::days(30),
        absolute: Duration::days(90),
        rotation_grace: Duration::seconds(60),
        revocation_lag: Duration::seconds(5),
        cache_cap: 100_000,
    };
    let keys = TokenKeys::signing(
        TokenProfile {
            issuer: ORIGIN.to_owned(),
            audience: "minimal".to_owned(),
        },
        Arc::new(Ed25519Signer::from_pkcs8_der(&generate_signing_key())?),
        Rotation::default(),
    )?;
    let store = MemoryStore::new();
    let sessions = Arc::new(Sessions::new(App, store.clone(), keys, policy));

    // The change feed keeps this instance's revocation cache current; until it has loaded, every
    // token is confirmed in storage.
    let cache = Arc::new(RevocationCache::new(policy, OffsetDateTime::now_utc()));
    tokio::spawn(tessera_feed::run_feed(
        MemoryChangeSource::new(store.clone()),
        Arc::clone(&cache),
        policy,
        tessera_feed::FeedConfig::default(),
        tokio_util::sync::CancellationToken::new(),
    ));

    let dpop = DpopConfig {
        origin: url::Url::parse(ORIGIN)?,
        iat_window: Duration::seconds(300),
        nonces: Nonces::new(
            Duration::seconds(120),
            NonceKeys::new(SecretSlice::from(rand_bytes().to_vec()), None)?,
        ),
    };
    let authenticator = Arc::new(Authenticator::new(
        &sessions,
        cache,
        dpop,
        MemoryReplayGuard::new(store),
    ));
    let state = AppState {
        sessions,
        authenticator: Arc::clone(&authenticator),
        cookie: Arc::new(RefreshCookie::default()),
    };

    Ok(Router::new()
        .route("/", get(page))
        .route("/app.js", get(script))
        .route("/app.css", get(styles))
        .route("/sign-in", post(sign_in))
        .route("/refresh", post(refresh))
        .route("/sign-out", post(sign_out))
        .route("/me", get(me))
        .layer(AuthLayer::<Claims, _>::new(authenticator))
        .with_state(state))
}

/// The page's policy: nothing but this origin, and no inline script, so an injected one could
/// neither run nor send the in-memory access token anywhere.
const CSP: &str = "default-src 'none'; script-src 'self'; style-src 'self'; connect-src 'self'; \
                   base-uri 'none'; form-action 'none'; frame-ancestors 'none'";

/// The browser client.
async fn page() -> Response {
    asset(
        "text/html; charset=utf-8",
        include_str!("minimal-ui/index.html"),
    )
}

async fn script() -> Response {
    asset(
        "text/javascript; charset=utf-8",
        include_str!("minimal-ui/app.js"),
    )
}

async fn styles() -> Response {
    asset(
        "text/css; charset=utf-8",
        include_str!("minimal-ui/app.css"),
    )
}

fn asset(content_type: &'static str, body: &'static str) -> Response {
    (
        [
            (header::CONTENT_TYPE, content_type),
            (header::CONTENT_SECURITY_POLICY, CSP),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        ],
        body,
    )
        .into_response()
}

/// Starts a session bound to the key the `DPoP` proof proves.
async fn sign_in(
    State(state): State<AppState>,
    headers: HeaderMap,
    jar: CookieJar,
    Json(body): Json<SignIn>,
) -> Response {
    // A real host checks a password or passkey here.
    let now = OffsetDateTime::now_utc();
    let jkt = match state
        .authenticator
        .prove_key(&headers, "POST", "/sign-in", now)
        .await
    {
        Ok(jkt) => jkt,
        Err(tessera_axum::ProofRefused::Refused(refusal)) => {
            return refusal.into_response(axum::body::Body::empty());
        }
        Err(tessera_axum::ProofRefused::Unavailable(_)) => {
            return StatusCode::SERVICE_UNAVAILABLE.into_response();
        }
    };
    match state
        .sessions
        .start(&User(body.name), Some(&jkt), None, now)
        .await
    {
        Ok(minted) => issued(&state, jar, minted),
        Err(_) => StatusCode::FORBIDDEN.into_response(),
    }
}

/// Rotates the refresh cookie and mints a new access token.
async fn refresh(State(state): State<AppState>, headers: HeaderMap, jar: CookieJar) -> Response {
    let now = OffsetDateTime::now_utc();
    let Some(presented) = state.cookie.read(&jar) else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    // Forwarded as sign-in does: a stale nonce must reach the client as a `use_dpop_nonce`
    // challenge carrying a fresh one, or it cannot retry.
    let jkt = match state
        .authenticator
        .prove_key(&headers, "POST", "/refresh", now)
        .await
    {
        Ok(jkt) => jkt,
        Err(tessera_axum::ProofRefused::Refused(refusal)) => {
            return refusal.into_response(axum::body::Body::empty());
        }
        Err(tessera_axum::ProofRefused::Unavailable(_)) => {
            return StatusCode::SERVICE_UNAVAILABLE.into_response();
        }
    };
    match state.sessions.refresh(&presented, Some(&jkt), now).await {
        Ok(minted) => issued(&state, jar, minted),
        Err(_) => (jar.add(state.cookie.removal()), StatusCode::UNAUTHORIZED).into_response(),
    }
}

/// Ends the session the refresh cookie belongs to.
async fn sign_out(State(state): State<AppState>, jar: CookieJar) -> Response {
    if let Some(presented) = state.cookie.read(&jar)
        && state
            .sessions
            .logout(&presented, OffsetDateTime::now_utc())
            .await
            .is_err()
    {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    }
    (jar.add(state.cookie.removal()), StatusCode::NO_CONTENT).into_response()
}

/// A protected route: the layer admitted the token; while the cache cannot vouch for it, the
/// route settles it in storage first.
async fn me(
    State(state): State<AppState>,
    Authenticated(admitted): Authenticated<Claims>,
) -> Response {
    if admitted.needs_database {
        let store = state.sessions.store();
        let Ok(mut tx) = store.begin().await else {
            return StatusCode::SERVICE_UNAVAILABLE.into_response();
        };
        let standing = state
            .sessions
            .confirm(
                &mut tx,
                &User(admitted.claims.sub.clone()),
                admitted.claims.sid,
                admitted.claims.uep,
                OffsetDateTime::now_utc(),
            )
            .await;
        if store.commit(tx).await.is_err() {
            return StatusCode::SERVICE_UNAVAILABLE.into_response();
        }
        match standing {
            Ok(Standing::Current) => {}
            Ok(Standing::Stale | Standing::SessionEnded) => {
                return StatusCode::UNAUTHORIZED.into_response();
            }
            Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
        }
    }
    Json(serde_json::json!({ "name": admitted.claims.host.name })).into_response()
}

fn issued(state: &AppState, jar: CookieJar, minted: tessera_core::Minted) -> Response {
    let jar = jar.add(state.cookie.build(&minted.refresh, minted.refresh_max_age));
    let body = Issued {
        token_type: minted.token_type().as_str(),
        expires_in: minted.expires_in.whole_seconds(),
        access_token: minted.access,
    };
    (jar, Json(body)).into_response()
}

fn expose<S: serde::Serializer>(secret: &SecretString, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(secret.expose_secret())
}

/// 32 random bytes for the nonce key; a real deployment loads a persistent one, shared by
/// every instance.
fn rand_bytes() -> [u8; 32] {
    use rand::Rng as _;
    let mut bytes = [0u8; 32];
    rand::rng().fill_bytes(&mut bytes);
    bytes
}

#[cfg(test)]
mod tests {
    use super::{ORIGIN, app};
    use axum::body::Body;
    use axum::http::{Request, StatusCode, header};
    use base64::Engine as _;
    use tessera_axum::DPOP_NONCE;
    use tessera_core::dpop::ProofKey;
    use time::OffsetDateTime;
    use tower::ServiceExt as _;

    /// A fixed P-256 test key, PKCS#8 DER in base64.
    const KEY: &str = "MIGHAgEAMBMGByqGSM49AgEGCCqGSM49AwEHBG0wawIBAQQgo/bg2K0F/NAbYH5esUsjRn9eEHtwj5bjmUCPKY1XtwihRANCAARA8CQxf9TtU0MNXuKmpFMbYa6CF7NBrYsx4GY0fmOCAGLhQWlIf4GUJlgD3NJe8q89wTLfFTptFp0rwLnCtDHF";

    /// Refresh once answered a stale or missing nonce with a bare 401, dropping the
    /// `use_dpop_nonce` challenge and its fresh `DPoP-Nonce`, so a client idle past the nonce's
    /// lifetime could never refresh again.
    #[tokio::test]
    async fn refresh_answers_a_stale_nonce_with_a_challenge_the_client_can_retry() {
        let der = base64::engine::general_purpose::STANDARD
            .decode(KEY)
            .expect("key decodes");
        let key = ProofKey::from_pkcs8_der(&der).expect("key loads");
        let proof = key
            .sign(
                "POST",
                &format!("{ORIGIN}/refresh"),
                None,
                None,
                OffsetDateTime::now_utc(),
            )
            .expect("proof signs");
        let request = Request::post("/refresh")
            .header(header::COOKIE, "__Host-refresh_token=any")
            .header("DPoP", proof)
            .body(Body::empty())
            .expect("request builds");

        let response = app()
            .expect("app builds")
            .oneshot(request)
            .await
            .expect("served");

        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        let challenge = response
            .headers()
            .get(header::WWW_AUTHENTICATE)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default();
        assert!(
            challenge.contains("use_dpop_nonce"),
            "challenge: {challenge}"
        );
        assert!(response.headers().contains_key(DPOP_NONCE));
    }
}
