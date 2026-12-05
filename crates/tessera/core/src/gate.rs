//! Admitting a request's access token: signature, proof of possession, then the revocation
//! cache. No storage: when the cache cannot vouch, the caller checks the database.

use crate::cache::{RevocationCache, Verdict};
use crate::dpop::{
    ClaimError, DpopConfig, DpopError, JtiWheel, ProofCheck, ReplayGuard, changes_state,
    check_proof, claim_shared, verify_proof,
};
use crate::token::{AccessClaims, Verified, VersionedClaims, verify};
use crate::token_keys::TokenKeys;
use serde::de::DeserializeOwned;
use time::{Duration, OffsetDateTime};

/// A presented access token and the request it came with.
///
/// The token is a borrowed `&str`, not a `secrecy` type: it is borrowed from a request header
/// the caller can neither own nor zeroize, so a wrapper would add an allocation and no
/// protection. `Debug` redacts it instead.
#[derive(Clone, Copy)]
pub struct Presented<'a> {
    /// The token.
    pub token: &'a str,
    /// Whether it came under the `DPoP` scheme (else `Bearer`).
    pub dpop: bool,
    /// The `DPoP` proof, if any.
    pub proof: Option<&'a str>,
    /// The request method.
    pub method: &'a str,
    /// The request path.
    pub path: &'a str,
}

impl std::fmt::Debug for Presented<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Presented")
            .field("token", &"<redacted>")
            .field("dpop", &self.dpop)
            .field("proof", &self.proof.map(|_| "<redacted>"))
            .field("method", &self.method)
            .field("path", &self.path)
            .finish()
    }
}

/// An admitted token.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Admitted<C> {
    /// Its claims.
    pub claims: AccessClaims<C>,
    /// The proof that came with a bound token; already claimed in the shared guard when the
    /// request changes state.
    pub proof: Option<crate::dpop::VerifiedProof>,
    /// The cache could not vouch for it: the caller must check the session and epoch against
    /// the database before acting, and refuse on a database failure.
    pub needs_database: bool,
}

/// Why a token was refused, in the terms the response reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Rejection {
    /// Not a token this deployment signed, or not presented as its binding requires.
    #[error("the access token is invalid")]
    Invalid,
    /// Genuine but stale (expired, or minted before its subject's epoch): refresh and retry.
    #[error("the access token is stale")]
    Stale,
    /// Genuine but in a format this release no longer reads: refresh and retry. Answered like
    /// [`Rejection::Stale`]; kept apart so the two can be told apart in logs.
    #[error("the access token is in an outdated format")]
    Outdated,
    /// Its session ended.
    #[error("the session ended")]
    SessionEnded,
    /// The proof was refused; [`DpopError::wants_nonce`] says whether a new nonce fixes it.
    #[error("the DPoP proof was refused")]
    Proof(DpopError),
}

/// Why a request was not admitted: its credentials were refused, or the shared replay guard
/// could not be asked.
#[derive(Debug, thiserror::Error)]
pub enum AdmitError<E> {
    /// The credentials were refused.
    #[error(transparent)]
    Rejected(#[from] Rejection),
    /// The guard failed; the request must be refused, not admitted unchecked.
    #[error("the shared DPoP replay guard could not be asked")]
    Unavailable(#[source] E),
}

impl<E> From<ClaimError<E>> for AdmitError<E> {
    fn from(error: ClaimError<E>) -> Self {
        match error {
            ClaimError::Proof(error) => Self::Rejected(Rejection::Proof(error)),
            ClaimError::Unavailable(error) => Self::Unavailable(error),
        }
    }
}

/// What admitting a token needs.
pub struct Gate<'a> {
    /// The token keys.
    pub keys: &'a TokenKeys,
    /// This instance's cache.
    pub cache: &'a RevocationCache,
    /// `DPoP` verification.
    pub dpop: &'a DpopConfig,
    /// This instance's proof memory.
    pub wheel: &'a JtiWheel,
    /// Clock skew tolerated on `exp`.
    pub leeway: Duration,
    /// Whether every token must be bound (`DPoP` required, after the rollout window).
    pub require_binding: bool,
}

impl Gate<'_> {
    /// Admits `presented` at `now`. The proof of a request that [`changes_state`] is also
    /// claimed in `guard`, which every instance shares: this instance's wheel alone would let
    /// the same proof through on another instance.
    ///
    /// # Errors
    /// [`AdmitError::Rejected`] with the first [`Rejection`] that applies: the token, the proof,
    /// the cache, then the shared claim. [`AdmitError::Unavailable`] when `guard` fails.
    pub async fn admit<C: DeserializeOwned + VersionedClaims, G: ReplayGuard>(
        &self,
        presented: &Presented<'_>,
        guard: &G,
        now: OffsetDateTime,
    ) -> Result<Admitted<C>, AdmitError<G::Error>> {
        let admitted = self.verify_request::<C>(presented, now)?;
        if let Some(proof) = &admitted.proof
            && changes_state(presented.method)
        {
            claim_shared(proof, self.dpop, guard, now).await?;
        }
        Ok(admitted)
    }

