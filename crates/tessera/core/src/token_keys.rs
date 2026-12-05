//! The access-token keys: a signer, the public keys that verify, and the issuer and audience
//! every token names.
//!
//! Asymmetric so that verifying a token never needs the means to mint one: a service that only
//! checks tokens holds public keys alone, and a leak from it forges nothing. The signer is a
//! trait, so a host can keep its private key in a KMS or HSM; [`Ed25519Signer`] is built in.

use base64::Engine as _;
use ed25519_dalek::Signer as _;
use jsonwebtoken::jwk::{AlgorithmParameters, EllipticCurve, Jwk, ThumbprintHash};
use jsonwebtoken::{Algorithm, DecodingKey};
use rand::Rng as _;
use secrecy::zeroize::Zeroize as _;
use secrecy::{ExposeSecret as _, SecretSlice, SecretString};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

/// The DER prefix of an RFC 8410 PKCS#8 Ed25519 private key; the 32-byte seed follows it.
const PKCS8_ED25519_PREFIX: [u8; 16] = [
    0x30, 0x2e, 0x02, 0x01, 0x00, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x04, 0x22, 0x04, 0x20,
];

/// Token keys shared by the session system that mints and every gate that verifies, so a key
/// renewal replaces them in one place. Clones share the same keys.
#[derive(Clone)]
pub struct SharedKeys(Arc<arc_swap::ArcSwap<TokenKeys>>);

impl SharedKeys {
    /// Shared keys starting as `keys`.
    #[must_use]
    pub fn new(keys: TokenKeys) -> Self {
        Self(Arc::new(arc_swap::ArcSwap::from_pointee(keys)))
    }

    /// The keys now: one snapshot, so a renewal mid-check cannot split it.
    #[must_use]
    pub fn load(&self) -> Arc<TokenKeys> {
        self.0.load_full()
    }

    /// Replaces the keys for every holder.
    pub fn replace(&self, keys: TokenKeys) {
        self.0.store(Arc::new(keys));
    }
}

impl std::fmt::Debug for SharedKeys {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SharedKeys(..)")
    }
}

/// Why a token key could not be loaded.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum TokenKeyError {
    /// The private key is not an RFC 8410 PKCS#8 Ed25519 key.
    #[error("the token signing key is not a PKCS#8 Ed25519 private key")]
    PrivateKey,
    /// A public key is not a JWK for an algorithm tessera verifies, or is not a valid,
    /// non-weak point on its curve.
    #[error("a token verifying key is not a usable Ed25519 or P-256 JWK")]
    PublicKey,
    /// Two of the keys are the same, which would make a rotation step a no-op.
    #[error("a token key appears twice")]
    Repeated,
    /// The issuer or audience is blank: a token naming nobody would be accepted by anybody.
    #[error("the token issuer and audience must not be blank")]
    Profile,
}

/// Why a signer could not sign.
#[derive(Debug, thiserror::Error)]
#[error("the token signer failed")]
pub struct SignError(#[source] pub Box<dyn std::error::Error + Send + Sync>);

/// An algorithm tokens may be signed with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SigningAlgorithm {
    /// Ed25519 (RFC 8037), the built-in signer's.
    EdDSA,
    /// ECDSA over P-256 with SHA-256, for signers in a KMS or HSM that offers no Ed25519.
    ES256,
}

impl SigningAlgorithm {
    /// The JOSE name, as the token header carries it.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::EdDSA => "EdDSA",
            Self::ES256 => "ES256",
        }
    }

    fn jose(self) -> Algorithm {
        match self {
            Self::EdDSA => Algorithm::EdDSA,
            Self::ES256 => Algorithm::ES256,
        }
    }
}

/// A public key that verifies tokens: parsed from a JWK, validated, named by its RFC 7638
/// thumbprint.
#[derive(Clone)]
pub struct PublicKey {
    algorithm: SigningAlgorithm,
    kid: String,
    jwk: serde_json::Value,
    decoding: DecodingKey,
}

impl std::fmt::Debug for PublicKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PublicKey")
            .field("algorithm", &self.algorithm)
            .field("kid", &self.kid)
            .finish_non_exhaustive()
    }
}

