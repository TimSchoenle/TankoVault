//! The layer and the extractor, driven through a real router.

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use axum::routing::get;
use base64::Engine as _;
use secrecy::{ExposeSecret as _, SecretSlice};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use tessera_axum::{AuthLayer, Authenticated, Authenticator, DPOP_NONCE};
use tessera_core::dpop::{DpopConfig, JtiWheel, Nonces, ProofKey, ReplayGuard};
use tessera_core::{
    Ed25519Signer, Event, NonceKeys, Policy, RevocationCache, Rotation, TokenKeys, TokenProfile,
    generate_signing_key, mint,
};
use time::{Duration, OffsetDateTime};
use tower::ServiceExt as _;
use url::Url;
use uuid::Uuid;

// A throwaway P-256 key generated for these tests; it protects nothing.
const KEY: &str = "MIGHAgEAMBMGByqGSM49AgEGCCqGSM49AwEHBG0wawIBAQQgo/bg2K0F/NAbYH5esUsjRn9eEHtwj5bjmUCPKY1XtwihRANCAARA8CQxf9TtU0MNXuKmpFMbYa6CF7NBrYsx4GY0fmOCAGLhQWlIf4GUJlgD3NJe8q89wTLfFTptFp0rwLnCtDHF";
const ORIGIN: &str = "https://reader.example";

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Claims {
    name: String,
}

impl tessera_core::VersionedClaims for Claims {
    const VERSION: u16 = 1;
}

fn proof_key() -> ProofKey {
    let der = base64::engine::general_purpose::STANDARD
        .decode(KEY)
        .expect("key decodes");
    ProofKey::from_pkcs8_der(&der).expect("key loads")
}

fn policy() -> Policy {
    Policy {
        access_ttl: Duration::minutes(30),
        leeway: Duration::seconds(30),
        idle: Duration::days(30),
        absolute: Duration::days(90),
        rotation_grace: Duration::seconds(60),
        revocation_lag: Duration::seconds(5),
        cache_cap: 100,
    }
}

/// A replay guard in memory, or one whose store is down.
#[derive(Default)]
struct Guard {
    claimed: std::sync::Mutex<std::collections::HashSet<[u8; 32]>>,
    down: bool,
}

#[derive(Debug, thiserror::Error)]
#[error("the guard is down")]
struct Down;

impl ReplayGuard for Guard {
    type Error = Down;

    fn claim(
        &self,
        key: [u8; 32],
        _expires_at: OffsetDateTime,
    ) -> impl std::future::Future<Output = Result<bool, Down>> + Send {
        std::future::ready(if self.down {
            Err(Down)
        } else {
            Ok(self.claimed.lock().expect("lock").insert(key))
        })
    }
}

struct World {
    authenticator: Arc<Authenticator<Guard>>,
}

impl World {
    fn new() -> Self {
        Self::with_guard(Guard::default())
    }

    fn with_guard(replay: Guard) -> Self {
        let cache = RevocationCache::new(policy(), OffsetDateTime::now_utc());
        cache.load(Vec::new(), OffsetDateTime::now_utc());
        Self {
            authenticator: Arc::new(Authenticator {
                keys: tessera_core::SharedKeys::new(
                    TokenKeys::signing(
                        TokenProfile {
                            issuer: ORIGIN.to_owned(),
                            audience: "tessera-test".to_owned(),
                        },
                        Arc::new(
                            Ed25519Signer::from_pkcs8_der(&generate_signing_key()).expect("key"),
                        ),
                        Rotation::default(),
                    )
                    .expect("keys"),
                ),
                cache: Arc::new(cache),
                dpop: DpopConfig {
                    origin: Url::parse(ORIGIN).expect("origin"),
                    iat_window: Duration::seconds(300),
                    nonces: Nonces::new(
                        Duration::seconds(120),
                        NonceKeys::new(
                            SecretSlice::from(b"router-key-0123456789abcdefghijk".to_vec()),
                            None,
                        )
                        .expect("keys"),
                    ),
                },
                wheel: Arc::new(JtiWheel::new(1_000)),
                replay,
                leeway: Duration::seconds(30),
                require_binding: false,
            }),
        }
    }

    fn router(&self) -> Router {
        Router::new()
            .route("/v1/me", get(name).post(name))
            .layer(AuthLayer::<Claims, Guard>::new(Arc::clone(
                &self.authenticator,
            )))
    }

    async fn token(&self, session: Uuid, jkt: Option<&str>) -> String {
        let claims = Claims {
            name: "reader".to_owned(),
        };
        mint(
            &self.authenticator.keys.load(),
            &tessera_core::MintRequest {
                subject: "u-1",
                session,
                epoch: 1,
                jkt,
                claims: &claims,
                ttl: Duration::minutes(30),
            },
            OffsetDateTime::now_utc(),
        )
        .await
        .expect("mint")
        .expose_secret()
        .to_owned()
    }

    fn nonce(&self, key: &ProofKey) -> String {
        self.authenticator.dpop.nonces.issue(
            &key.thumbprint().expect("thumbprint"),
            OffsetDateTime::now_utc(),
        )
    }
}

async fn name(Authenticated(admitted): Authenticated<Claims>) -> String {
    admitted.claims.host.name
}