    /// Everything [`Gate::admit`] checks but the shared claim.
    fn verify_request<C: DeserializeOwned + VersionedClaims>(
        &self,
        presented: &Presented<'_>,
        now: OffsetDateTime,
    ) -> Result<Admitted<C>, Rejection> {
        let claims = match verify::<C>(self.keys, presented.token, self.leeway, now) {
            Ok(Verified::Current(claims)) => claims,
            Ok(Verified::Stale(_)) => return Err(Rejection::Stale),
            Ok(Verified::Outdated(_)) => return Err(Rejection::Outdated),
            Err(_) => return Err(Rejection::Invalid),
        };
        let mut verified = None;
        match (claims.cnf.as_ref(), presented.dpop) {
            (Some(cnf), true) => {
                let proof = presented
                    .proof
                    .ok_or(Rejection::Proof(DpopError::Malformed))?;
                let check = ProofCheck {
                    method: presented.method,
                    path: presented.path,
                    access_token: Some(presented.token),
                    bound_jkt: Some(&cnf.jkt),
                };
                // A write is remembered only by the shared claim in `admit`: had the wheel seen it
                // first, a client resending it after a `503` from the guard would be told its
                // proof was replayed.
                let result = if changes_state(presented.method) {
                    check_proof(proof, &check, self.dpop, now)
                } else {
                    verify_proof(proof, &check, self.dpop, self.wheel, now)
                };
                verified = Some(result.map_err(Rejection::Proof)?);
            }
            (None, false) if !self.require_binding => {}
            // A bound token presented as a bearer token is exactly what a thief without the key
            // would send; an unbound one under the `DPoP` scheme, or once binding is required,
            // is presented wrong either way.
            _ => return Err(Rejection::Invalid),
        }
        let needs_database = match self.cache.verdict(&claims.sub, claims.sid, claims.uep, now) {
            Verdict::Current => false,
            Verdict::Degraded => true,
            Verdict::Stale => return Err(Rejection::Stale),
            Verdict::SessionEnded => return Err(Rejection::SessionEnded),
        };
        Ok(Admitted {
            claims,
            proof: verified,
            needs_database,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cache::Event;
    use crate::dpop::Nonces;
    use crate::dpop::test_keys::{Down, TestGuard, key_a, key_b};
    use crate::policy::Policy;
    use crate::token::mint;
    use secrecy::{ExposeSecret as _, SecretSlice};
    use serde::{Deserialize, Serialize};
    use url::Url;
    use uuid::Uuid;

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
    struct Claims {
        name: String,
    }

    impl VersionedClaims for Claims {
        const VERSION: u16 = 1;
    }

    /// The same claims one host format later.
    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
    struct NextClaims {
        name: String,
    }

    impl VersionedClaims for NextClaims {
        const VERSION: u16 = 2;
    }

    fn now() -> OffsetDateTime {
        OffsetDateTime::from_unix_timestamp(1_800_000_000).expect("timestamp")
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

    struct World {
        keys: TokenKeys,
        cache: RevocationCache,
        dpop: DpopConfig,
        wheel: JtiWheel,
    }

    impl World {
        fn new() -> Self {
            let cache = RevocationCache::new(policy(), now());
            cache.load(Vec::new(), now());
            Self {
                keys: crate::token_keys::tests::keys_from_seed(7),
                cache,
                dpop: DpopConfig {
                    origin: Url::parse("https://reader.example").expect("origin"),
                    iat_window: Duration::seconds(300),
                    nonces: Nonces::new(
                        Duration::seconds(120),
                        crate::NonceKeys::new(
                            SecretSlice::from(b"nonce-key-0123456789abcdefghijkl".to_vec()),
                            None,
                        )
                        .expect("keys"),
                    ),
                },
                wheel: JtiWheel::new(100),
            }
        }

        fn gate(&self, require_binding: bool) -> Gate<'_> {
            Gate {
                keys: &self.keys,
                cache: &self.cache,
                dpop: &self.dpop,
                wheel: &self.wheel,
                leeway: Duration::seconds(30),
                require_binding,
            }
        }

        fn token(&self, session: Uuid, jkt: Option<&str>) -> String {
            let claims = Claims {
                name: "reader".to_owned(),
            };
            crate::test_executor::block_on(mint(
                &self.keys,
                &crate::MintRequest {
                    subject: "u-1",
                    session,
                    epoch: 1,
                    jkt,
                    claims: &claims,
                    ttl: Duration::minutes(30),
                },
                now(),
            ))
            .expect("mint")
            .expose_secret()
            .to_owned()
        }

        fn proof(&self, key: &crate::dpop::ProofKey, token: &str) -> String {
            self.proof_for(key, token, "GET")
        }

        fn proof_for(&self, key: &crate::dpop::ProofKey, token: &str, method: &str) -> String {
            let jkt = key.thumbprint().expect("thumbprint");
            let nonce = self.dpop.nonces.issue(&jkt, now());
            key.sign(
                method,
                "https://reader.example/v1/me",
                Some(token),
                Some(&nonce),
                now(),
            )
            .expect("sign")
        }
    }

    fn presented<'a>(token: &'a str, dpop: bool, proof: Option<&'a str>) -> Presented<'a> {
        Presented {
            token,
            dpop,
            proof,
            method: "GET",
            path: "/v1/me",
        }
    }

    fn admit(
        world: &World,
        presented: &Presented<'_>,
        guard: &TestGuard,
    ) -> Result<Admitted<Claims>, AdmitError<Down>> {
        crate::test_executor::block_on(world.gate(true).admit::<Claims, _>(presented, guard, now()))
    }

    /// Before the claim moved into the gate, each host had to remember to make it: a POST proof
    /// one instance admitted was admitted again by a second instance, whose wheel had never
    /// seen it.
    #[test]
    fn a_state_changing_proof_is_admitted_on_one_instance_only() {
        let (first, second) = (World::new(), World::new());
        let guard = TestGuard::default();
        let key = key_a();
        let token = first.token(Uuid::nil(), Some(&key.thumbprint().expect("thumbprint")));
        let proof = first.proof_for(&key, &token, "POST");
        let request = Presented {
            method: "POST",
            ..presented(&token, true, Some(&proof))
        };
        assert!(admit(&first, &request, &guard).is_ok());
        assert!(matches!(
            admit(&second, &request, &guard),
            Err(AdmitError::Rejected(Rejection::Proof(DpopError::Replayed)))
        ));
    }

    /// Reads need no shared state: a GET never asks the guard, so it is admitted while the guard
    /// is down, and a POST is then refused rather than admitted unchecked.
    #[test]
    fn only_state_changing_requests_ask_the_guard() {
        let world = World::new();
        let down = TestGuard {
            down: true,
            ..TestGuard::default()
        };
        let key = key_a();
        let token = world.token(Uuid::nil(), Some(&key.thumbprint().expect("thumbprint")));
        let read = world.proof(&key, &token);
        assert!(admit(&world, &presented(&token, true, Some(&read)), &down).is_ok());
        let write = world.proof_for(&key, &token, "DELETE");
        let request = Presented {
            method: "DELETE",
            ..presented(&token, true, Some(&write))
        };
        assert!(matches!(
            admit(&world, &request, &down),
            Err(AdmitError::Unavailable(Down))
        ));
    }

    /// A write the guard could not claim used to be remembered by the wheel already, so the
    /// client's resend after the `503` was refused as a replay.
    #[test]
    fn a_write_refused_while_the_guard_is_down_can_be_resent() {
        let world = World::new();
        let key = key_a();
        let token = world.token(Uuid::nil(), Some(&key.thumbprint().expect("thumbprint")));
        let proof = world.proof_for(&key, &token, "POST");
        let request = Presented {
            method: "POST",
            ..presented(&token, true, Some(&proof))
        };
        let down = TestGuard {
            down: true,
            ..TestGuard::default()
        };
        assert!(matches!(
            admit(&world, &request, &down),
            Err(AdmitError::Unavailable(Down))
        ));
        assert!(admit(&world, &request, &TestGuard::default()).is_ok());
    }

    /// A write whose proof fails its binding must not be claimed, or the correctly bound retry
    /// would be refused as a replay.
    #[test]
    fn a_misbound_write_is_not_claimed() {
        let world = World::new();
        let key = key_a();
        let token = world.token(Uuid::nil(), Some(&key.thumbprint().expect("thumbprint")));
        let thief = world.proof_for(&key_b(), &token, "POST");
        let guard = TestGuard::default();
        let request = Presented {
            method: "POST",
            ..presented(&token, true, Some(&thief))
        };
        assert!(matches!(
            admit(&world, &request, &guard),
            Err(AdmitError::Rejected(Rejection::Proof(
                DpopError::KeyBinding
            )))
        ));
        assert!(guard.claimed.lock().expect("lock").is_empty());
    }

    #[test]
    fn a_bound_token_with_its_proof_is_admitted_without_the_database() {
        let world = World::new();
        let key = key_a();
        let token = world.token(Uuid::nil(), Some(&key.thumbprint().expect("thumbprint")));
        let proof = world.proof(&key, &token);
        let admitted = world
            .gate(true)
            .verify_request::<Claims>(&presented(&token, true, Some(&proof)), now())
            .expect("admitted");
        assert!(!admitted.needs_database);
        assert_eq!(admitted.claims.host.name, "reader");
        // What a state-changing handler claims in the shared guard.
        let verified = admitted.proof.expect("the proof's identifiers come back");
        assert_eq!(verified.jkt, key.thumbprint().expect("thumbprint"));
        assert_ne!(verified.jti.len(), 0);
    }

    /// A stolen bound token is useless without its key: as a bearer token, or with a proof from
    /// the thief's own key.
    #[test]
    fn a_stolen_bound_token_is_refused_without_its_key() {
        let world = World::new();
        let key = key_a();
        let token = world.token(Uuid::nil(), Some(&key.thumbprint().expect("thumbprint")));
        assert_eq!(
            world
                .gate(false)
                .verify_request::<Claims>(&presented(&token, false, None), now()),
            Err(Rejection::Invalid)
        );
        let thief = world.proof(&key_b(), &token);
        assert_eq!(
            world
                .gate(false)
                .verify_request::<Claims>(&presented(&token, true, Some(&thief)), now()),
            Err(Rejection::Proof(DpopError::KeyBinding))
        );
    }

    #[test]
    fn an_unbound_token_passes_only_while_binding_is_optional() {
        let world = World::new();
        let token = world.token(Uuid::nil(), None);
        assert!(
            world
                .gate(false)
                .verify_request::<Claims>(&presented(&token, false, None), now())
                .is_ok()
        );
        assert_eq!(
            world
                .gate(true)
                .verify_request::<Claims>(&presented(&token, false, None), now()),
            Err(Rejection::Invalid)
        );
    }

    #[test]
    fn the_cache_ends_sessions_and_stales_epochs_and_a_degraded_cache_defers() {
        let world = World::new();
        let session = Uuid::now_v7();
        let token = world.token(session, None);
        world
            .cache
            .apply(&Event::SessionEnded { session, at: now() }, now());
        assert_eq!(
            world
                .gate(false)
                .verify_request::<Claims>(&presented(&token, false, None), now()),
            Err(Rejection::SessionEnded)
        );

        let other = world.token(Uuid::nil(), None);
        world.cache.apply(
            &Event::Epoch {
                subject: "u-1".to_owned(),
                epoch: 2,
                at: now(),
            },
            now(),
        );
        assert_eq!(
            world
                .gate(false)
                .verify_request::<Claims>(&presented(&other, false, None), now()),
            Err(Rejection::Stale)
        );

        let degraded = World::new();
        degraded.cache.mark_degraded(now());
        let token = degraded.token(Uuid::nil(), None);
        let admitted = degraded
            .gate(false)
            .verify_request::<Claims>(&presented(&token, false, None), now())
            .expect("admitted pending the database");
        assert!(admitted.needs_database);
    }

    #[test]
    fn debug_output_never_contains_the_token_or_proof() {
        let shown = format!(
            "{:?}",
            presented("secret.token.value", true, Some("secret-proof"))
        );
        assert!(!shown.contains("secret"));
    }

    #[test]
    fn an_expired_or_forged_token_is_stale_or_invalid() {
        let world = World::new();
        let token = world.token(Uuid::nil(), None);
        let later = now() + Duration::hours(1);
        assert_eq!(
            world
                .gate(false)
                .verify_request::<Claims>(&presented(&token, false, None), later),
            Err(Rejection::Stale)
        );
        assert_eq!(
            world
                .gate(false)
                .verify_request::<Claims>(&presented("forged.token.here", false, None), now()),
            Err(Rejection::Invalid)
        );
    }

    /// A token in an older host format must be told to refresh, not signed out, and before its
    /// binding is judged: the proof rules belong to a format this release no longer reads.
    #[test]
    fn a_token_in_an_older_host_format_is_outdated_before_its_binding_is_checked() {
        let world = World::new();
        let token = world.token(Uuid::nil(), None);
        assert_eq!(
            world
                .gate(true)
                .verify_request::<NextClaims>(&presented(&token, false, None), now()),
            Err(Rejection::Outdated)
        );
    }
}