impl PublicKey {
    /// Parses a public JWK: `OKP`/`Ed25519` or `EC`/`P-256`.
    ///
    /// An Ed25519 key must be a valid, non-weak curve point: a small-order key lets anyone forge
    /// a signature that verifies under it. A P-256 point is checked when it first verifies.
    ///
    /// # Errors
    /// [`TokenKeyError::PublicKey`] for anything else.
    pub fn from_jwk(jwk: &str) -> Result<Self, TokenKeyError> {
        let parsed: Jwk = serde_json::from_str(jwk).map_err(|_| TokenKeyError::PublicKey)?;
        let (algorithm, canonical) = match &parsed.algorithm {
            AlgorithmParameters::OctetKeyPair(p) if p.curve == EllipticCurve::Ed25519 => {
                ed25519_point(&p.x)?;
                (
                    SigningAlgorithm::EdDSA,
                    serde_json::json!({ "kty": "OKP", "crv": "Ed25519", "x": p.x }),
                )
            }
            AlgorithmParameters::EllipticCurve(p) if p.curve == EllipticCurve::P256 => (
                SigningAlgorithm::ES256,
                serde_json::json!({ "kty": "EC", "crv": "P-256", "x": p.x, "y": p.y }),
            ),
            _ => return Err(TokenKeyError::PublicKey),
        };
        let kid = parsed
            .thumbprint(ThumbprintHash::SHA256)
            .map_err(|_| TokenKeyError::PublicKey)?;
        let decoding = DecodingKey::from_jwk(&parsed).map_err(|_| TokenKeyError::PublicKey)?;
        Ok(Self {
            algorithm,
            kid,
            jwk: canonical,
            decoding,
        })
    }

    /// The algorithm tokens under this key are signed with.
    #[must_use]
    pub fn algorithm(&self) -> SigningAlgorithm {
        self.algorithm
    }

    /// The key's id: its RFC 7638 SHA-256 thumbprint.
    #[must_use]
    pub fn kid(&self) -> &str {
        &self.kid
    }

    /// The public JWK, as [`PublicKey::from_jwk`] reads it back.
    #[must_use]
    pub fn jwk(&self) -> String {
        self.jwk.to_string()
    }
}

/// Signs tokens. Implemented by [`Ed25519Signer`]; a host may implement it over a KMS or HSM.
pub trait TokenSigner: Send + Sync {
    /// The public half of the signing key.
    fn public_key(&self) -> &PublicKey;

    /// Signs `message` (the JWS signing input) with the key's algorithm, returning the raw
    /// signature: 64 bytes for both `EdDSA` and `ES256` (`r ‖ s`, RFC 7518 §3.4).
    fn sign<'a>(
        &'a self,
        message: &'a [u8],
    ) -> Pin<Box<dyn Future<Output = Result<Vec<u8>, SignError>> + Send + 'a>>;
}

/// The built-in signer: an Ed25519 key held in memory, zeroized on drop.
pub struct Ed25519Signer {
    key: ed25519_dalek::SigningKey,
    public: PublicKey,
}

impl std::fmt::Debug for Ed25519Signer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Ed25519Signer")
            .field("public", &self.public)
            .finish_non_exhaustive()
    }
}

impl Ed25519Signer {
    /// Loads an RFC 8410 PKCS#8 DER private key.
    ///
    /// # Errors
    /// [`TokenKeyError::PrivateKey`] for anything else.
    pub fn from_pkcs8_der(private: &SecretSlice<u8>) -> Result<Self, TokenKeyError> {
        let der = private.expose_secret();
        let seed = der
            .strip_prefix(&PKCS8_ED25519_PREFIX[..])
            .and_then(|seed| <&[u8; 32]>::try_from(seed).ok())
            .ok_or(TokenKeyError::PrivateKey)?;
        let key = ed25519_dalek::SigningKey::from_bytes(seed);
        let x =
            base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(key.verifying_key().as_bytes());
        let public = PublicKey::from_jwk(
            &serde_json::json!({ "kty": "OKP", "crv": "Ed25519", "x": x }).to_string(),
        )
        .map_err(|_| TokenKeyError::PrivateKey)?;
        Ok(Self { key, public })
    }
}

impl Ed25519Signer {
    /// Loads a PEM `PRIVATE KEY` block holding an RFC 8410 PKCS#8 Ed25519 key: what
    /// `openssl genpkey -algorithm ed25519` writes, and what cert-manager writes to `tls.key`
    /// with `privateKey: {algorithm: Ed25519, encoding: PKCS8}`.
    ///
    /// # Errors
    /// [`TokenKeyError::PrivateKey`] for anything else, an encrypted key included.
    pub fn from_pkcs8_pem(pem: &SecretString) -> Result<Self, TokenKeyError> {
        let text = pem.expose_secret();
        let (begin, end) = pem_armour(PEM_LABEL);
        let body = text
            .split_once(begin.as_str())
            .and_then(|(_, rest)| rest.split_once(end.as_str()))
            .map(|(body, _)| body)
            .ok_or(TokenKeyError::PrivateKey)?;
        let base64: String = body.chars().filter(|c| !c.is_ascii_whitespace()).collect();
        let der = base64::engine::general_purpose::STANDARD
            .decode(base64)
            .map(SecretSlice::from)
            .map_err(|_| TokenKeyError::PrivateKey)?;
        Self::from_pkcs8_der(&der)
    }
}