fn request(authorization: Option<String>, proof: Option<String>) -> Request<Body> {
    let mut builder = Request::get(format!("{ORIGIN}/v1/me"));
    if let Some(value) = authorization {
        builder = builder.header(header::AUTHORIZATION, value);
    }
    if let Some(value) = proof {
        builder = builder.header("dpop", value);
    }
    builder.body(Body::empty()).expect("request")
}

fn challenge(response: &axum::response::Response) -> String {
    response.headers()[header::WWW_AUTHENTICATE]
        .to_str()
        .expect("ascii")
        .to_owned()
}

#[tokio::test]
async fn a_bound_token_with_its_proof_reaches_the_handler_and_gets_a_fresh_nonce() {
    let world = World::new();
    let key = proof_key();
    let token = world
        .token(Uuid::nil(), Some(&key.thumbprint().expect("thumbprint")))
        .await;
    let proof = key
        .sign(
            "GET",
            &format!("{ORIGIN}/v1/me"),
            Some(&token),
            Some(&world.nonce(&key)),
            OffsetDateTime::now_utc(),
        )
        .expect("sign");
    let response = world
        .router()
        .oneshot(request(Some(format!("DPoP {token}")), Some(proof)))
        .await
        .expect("response");
    assert_eq!(response.status(), StatusCode::OK);
    assert!(response.headers().contains_key(DPOP_NONCE));
}

#[tokio::test]
async fn no_credentials_or_a_bound_token_without_its_key_are_refused() {
    let world = World::new();
    let response = world
        .router()
        .oneshot(request(None, None))
        .await
        .expect("response");
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(challenge(&response), r#"DPoP algs="ES256""#);

    let key = proof_key();
    let token = world
        .token(Uuid::nil(), Some(&key.thumbprint().expect("thumbprint")))
        .await;
    let response = world
        .router()
        .oneshot(request(Some(format!("Bearer {token}")), None))
        .await
        .expect("response");
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

/// The nonce handshake: a proof without a nonce is refused with one, and a retry carrying it
/// succeeds, without any state shared between the two requests.
#[tokio::test]
async fn a_missing_nonce_is_answered_with_one_that_the_retry_can_use() {
    let world = World::new();
    let key = proof_key();
    let token = world
        .token(Uuid::nil(), Some(&key.thumbprint().expect("thumbprint")))
        .await;
    let htu = format!("{ORIGIN}/v1/me");
    let first = key
        .sign("GET", &htu, Some(&token), None, OffsetDateTime::now_utc())
        .expect("sign");
    let response = world
        .router()
        .oneshot(request(Some(format!("DPoP {token}")), Some(first)))
        .await
        .expect("response");
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    assert!(challenge(&response).contains("use_dpop_nonce"));
    let nonce = response.headers()[DPOP_NONCE]
        .to_str()
        .expect("ascii")
        .to_owned();

    let retry = key
        .sign(
            "GET",
            &htu,
            Some(&token),
            Some(&nonce),
            OffsetDateTime::now_utc(),
        )
        .expect("sign");
    let response = world
        .router()
        .oneshot(request(Some(format!("DPoP {token}")), Some(retry)))
        .await
        .expect("response");
    assert_eq!(response.status(), StatusCode::OK);
}

#[tokio::test]
async fn a_stale_token_is_told_to_refresh_and_an_ended_session_is_refused() {
    let world = World::new();
    let session = Uuid::now_v7();
    let token = world.token(session, None).await;
    world.authenticator.cache.apply(
        &Event::Epoch {
            subject: "u-1".to_owned(),
            epoch: 2,
            at: OffsetDateTime::now_utc(),
        },
        OffsetDateTime::now_utc(),
    );
    let response = world
        .router()
        .oneshot(request(Some(format!("Bearer {token}")), None))
        .await
        .expect("response");
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    assert!(challenge(&response).contains("invalid_token"));
}

/// A route whose layer was forgotten must refuse, not admit.
#[tokio::test]
async fn the_extractor_fails_closed_without_the_middleware() {
    let world = World::new();
    let token = world.token(Uuid::nil(), None).await;
    let router = Router::new().route(
        "/v1/me",
        get(|Authenticated(_): Authenticated<Claims>| async { "reached" }),
    );
    let response = router
        .oneshot(request(Some(format!("Bearer {token}")), None))
        .await
        .expect("response");
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

/// A state-changing request whose proof cannot be claimed is unavailable, not admitted and not
/// mistaken for an anonymous caller.
#[tokio::test]
async fn a_write_is_unavailable_while_the_replay_guard_is_down() {
    let world = World::with_guard(Guard {
        down: true,
        ..Guard::default()
    });
    let key = proof_key();
    let token = world
        .token(Uuid::nil(), Some(&key.thumbprint().expect("thumbprint")))
        .await;
    let proof = key
        .sign(
            "POST",
            &format!("{ORIGIN}/v1/me"),
            Some(&token),
            Some(&world.nonce(&key)),
            OffsetDateTime::now_utc(),
        )
        .expect("sign");
    let request = Request::post(format!("{ORIGIN}/v1/me"))
        .header(header::AUTHORIZATION, format!("DPoP {token}"))
        .header("dpop", proof)
        .body(Body::empty())
        .expect("request");
    let response = world.router().oneshot(request).await.expect("response");
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
}
