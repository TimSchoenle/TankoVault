//! `DPoP` proofs (RFC 9449): what one carries, and the server state a client must track to build
//! one the server accepts: the latest nonce and how far the device clock is from the server's.

use crate::http_date::parse_http_date;
use base64::Engine as _;
use serde::Serialize;
use sha2::{Digest as _, Sha256};
use std::fmt;
use std::future::Future;
use std::sync::{Mutex, MutexGuard, PoisonError};

const B64: base64::engine::GeneralPurpose = base64::engine::general_purpose::URL_SAFE_NO_PAD;

/// Why a proof key could not be created, stored, loaded or used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyError {
    /// The platform offers no usable crypto API or key store.
    Unsupported,
    /// Reading, writing or deleting the stored key failed.
    Storage,
    /// The stored key is unreadable or not a P-256 key.
    Malformed,
    /// The key refused to sign: it is gone or unusable, so the session bound to it is lost.
    Lost,
    /// No randomness was available.
    Random,
}

impl fmt::Display for KeyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Unsupported => "no usable crypto API or key store",
            Self::Storage => "the key store failed",
            Self::Malformed => "the stored key is malformed",
            Self::Lost => "the proof key is gone",
            Self::Random => "no randomness available",
        })
    }
}

impl std::error::Error for KeyError {}

/// The public half of a P-256 proof key, as JWK coordinates in canonical unpadded base64url.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublicJwk {
    x: String,
    y: String,
}

impl PublicJwk {
    /// From raw 32-byte affine coordinates.
    ///
    /// # Errors
    /// [`KeyError::Malformed`] unless both are 32 bytes.
    pub fn from_coordinates(x: &[u8], y: &[u8]) -> Result<Self, KeyError> {
        if x.len() != 32 || y.len() != 32 {
            return Err(KeyError::Malformed);
        }
        Ok(Self {
            x: B64.encode(x),
            y: B64.encode(y),
        })
    }

    /// From the `x` and `y` members of an exported JWK.
    ///
    /// # Errors
    /// [`KeyError::Malformed`] unless each is the one canonical spelling of 32 bytes: the server
    /// thumbprints coordinates as written, so a second spelling would be a second key to it.
    pub fn from_base64(x: &str, y: &str) -> Result<Self, KeyError> {
        let canonical = |c: &str| {
            B64.decode(c)
                .is_ok_and(|bytes| bytes.len() == 32 && B64.encode(&bytes) == c)
        };
        if !canonical(x) || !canonical(y) {
            return Err(KeyError::Malformed);
        }
        Ok(Self {
            x: x.to_owned(),
            y: y.to_owned(),
        })
    }

    /// The `x` coordinate, base64url.
    pub fn x(&self) -> &str {
        &self.x
    }

    /// The `y` coordinate, base64url.
    pub fn y(&self) -> &str {
        &self.y
    }

    /// The RFC 7638 SHA-256 thumbprint sessions are bound to.
    pub fn thumbprint(&self) -> String {
        let canonical = format!(
            r#"{{"crv":"P-256","kty":"EC","x":"{}","y":"{}"}}"#,
            self.x, self.y
        );
        B64.encode(Sha256::digest(canonical.as_bytes()))
    }
}

/// A P-256 key that signs proofs, wherever it is held.
pub trait ProofSigner {
    /// The public half, carried in every proof's header.
    fn public_jwk(&self) -> &PublicJwk;

    /// ES256 over `message`: the raw `r‖s` a JWS carries.
    fn sign(&self, message: &[u8]) -> impl Future<Output = Result<[u8; 64], KeyError>>;

    /// 128 random bits for a proof's `jti`.
    ///
    /// # Errors
    /// [`KeyError::Random`] when the platform has no randomness to give.
    fn random_id(&self) -> Result<[u8; 16], KeyError>;
}

/// Whether a token response's `token_type` says the token is bound to the proof key.
///
/// RFC 9449 §5: a client that proved a key and is answered `Bearer` got an unbound token, which
/// anyone who copies it can use. Refuse it instead of adopting it: nothing else tells a client
/// that the server dropped the binding. The scheme name is compared case-insensitively.
pub fn is_bound_token_type(token_type: &str) -> bool {
    token_type.eq_ignore_ascii_case("DPoP")
}

