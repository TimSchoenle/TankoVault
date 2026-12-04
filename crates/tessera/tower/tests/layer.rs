//! The layer around a plain tower service, with no web framework.

use base64::Engine as _;
use http::{Request, Response};
use secrecy::{ExposeSecret as _, SecretSlice};
use serde::{Deserialize, Serialize};
use std::convert::Infallible;
use std::sync::Arc;
use tessera_core::dpop::{DpopConfig, JtiWheel, Nonces, ProofKey, ReplayGuard};
use tessera_core::{
    Ed25519Signer, NonceKeys, Policy, RevocationCache, Rotation, SharedKeys, TokenKeys,
    TokenProfile, generate_signing_key, mint,
};
use tessera_tower::{AuthLayer, Authenticator, Challenge, DPOP_NONCE, Outcome, ProofRefused};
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

impl tessera_core::VersionedClaims for Claims {
    const VERSION: u16 = 1;
}

/// A replay guard in memory that clones share, as instances share one store.
#[derive(Clone, Default)]
struct Guard(Arc<std::sync::Mutex<std::collections::HashSet<[u8; 32]>>>);

impl ReplayGuard for Guard {
    type Error = Infallible;

    fn claim(
        &self,
        key: [u8; 32],
        _expires_at: OffsetDateTime,
    ) -> impl std::future::Future<Output = Result<bool, Infallible>> + Send {
        std::future::ready(Ok(self.0.lock().expect("lock").insert(key)))
    }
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

fn authenticator() -> Arc<Authenticator<Guard>> {
    let cache = RevocationCache::new(policy(), OffsetDateTime::now_utc());
    cache.load(Vec::new(), OffsetDateTime::now_utc());
    Arc::new(Authenticator {
        keys: SharedKeys::new(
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
        replay: Guard::default(),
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
        Some(Outcome::Unavailable(_)) => "unavailable".to_owned(),
        None => "missing".to_owned(),
    };
    Ok(Response::new(seen))
}

/// The layer leaves its verdict for the service and, for a bound token, a nonce on the way out;
/// it refuses nothing itself.
#[tokio::test]
async fn the_layer_records_the_outcome_and_hands_a_bound_client_a_nonce() {
    let authenticator = authenticator();
    let service =
        AuthLayer::<Claims, Guard>::new(Arc::clone(&authenticator)).layer(service_fn(echo));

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

    let key = proof_key();
    let jkt = key.thumbprint().expect("thumbprint");
    let token = mint(
        &authenticator.keys.load(),
        &tessera_core::MintRequest {
            subject: "u-1",
            session: Uuid::nil(),
            epoch: 1,
            jkt: Some(&jkt),
            claims: &Claims {
                name: "reader".to_owned(),
            },
            ttl: Duration::minutes(30),
        },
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

fn proof_key() -> ProofKey {
    let der = base64::engine::general_purpose::STANDARD
        .decode(KEY)
        .expect("key decodes");
    ProofKey::from_pkcs8_der(&der).expect("key loads")
}

/// A second instance: the same keys and the same shared guard, its own cache and wheel.
fn second_instance(first: &Authenticator<Guard>) -> Arc<Authenticator<Guard>> {
    let cache = RevocationCache::new(policy(), OffsetDateTime::now_utc());
    cache.load(Vec::new(), OffsetDateTime::now_utc());
    Arc::new(Authenticator {
        keys: first.keys.clone(),
        cache: Arc::new(cache),
        dpop: first.dpop.clone(),
        wheel: Arc::new(JtiWheel::new(1_000)),
        replay: first.replay.clone(),
        leeway: first.leeway,
        require_binding: first.require_binding,
    })
}

/// The layer used to admit through the instance's own wheel only: a POST proof captured on
/// its way to one instance was admitted again by every other.
#[tokio::test]
async fn a_state_changing_proof_is_admitted_by_one_instance_only() {
    let first = authenticator();
    let second = second_instance(&first);
    let key = proof_key();
    let jkt = key.thumbprint().expect("thumbprint");
    let token = mint(
        &first.keys.load(),
        &tessera_core::MintRequest {
            subject: "u-1",
            session: Uuid::nil(),
            epoch: 1,
            jkt: Some(&jkt),
            claims: &Claims {
                name: "reader".to_owned(),
            },
            ttl: Duration::minutes(30),
        },
        OffsetDateTime::now_utc(),
    )
    .await
    .expect("mint")
    .expose_secret()
    .to_owned();
    let nonce = first.dpop.nonces.issue(&jkt, OffsetDateTime::now_utc());
    let proof = key
        .sign(
            "POST",
            &format!("{ORIGIN}/v1/me"),
            Some(&token),
            Some(&nonce),
            OffsetDateTime::now_utc(),
        )
        .expect("sign");
    let post = || {
        Request::post(format!("{ORIGIN}/v1/me"))
            .header("authorization", format!("DPoP {token}"))
            .header("dpop", proof.clone())
            .body(())
            .expect("request")
    };
    let seen = |authenticator: &Arc<Authenticator<Guard>>| {
        AuthLayer::<Claims, Guard>::new(Arc::clone(authenticator)).layer(service_fn(echo))
    };
    let once = seen(&first).oneshot(post()).await.expect("response");
    assert_eq!(once.body(), "reader");
    let replayed = seen(&second).oneshot(post()).await.expect("response");
    assert_eq!(replayed.body(), "refused");
}

/// [`Claims`] one host format later.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct NextClaims {
    name: String,
}

impl tessera_core::VersionedClaims for NextClaims {
    const VERSION: u16 = 2;
}

/// A token in an older host format was once refused like a forged one, with the bare challenge
/// a client answers by signing out; it must ask for a refresh, like an expired token.
#[tokio::test]
async fn a_token_in_an_older_host_format_is_refused_with_the_refresh_challenge() {
    let authenticator = authenticator();
    let token = mint(
        &authenticator.keys.load(),
        &tessera_core::MintRequest {
            subject: "u-1",
            session: Uuid::nil(),
            epoch: 1,
            jkt: None,
            claims: &Claims {
                name: "reader".to_owned(),
            },
            ttl: Duration::minutes(30),
        },
        OffsetDateTime::now_utc(),
    )
    .await
    .expect("mint")
    .expose_secret()
    .to_owned();
    let (parts, ()) = Request::get(format!("{ORIGIN}/v1/me"))
        .header("authorization", format!("Bearer {token}"))
        .body(())
        .expect("request")
        .into_parts();
    let outcome = authenticator
        .authenticate::<NextClaims>(&parts, OffsetDateTime::now_utc())
        .await;
    let Outcome::Refused(refusal) = outcome else {
        panic!("an outdated token is refused: {outcome:?}");
    };
    assert_eq!(refusal.challenge, tessera_tower::Challenge::InvalidToken);
}

fn fresh_keys() -> TokenKeys {
    TokenKeys::signing(
        TokenProfile {
            issuer: ORIGIN.to_owned(),
            audience: "tessera-test".to_owned(),
        },
        Arc::new(Ed25519Signer::from_pkcs8_der(&generate_signing_key()).expect("key")),
        Rotation::default(),
    )
    .expect("keys")
}

async fn bearer_token(keys: &TokenKeys) -> String {
    mint(
        keys,
        &tessera_core::MintRequest {
            subject: "u-1",
            session: Uuid::nil(),
            epoch: 1,
            jkt: None,
            claims: &Claims {
                name: "reader".to_owned(),
            },
            ttl: Duration::minutes(30),
        },
        OffsetDateTime::now_utc(),
    )
    .await
    .expect("mint")
    .expose_secret()
    .to_owned()
}

/// `Authorization: DPoP` without a proof asks for a proof (RFC 9449 §7.1), not a new sign-in:
/// the bare challenge would send a client that merely lost its header back to the login page.
#[tokio::test]
async fn a_dpop_token_without_its_proof_is_refused_as_an_invalid_proof() {
    let authenticator = authenticator();
    let token = bearer_token(&authenticator.keys.load()).await;
    let mut headers = http::HeaderMap::new();
    headers.insert(
        "authorization",
        format!("DPoP {token}").parse().expect("header"),
    );
    let outcome = authenticator
        .authenticate_at::<Claims>(&headers, "GET", "/v1/me", OffsetDateTime::now_utc())
        .await;
    let Outcome::Refused(refusal) = outcome else {
        panic!("a token without its proof is refused: {outcome:?}");
    };
    assert_eq!(refusal.challenge, Challenge::InvalidProof);
}

/// The gate verifies with the keys the session system holds now: a renewal through the shared
/// handle reaches it without a restart, and the replaced keys stop verifying.
#[tokio::test]
async fn a_renewed_key_reaches_the_authenticator_at_once() {
    let mut authenticator = authenticator();
    Arc::get_mut(&mut authenticator)
        .expect("sole owner")
        .require_binding = false;
    let before = bearer_token(&authenticator.keys.load()).await;
    let minting = authenticator.keys.clone();
    minting.replace(fresh_keys());
    let after = bearer_token(&minting.load()).await;
    let admit = |token: String| {
        let authenticator = Arc::clone(&authenticator);
        async move {
            let mut headers = http::HeaderMap::new();
            headers.insert(
                "authorization",
                format!("Bearer {token}").parse().expect("header"),
            );
            authenticator
                .authenticate_at::<Claims>(&headers, "GET", "/v1/me", OffsetDateTime::now_utc())
                .await
        }
    };
    assert!(matches!(admit(after).await, Outcome::Admitted(_)));
    assert!(matches!(admit(before).await, Outcome::Refused(_)));
}

/// A sign-in proof proves its key once across every instance sharing the guard, and a sign-in
/// without one is refused as an invalid proof.
#[tokio::test]
async fn a_sign_in_proof_proves_its_key_once() {
    let first = authenticator();
    let second = second_instance(&first);
    let key = proof_key();
    let jkt = key.thumbprint().expect("thumbprint");
    let now = OffsetDateTime::now_utc();
    let proof = key
        .sign(
            "POST",
            &format!("{ORIGIN}/v1/auth/login"),
            None,
            Some(&first.nonce(&jkt, now)),
            now,
        )
        .expect("sign");
    let mut headers = http::HeaderMap::new();
    headers.insert("dpop", proof.parse().expect("header"));
    assert_eq!(
        first
            .prove_key(&headers, "POST", "/v1/auth/login", now)
            .await
            .expect("proven"),
        jkt
    );
    assert!(matches!(
        second
            .prove_key(&headers, "POST", "/v1/auth/login", now)
            .await,
        Err(ProofRefused::Refused(_))
    ));
    let Err(ProofRefused::Refused(refusal)) = first
        .prove_key(&http::HeaderMap::new(), "POST", "/v1/auth/login", now)
        .await
    else {
        panic!("a sign-in without a proof is refused");
    };
    assert_eq!(refusal.challenge, Challenge::InvalidProof);
}