impl TokenSigner for Ed25519Signer {
    fn public_key(&self) -> &PublicKey {
        &self.public
    }

    fn sign<'a>(
        &'a self,
        message: &'a [u8],
    ) -> Pin<Box<dyn Future<Output = Result<Vec<u8>, SignError>> + Send + 'a>> {
        let signature = self.key.sign(message).to_bytes().to_vec();
        Box::pin(std::future::ready(Ok(signature)))
    }
}

/// Who issues tokens and whom they are for.
///
/// Minted into every token and required on every one: a token from another deployment, or meant
/// for another service, is refused even where the keys happen to match.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TokenProfile {
    /// The `iss` claim: the issuing deployment, by its public origin.
    pub issuer: String,
    /// The `aud` claim: the service the tokens are for.
    pub audience: String,
}

/// The verify-only keys around the current one during a rotation.
#[derive(Debug, Clone, Default)]
pub struct Rotation {
    /// The key the current one replaced: still verifies until its last token expires.
    pub previous: Option<PublicKey>,
    /// The key that will replace the current one: verifies already, so every instance accepts
    /// its tokens before any instance signs with it.
    pub next: Option<PublicKey>,
}

/// The keys that sign and verify access tokens, and the profile they carry.
///
/// Rotation in three deploys, none of which signs anyone out: **stage** (every instance gets
/// the new public key as `next`), **promote** (instances sign with the new key and keep the old
/// public key as `previous`), **retire** (drop `previous` once its last token has expired). A
/// token names its key by `kid`, and only a key held here is ever used to verify; nothing in a
/// token can point verification anywhere else.
pub struct TokenKeys {
    profile: TokenProfile,
    signer: Option<Arc<dyn TokenSigner>>,
    /// The current key first.
    verifiers: Vec<PublicKey>,
}

impl std::fmt::Debug for TokenKeys {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TokenKeys")
            .field("profile", &self.profile)
            .field("signs", &self.signer.is_some())
            .field("verifiers", &self.verifiers)
            .finish()
    }
}

impl TokenKeys {
    /// Keys that sign with `signer` and verify its tokens and the `rotation`'s.
    ///
    /// # Errors
    /// [`TokenKeyError`] for a blank profile or a key repeated across the rotation.
    pub fn signing(
        profile: TokenProfile,
        signer: Arc<dyn TokenSigner>,
        rotation: Rotation,
    ) -> Result<Self, TokenKeyError> {
        let current = signer.public_key().clone();
        Self::assemble(profile, Some(signer), current, rotation)
    }

    /// Keys that only verify, with `current` and the `rotation`'s keys.
    ///
    /// # Errors
    /// [`TokenKeyError`] for a blank profile or a key repeated across the rotation.
    pub fn verifying(
        profile: TokenProfile,
        current: PublicKey,
        rotation: Rotation,
    ) -> Result<Self, TokenKeyError> {
        Self::assemble(profile, None, current, rotation)
    }

    fn assemble(
        profile: TokenProfile,
        signer: Option<Arc<dyn TokenSigner>>,
        current: PublicKey,
        rotation: Rotation,
    ) -> Result<Self, TokenKeyError> {
        if profile.issuer.trim().is_empty() || profile.audience.trim().is_empty() {
            return Err(TokenKeyError::Profile);
        }
        let mut verifiers = vec![current];
        for key in [rotation.previous, rotation.next].into_iter().flatten() {
            if verifiers.iter().any(|held| held.kid == key.kid) {
                return Err(TokenKeyError::Repeated);
            }
            verifiers.push(key);
        }
        Ok(Self {
            profile,
            signer,
            verifiers,
        })
    }

    /// The issuer and audience.
    #[must_use]
    pub fn profile(&self) -> &TokenProfile {
        &self.profile
    }

    /// The current public key: what a verifying service, or the next rotation, is configured
    /// with.
    #[must_use]
    pub fn current(&self) -> &PublicKey {
        &self.verifiers[0]
    }

    /// The verifying keys as a JWK Set (RFC 7517 §5), current first.
    #[must_use]
    pub fn jwks(&self) -> serde_json::Value {
        let keys: Vec<serde_json::Value> = self
            .verifiers
            .iter()
            .map(|key| {
                let mut jwk = key.jwk.clone();
                if let Some(object) = jwk.as_object_mut() {
                    object.insert("alg".to_owned(), key.algorithm.name().into());
                    object.insert("use".to_owned(), "sig".into());
                    object.insert("kid".to_owned(), key.kid.clone().into());
                }
                jwk
            })
            .collect();
        serde_json::json!({ "keys": keys })
    }