/// The `ath` a proof must carry for `access_token`: base64url of its SHA-256.
pub fn access_token_hash(access_token: &str) -> String {
    B64.encode(Sha256::digest(access_token.as_bytes()))
}

#[derive(Serialize)]
struct Header<'a> {
    typ: &'static str,
    alg: &'static str,
    jwk: Jwk<'a>,
}

#[derive(Serialize)]
struct Jwk<'a> {
    kty: &'static str,
    crv: &'static str,
    x: &'a str,
    y: &'a str,
}

#[derive(Serialize)]
struct Claims<'a> {
    jti: String,
    htm: &'a str,
    htu: &'a str,
    iat: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    ath: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    nonce: Option<String>,
}

/// What the server has said that the next proof depends on.
#[derive(Default)]
struct Observed {
    nonce: Option<String>,
    /// Server clock minus device clock, in seconds.
    offset_s: i64,
    /// The last token hashed, and its `ath`: every call with one token would otherwise rehash it.
    ath: Option<(String, String)>,
}

/// Builds proofs, tracking the nonce and clock offset the server reports.
#[derive(Default)]
pub struct ProofState {
    observed: Mutex<Observed>,
}

impl ProofState {
    /// No nonce yet and the device clock taken as right.
    pub fn new() -> Self {
        Self::default()
    }

    fn lock(&self) -> MutexGuard<'_, Observed> {
        // A panic while holding this left plain data behind, nothing half-written that matters.
        self.observed.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Records a response's `DPoP-Nonce` and `Date` header values, received at `local_now_s`.
    pub fn observe(&self, nonce: Option<&str>, date: Option<&str>, local_now_s: i64) {
        let mut observed = self.lock();
        if let Some(nonce) = nonce.map(str::trim).filter(|nonce| !nonce.is_empty()) {
            observed.nonce = Some(nonce.to_owned());
        }
        if let Some(server_s) = date.and_then(parse_http_date) {
            observed.offset_s = server_s - local_now_s;
        }
    }

    /// The nonce the next proof will carry.
    pub fn nonce(&self) -> Option<String> {
        self.lock().nonce.clone()
    }

    /// Server clock minus device clock, in seconds.
    pub fn offset_s(&self) -> i64 {
        self.lock().offset_s
    }

    /// Forgets the nonce and the cached `ath`, for a new key: nonces are bound to the old one.
    pub fn reset(&self) {
        let mut observed = self.lock();
        observed.nonce = None;
        observed.ath = None;
    }

    fn ath_for(&self, access_token: &str) -> String {
        let mut observed = self.lock();
        if let Some((token, ath)) = &observed.ath {
            if token == access_token {
                return ath.clone();
            }
        }
        let ath = access_token_hash(access_token);
        observed.ath = Some((access_token.to_owned(), ath.clone()));
        ath
    }

    /// A new proof for `method` on `htu`, bound to `access_token` when one is presented.
    ///
    /// Every call has a new `jti`, so a retry is never a replay of the attempt before it.
    ///
    /// # Errors
    /// Whatever `signer` reports: [`KeyError::Lost`] means the session bound to it is gone.
    pub async fn sign<S: ProofSigner>(
        &self,
        signer: &S,
        method: &str,
        htu: &str,
        access_token: Option<&str>,
        local_now_s: i64,
    ) -> Result<String, KeyError> {
        let jwk = signer.public_jwk();
        let header = Header {
            typ: "dpop+jwt",
            alg: "ES256",
            jwk: Jwk {
                kty: "EC",
                crv: "P-256",
                x: jwk.x(),
                y: jwk.y(),
            },
        };
        let claims = Claims {
            jti: B64.encode(signer.random_id()?),
            htm: method,
            htu,
            iat: local_now_s + self.offset_s(),
            ath: access_token.map(|token| self.ath_for(token)),
            nonce: self.nonce(),
        };
        let input = format!("{}.{}", encode_json(&header)?, encode_json(&claims)?);
        let signature = signer.sign(input.as_bytes()).await?;
        Ok(format!("{input}.{}", B64.encode(signature)))
    }
}

