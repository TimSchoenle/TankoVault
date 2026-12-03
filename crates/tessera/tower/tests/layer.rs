//! The layer around a plain tower service, with no web framework.

use base64::Engine as _;
use http::{Request, Response};
use secrecy::{ExposeSecret as _, SecretSlice};
use serde::{Deserialize, Serialize};
use std::convert::Infallible;
use std::sync::Arc;
use tessera_core::dpop::{DpopConfig, JtiWheel, Nonces, ProofKey};
use tessera_core::{
    Ed25519Signer, NonceKeys, Policy, RevocationCache, Rotation, TokenKeys, TokenProfile,
    generate_signing_key, mint,
};
use tessera_tower::{AuthLayer, Authenticator, DPOP_NONCE, Outcome};
use time::{Duration, OffsetDateTime};
use tower::{Layer as _, ServiceExt as _, service_fn};
use url::Url;
use uuid::Uuid;

// A throwaway P-256 key generated for these tests; it protects nothing.
const KEY: &str = "MIGHAgEAMBMGByqGSM49AgEGCCqGSM49AwEHBG0wawIBAQQgo/bg2K0F/NAbYH5esUsjRn9eEHtwj5bjmUCPKY1XtwihRANCAARA8CQxf9TtU0MNXuKmpFMbYa6CF7NBrYsx4GY0fmOCAGLhQWlIf4GUJlgD3NJe8q89wTLfFTptFp0rwLnCtDHF";
const ORIGIN: &str = "https://reader.example";

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Claims {
    name: String,
}

fn authenticator() -> Arc<Authenticator> {
    let policy = Policy {
        access_ttl: Duration::minutes(30),
        leeway: Duration::seconds(30),
        idle: Duration::days(30),
        absolute: Duration::days(90),
        rotation_grace: Duration::seconds(60),
        revocation_lag: Duration::seconds(5),
        cache_cap: 100,
    };
    let cache = RevocationCache::new(policy, OffsetDateTime::now_utc());
    cache.load(Vec::new(), OffsetDateTime::now_utc());
    Arc::new(Authenticator {
        keys: Arc::new(
            TokenKeys::signing(
                TokenProfile {
                    issuer: ORIGIN.to_owned(),
                    audience: "tessera-test".to_owned(),
                },
                Arc::new(Ed25519Signer::from_pkcs8_der(&generate_signing_key()).expect("key")),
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
                    SecretSlice::from(b"layer-key-0123456789abcdefghijkl".to_vec()),
                    None,
                )
                .expect("keys"),
            ),
        },
        wheel: Arc::new(JtiWheel::new(1_000)),
        leeway: Duration::seconds(30),
        require_binding: false,
    })
}

/// What the wrapped service saw.
async fn echo(request: Request<()>) -> Result<Response<String>, Infallible> {
    let seen = match request.extensions().get::<Outcome<Claims>>() {
        Some(Outcome::Admitted(admitted)) => admitted.claims.host.name.clone(),
        Some(Outcome::Anonymous) => "anonymous".to_owned(),
        Some(Outcome::Refused(_)) => "refused".to_owned(),
        None => "missing".to_owned(),
    };
    Ok(Response::new(seen))
}

/// The layer leaves its verdict for the service and, for a bound token, a nonce on the way out;
/// it refuses nothing itself.
#[tokio::test]
async fn the_layer_records_the_outcome_and_hands_a_bound_client_a_nonce() {
    let authenticator = authenticator();
    let service = AuthLayer::<Claims>::new(Arc::clone(&authenticator)).layer(service_fn(echo));

    let anonymous = service
        .clone()
        .oneshot(
            Request::get(format!("{ORIGIN}/v1/me"))
                .body(())
                .expect("request"),
        )
        .await
        .expect("response");
    assert_eq!(anonymous.body(), "anonymous");
    assert!(!anonymous.headers().contains_key(DPOP_NONCE));

    let der = base64::engine::general_purpose::STANDARD
        .decode(KEY)
        .expect("key decodes");
    let key = ProofKey::from_pkcs8_der(&der).expect("key loads");
    let jkt = key.thumbprint().expect("thumbprint");
    let token = mint(
        &authenticator.keys,
        "u-1",
        Uuid::nil(),
        1,
        Some(&jkt),
        &Claims {
            name: "reader".to_owned(),
        },
        Duration::minutes(30),
        OffsetDateTime::now_utc(),
    )
    .await
    .expect("mint")
    .expose_secret()
    .to_owned();
    let nonce = authenticator
        .dpop
        .nonces
        .issue(&jkt, OffsetDateTime::now_utc());
    let proof = key
        .sign(
            "GET",
            &format!("{ORIGIN}/v1/me"),
            Some(&token),
            Some(&nonce),
            OffsetDateTime::now_utc(),
        )
        .expect("sign");
    let bound = service
        .oneshot(
            Request::get(format!("{ORIGIN}/v1/me"))
                .header("authorization", format!("DPoP {token}"))
                .header("dpop", proof)
                .body(())
                .expect("request"),
        )
        .await
        .expect("response");
    assert_eq!(bound.body(), "reader");
    assert!(bound.headers().contains_key(DPOP_NONCE));
}