    /// The signer new tokens are minted with; `None` on verify-only keys.
    pub(crate) fn signer(&self) -> Option<&dyn TokenSigner> {
        self.signer.as_deref()
    }

    /// The verifying key for `kid` and its algorithm, if held.
    pub(crate) fn verifier(&self, kid: &str) -> Option<(&DecodingKey, Algorithm)> {
        self.verifiers
            .iter()
            .find(|key| key.kid == kid)
            .map(|key| (&key.decoding, key.algorithm.jose()))
    }
}

/// The PEM label of an unencrypted PKCS#8 private key (RFC 7468 §10).
const PEM_LABEL: &str = "PRIVATE KEY";

/// The begin and end lines of a PEM block labelled `label`, built rather than written out so the
/// source holds no armour a secret scanner reads as a committed key.
fn pem_armour(label: &str) -> (String, String) {
    (
        format!("-----BEGIN {label}-----"),
        format!("-----END {label}-----"),
    )
}

/// A fresh random Ed25519 private key, as PKCS#8 DER.
#[must_use]
pub fn generate_signing_key() -> SecretSlice<u8> {
    let mut seed = [0_u8; 32];
    rand::rng().fill_bytes(&mut seed);
    let key = signing_key_from_seed(&seed);
    seed.zeroize();
    key
}

/// The PKCS#8 DER private key for `seed`.
fn signing_key_from_seed(seed: &[u8; 32]) -> SecretSlice<u8> {
    let mut der = Vec::with_capacity(PKCS8_ED25519_PREFIX.len() + seed.len());
    der.extend_from_slice(&PKCS8_ED25519_PREFIX);
    der.extend_from_slice(seed);
    SecretSlice::from(der)
}