fn encode_json(value: &impl Serialize) -> Result<String, KeyError> {
    serde_json::to_vec(value)
        .map(|json| B64.encode(json))
        .map_err(|_| KeyError::Malformed)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::test_executor::block_on;
    use crate::{Classified, Keeper, RefreshOutcome, Refresher};
    use serde_json::Value;
    use std::cell::{Cell, RefCell};

    /// A `Bearer` answer to a proven sign-in is a downgrade, whatever its case.
    ///
    /// The bug this pins: the API once announced every token as `DPoP` from a literal, and the
    /// client never read the field, so neither side would have noticed a token minted unbound.
    #[test]
    fn only_dpop_counts_as_a_bound_token_type() {
        assert!(is_bound_token_type("DPoP"));
        assert!(is_bound_token_type("dpop"));
        assert!(!is_bound_token_type("Bearer"));
        assert!(!is_bound_token_type(""));
    }

    /// A signer with fixed coordinates whose "signature" is a counter, and whose ids count up.
    pub(crate) struct FakeSigner {
        jwk: PublicJwk,
        ids: Cell<u8>,
        lost: Cell<bool>,
    }

    impl FakeSigner {
        pub(crate) fn new() -> Self {
            Self {
                jwk: PublicJwk::from_coordinates(&[1; 32], &[2; 32]).expect("32 bytes each"),
                ids: Cell::new(0),
                lost: Cell::new(false),
            }
        }
    }

    impl ProofSigner for FakeSigner {
        fn public_jwk(&self) -> &PublicJwk {
            &self.jwk
        }

        fn sign(&self, _message: &[u8]) -> impl Future<Output = Result<[u8; 64], KeyError>> {
            std::future::ready(if self.lost.get() {
                Err(KeyError::Lost)
            } else {
                Ok([7; 64])
            })
        }

        fn random_id(&self) -> Result<[u8; 16], KeyError> {
            self.ids.set(self.ids.get() + 1);
            Ok([self.ids.get(); 16])
        }
    }

    fn segment(proof: &str, index: usize) -> Value {
        let part = proof.split('.').nth(index).expect("three segments");
        serde_json::from_slice(&B64.decode(part).expect("base64url")).expect("json")
    }

    fn claims(proof: &str) -> Value {
        segment(proof, 1)
    }

    fn proof(state: &ProofState, token: Option<&str>, now: i64) -> String {
        block_on(state.sign(
            &FakeSigner::new(),
            "GET",
            "https://reader.example/v1/me",
            token,
            now,
        ))
        .expect("signs")
    }

    #[test]
    fn a_proof_carries_the_rfc_9449_header_and_claims() {
        let state = ProofState::new();
        state.observe(Some("n-1"), None, 0);
        let proof = proof(&state, Some("token"), 1_000);
        assert_eq!(proof.split('.').count(), 3);

        let header = segment(&proof, 0);
        assert_eq!(header["typ"], "dpop+jwt");
        assert_eq!(header["alg"], "ES256");
        assert_eq!(header["jwk"]["kty"], "EC");
        assert_eq!(header["jwk"]["crv"], "P-256");
        assert!(header["jwk"].get("d").is_none(), "never a private member");

        let claims = claims(&proof);
        assert_eq!(claims["htm"], "GET");
        assert_eq!(claims["htu"], "https://reader.example/v1/me");
        assert_eq!(claims["iat"], 1_000);
        assert_eq!(claims["ath"], access_token_hash("token"));
        assert_eq!(claims["nonce"], "n-1");
        assert_eq!(
            B64.decode(claims["jti"].as_str().expect("jti"))
                .map(|b| b.len()),
            Ok(16)
        );
    }

    /// Sign-in and refresh present no access token, and an `ath` there is refused.
    #[test]
    fn a_proof_without_a_token_carries_no_ath() {
        let claims = claims(&proof(&ProofState::new(), None, 0));
        assert!(claims.get("ath").is_none());
        assert!(claims.get("nonce").is_none(), "no nonce observed yet");
    }

    /// The nonce handshake: the server refuses a proof without its current nonce and names it in
    /// `DPoP-Nonce`. A client that did not carry that value into the next proof would be refused
    /// again on the retry, and every request would fail until the page reloaded.
    #[test]
    fn a_nonce_from_a_challenge_is_carried_by_the_next_proof() {
        let state = ProofState::new();
        let first = proof(&state, Some("token"), 0);
        assert!(claims(&first).get("nonce").is_none());

        state.observe(Some("server-nonce"), None, 0);
        assert_eq!(
            claims(&proof(&state, Some("token"), 0))["nonce"],
            "server-nonce"
        );

        state.observe(None, None, 0);
        state.observe(Some("  "), None, 0);
        assert_eq!(
            state.nonce().as_deref(),
            Some("server-nonce"),
            "a response without a nonce keeps the last one"
        );
        state.observe(Some("rotated"), None, 0);
        assert_eq!(state.nonce().as_deref(), Some("rotated"));
    }

    /// The server accepts `iat` within 300 seconds of its own clock. A device clock off by more
    /// than that had every proof refused; `iat` now follows the server's `Date`.
    #[test]
    fn iat_follows_the_server_clock_not_the_device_clock() {
        let state = ProofState::new();
        let local = 784_111_777 - 900;
        state.observe(None, Some("Sun, 06 Nov 1994 08:49:37 GMT"), local);
        assert_eq!(state.offset_s(), 900);
        assert_eq!(
            claims(&proof(&state, None, local + 5))["iat"],
            784_111_777 + 5
        );

        state.observe(None, Some("not a date"), local);
        assert_eq!(state.offset_s(), 900, "an unreadable Date keeps the offset");
    }

    #[test]
    fn a_new_key_forgets_the_nonce_bound_to_the_old_one() {
        let state = ProofState::new();
        state.observe(Some("n"), None, 0);
        state.reset();
        assert_eq!(state.nonce(), None);
    }

    #[test]
    fn a_lost_key_is_reported_not_papered_over() {
        let signer = FakeSigner::new();
        signer.lost.set(true);
        let result =
            block_on(ProofState::new().sign(&signer, "GET", "https://r.example/", None, 0));
        assert_eq!(result, Err(KeyError::Lost));
    }

    #[test]
    fn coordinates_must_be_canonical_32_byte_values() {
        let jwk = PublicJwk::from_coordinates(&[1; 32], &[2; 32]).expect("valid");
        assert_eq!(PublicJwk::from_base64(jwk.x(), jwk.y()), Ok(jwk.clone()));
        assert_eq!(jwk.thumbprint().len(), 43);
        assert_eq!(
            PublicJwk::from_coordinates(&[1; 31], &[2; 32]),
            Err(KeyError::Malformed)
        );
        assert_eq!(
            PublicJwk::from_base64(&format!("{}=", jwk.x()), jwk.y()),
            Err(KeyError::Malformed)
        );
    }

    /// A token store whose refresh swaps in the next token from a list.
    struct Tokens {
        current: RefCell<String>,
        next: RefCell<Vec<String>>,
    }

    impl Refresher for Tokens {
        fn remaining_ms(&self) -> Option<f64> {
            Some(1_800_000.0)
        }

        fn refresh(&self) -> impl Future<Output = RefreshOutcome> {
            std::future::ready(match self.next.borrow_mut().pop() {
                Some(token) => {
                    *self.current.borrow_mut() = token;
                    RefreshOutcome::Fresh
                }
                None => RefreshOutcome::Transient,
            })
        }
    }

    /// The server refuses a `jti` it has seen and an `ath` for another token. A retry that
    /// reused the first attempt's proof was refused as a replay, and one that kept the old `ath`
    /// after the refresh was refused for the token it no longer carried. Each attempt signs anew.
    #[test]
    fn every_retry_attempt_carries_a_new_jti_and_the_current_ath() {
        let keeper = Keeper::new(
            Tokens {
                current: RefCell::new("old-token".to_owned()),
                next: RefCell::new(vec!["new-token".to_owned()]),
            },
            60_000.0,
        );
        let state = ProofState::new();
        let signer = FakeSigner::new();
        let sent = RefCell::new(Vec::new());
        let result: Result<(), u16> = block_on(keeper.call_with_retry(
            || {
                let token = keeper.refresher().current.borrow().clone();
                let proof = block_on(state.sign(
                    &signer,
                    "GET",
                    "https://r.example/v1/me",
                    Some(&token),
                    0,
                ))
                .expect("signs");
                sent.borrow_mut().push(claims(&proof));
                async { Err(401) }
            },
            |status| {
                if *status == 401 {
                    Classified::Unauthorized
                } else {
                    Classified::Other
                }
            },
        ));
        assert_eq!(result, Err(401));
        let sent = sent.into_inner();
        assert_eq!(sent.len(), 2);
        assert_ne!(sent[0]["jti"], sent[1]["jti"]);
        assert_eq!(sent[0]["ath"], access_token_hash("old-token"));
        assert_eq!(sent[1]["ath"], access_token_hash("new-token"));
    }
}