/// Checks that `x` is a valid, non-weak Ed25519 public key.
fn ed25519_point(x: &str) -> Result<(), TokenKeyError> {
    let raw = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(x)
        .map_err(|_| TokenKeyError::PublicKey)?;
    let bytes = <[u8; 32]>::try_from(raw.as_slice()).map_err(|_| TokenKeyError::PublicKey)?;
    let key =
        ed25519_dalek::VerifyingKey::from_bytes(&bytes).map_err(|_| TokenKeyError::PublicKey)?;
    if key.is_weak() {
        return Err(TokenKeyError::PublicKey);
    }
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn profile() -> TokenProfile {
        TokenProfile {
            issuer: "https://reader.example".to_owned(),
            audience: "tessera-test".to_owned(),
        }
    }

    pub(crate) fn signer_from_seed(byte: u8) -> Arc<Ed25519Signer> {
        Arc::new(Ed25519Signer::from_pkcs8_der(&signing_key_from_seed(&[byte; 32])).expect("key"))
    }

    /// Signing keys from a fixed seed, so a test can make two distinct keys deliberately.
    pub(crate) fn keys_from_seed(byte: u8) -> TokenKeys {
        TokenKeys::signing(profile(), signer_from_seed(byte), Rotation::default()).expect("keys")
    }

    fn okp(x: &[u8]) -> String {
        let x = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(x);
        serde_json::json!({ "kty": "OKP", "crv": "Ed25519", "x": x }).to_string()
    }

    #[test]
    fn a_signing_key_exports_a_public_key_that_verifies_its_tokens() {
        let keys = keys_from_seed(1);
        let kid = keys.current().kid().to_owned();
        assert!(keys.verifier(&kid).is_some());
        let public = PublicKey::from_jwk(&keys.current().jwk()).expect("jwk round-trips");
        assert_eq!(public.kid(), kid);
        let verifying = TokenKeys::verifying(profile(), public, Rotation::default()).expect("keys");
        assert!(verifying.signer().is_none());
        assert_eq!(keys.jwks()["keys"][0]["kid"], kid.as_str());
        assert_eq!(keys.jwks()["keys"][0]["alg"], "EdDSA");
    }

    #[test]
    fn previous_and_next_keys_verify_but_never_sign() {
        let old = keys_from_seed(1).current().clone();
        let next = keys_from_seed(3).current().clone();
        let keys = TokenKeys::signing(
            profile(),
            signer_from_seed(2),
            Rotation {
                previous: Some(old.clone()),
                next: Some(next.clone()),
            },
        )
        .expect("keys");
        assert!(keys.verifier(old.kid()).is_some());
        assert!(keys.verifier(next.kid()).is_some());
        assert_ne!(keys.current().kid(), old.kid());
        assert_eq!(keys.jwks()["keys"].as_array().map(Vec::len), Some(3));
    }

    /// The review caught it: a public key was only checked for its length, so an invalid point
    /// started fine and failed every request, and a small-order key, under which anyone can
    /// forge a signature, was accepted.
    #[test]
    fn invalid_and_weak_ed25519_points_are_refused() {
        // The identity point, which has small order.
        let mut identity = [0_u8; 32];
        identity[0] = 1;
        // y = 2: (y² - 1) / (d·y² + 1) has no square root mod p.
        let mut off_curve = [0_u8; 32];
        off_curve[0] = 2;
        for bytes in [identity, off_curve] {
            assert_eq!(
                PublicKey::from_jwk(&okp(&bytes)).err(),
                Some(TokenKeyError::PublicKey)
            );
        }
        assert_eq!(
            PublicKey::from_jwk(&okp(&[1; 31])).err(),
            Some(TokenKeyError::PublicKey)
        );
    }

    #[test]
    fn unusable_keys_and_profiles_are_refused() {
        assert_eq!(
            Ed25519Signer::from_pkcs8_der(&SecretSlice::from(vec![0; 48])).err(),
            Some(TokenKeyError::PrivateKey)
        );
        assert_eq!(
            PublicKey::from_jwk(r#"{"kty":"oct","k":"c2VjcmV0"}"#).err(),
            Some(TokenKeyError::PublicKey)
        );
        let current = keys_from_seed(3).current().clone();
        assert_eq!(
            TokenKeys::signing(
                profile(),
                signer_from_seed(3),
                Rotation {
                    previous: Some(current.clone()),
                    next: None,
                },
            )
            .err(),
            Some(TokenKeyError::Repeated)
        );
        let blank = TokenProfile {
            issuer: " ".to_owned(),
            audience: "tessera-test".to_owned(),
        };
        assert_eq!(
            TokenKeys::verifying(blank, current, Rotation::default()).err(),
            Some(TokenKeyError::Profile)
        );
    }

    fn pem(label: &str, body: &str) -> SecretString {
        let (begin, end) = pem_armour(label);
        SecretString::from(format!(
            "{begin}
{body}
{end}
"
        ))
    }

    fn pem_of(der: &SecretSlice<u8>) -> SecretString {
        let body = base64::engine::general_purpose::STANDARD.encode(der.expose_secret());
        let lines: Vec<&str> = body
            .as_bytes()
            .chunks(64)
            .map(|line| std::str::from_utf8(line).unwrap_or_default())
            .collect();
        pem(
            PEM_LABEL,
            &lines.join(
                "
",
            ),
        )
    }

    /// The cert-manager path: `tls.key` is PEM, and the PEM and DER loaders must agree.
    #[test]
    fn a_pem_private_key_loads_as_the_same_key_as_its_der() {
        let der = generate_signing_key();
        let from_der = Ed25519Signer::from_pkcs8_der(&der).expect("der");
        let from_pem = Ed25519Signer::from_pkcs8_pem(&pem_of(&der)).expect("pem");
        assert_eq!(from_pem.public_key().kid(), from_der.public_key().kid());
        for (what, broken) in [
            ("no armour", SecretString::from("no armour at all")),
            ("not base64", pem(PEM_LABEL, "!!!")),
            ("encrypted", pem("ENCRYPTED PRIVATE KEY", "AAAA")),
        ] {
            assert_eq!(
                Ed25519Signer::from_pkcs8_pem(&broken).err(),
                Some(TokenKeyError::PrivateKey),
                "{what}"
            );
        }
    }

    #[test]
    fn generated_keys_are_distinct_and_load() {
        let a = Ed25519Signer::from_pkcs8_der(&generate_signing_key()).expect("key");
        let b = Ed25519Signer::from_pkcs8_der(&generate_signing_key()).expect("key");
        assert_ne!(a.public_key().kid(), b.public_key().kid());
    }

    /// Pins the field list, not redaction: the private key and the decoding key's raw bytes stay
    /// out of `Debug` because the hand-written impls leave them out.
    #[test]
    fn debug_output_names_no_key_material() {
        let keys = keys_from_seed(4);
        let shown = format!("{keys:?} {:?}", signer_from_seed(4));
        assert!(shown.contains("signs: true"));
        let x = keys.current().jwk["x"]
            .as_str()
            .unwrap_or_default()
            .to_owned();
        assert!(!x.is_empty() && !shown.contains(&x));
        assert!(!shown.contains("SecretOrDer") && !shown.contains("SigningKey"));
    }
}
