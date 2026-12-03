//! Proof keys: thumbprints, the access-token hash, and a signer for tests and tooling.

use super::error::DpopError;
use base64::Engine as _;
use jsonwebtoken::jwk::{AlgorithmParameters, EllipticCurve, Jwk, ThumbprintHash};
use jsonwebtoken::{Algorithm, EncodingKey, Header, encode};
use rand::Rng as _;
use serde::Serialize;
use sha2::{Digest as _, Sha256};
use time::OffsetDateTime;

/// The RFC 7638 SHA-256 thumbprint of a public P-256 key, as tokens and sessions are bound to.
///
/// # Errors
/// [`DpopError::Key`] for anything but a canonically encoded public P-256 key: the thumbprint
/// hashes `x` and `y` as written, so a second spelling of one key would have a second thumbprint.
pub fn thumbprint(jwk: &Jwk) -> Result<String, DpopError> {
    let AlgorithmParameters::EllipticCurve(params) = &jwk.algorithm else {
        return Err(DpopError::Key);
    };
    if params.curve != EllipticCurve::P256
        || !canonical_coordinate(&params.x)
        || !canonical_coordinate(&params.y)
    {
        return Err(DpopError::Key);
    }
    jwk.thumbprint(ThumbprintHash::SHA256)
        .map_err(|_| DpopError::Key)
}

/// The thumbprint of the key a proof carries, read without verifying it: what a fresh nonce is
/// bound to when a proof is refused for lack of one. `None` for anything unreadable.
#[must_use]
pub fn proof_key_thumbprint(proof: &str) -> Option<String> {
    let header = jsonwebtoken::decode_header(proof).ok()?;
    thumbprint(&header.jwk?).ok()
}

/// Whether `coordinate` is a 32-byte value in unpadded base64url, written the one way it can be.
pub(super) fn canonical_coordinate(coordinate: &str) -> bool {
    let engine = base64::engine::general_purpose::URL_SAFE_NO_PAD;
    engine
        .decode(coordinate)
        .is_ok_and(|bytes| bytes.len() == 32 && engine.encode(&bytes) == coordinate)
}

/// The `ath` a proof must carry for `access_token`: base64url of its SHA-256.
#[must_use]
pub fn access_token_hash(access_token: &str) -> String {
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(Sha256::digest(access_token.as_bytes()))
}

/// A P-256 key that signs proofs: what the test harness and the operator tooling use. Clients
/// hold their key in `WebCrypto` or the OS key store and never construct one of these.
pub struct ProofKey {
    encoding: EncodingKey,
    jwk: Jwk,
}

#[derive(Serialize)]
struct ProofClaims<'a> {
    jti: String,
    htm: &'a str,
    htu: &'a str,
    iat: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    ath: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    nonce: Option<&'a str>,
}

impl ProofKey {
    /// Loads a key from PKCS#8 DER.
    ///
    /// # Errors
    /// [`DpopError::Key`] if it is not a P-256 private key.
    pub fn from_pkcs8_der(der: &[u8]) -> Result<Self, DpopError> {
        let encoding = EncodingKey::from_ec_der(der);
        let jwk =
            Jwk::from_encoding_key(&encoding, Algorithm::ES256).map_err(|_| DpopError::Key)?;
        thumbprint(&jwk)?;
        Ok(Self { encoding, jwk })
    }

    /// This key's thumbprint.
    ///
    /// # Errors
    /// None in practice: the key was checked when it was loaded.
    pub fn thumbprint(&self) -> Result<String, DpopError> {
        thumbprint(&self.jwk)
    }

    /// Signs a proof for `method` on `htu`, bound to `access_token` and carrying `nonce`.
    ///
    /// # Errors
    /// [`DpopError::Malformed`] if encoding fails.
    pub fn sign(
        &self,
        method: &str,
        htu: &str,
        access_token: Option<&str>,
        nonce: Option<&str>,
        now: OffsetDateTime,
    ) -> Result<String, DpopError> {
        let mut jti = [0u8; 16];
        rand::rng().fill_bytes(&mut jti);
        let claims = ProofClaims {
            jti: base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(jti),
            htm: method,
            htu,
            iat: now.unix_timestamp(),
            ath: access_token.map(access_token_hash),
            nonce,
        };
        let mut header = Header::new(Algorithm::ES256);
        header.typ = Some("dpop+jwt".to_owned());
        header.jwk = Some(self.jwk.clone());
        encode(&header, &claims, &self.encoding).map_err(|_| DpopError::Malformed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dpop::test_keys::{key_a, key_b};

    #[test]
    fn a_key_has_one_stable_thumbprint_and_two_keys_have_two() {
        let a = key_a();
        assert_eq!(a.thumbprint(), a.thumbprint());
        assert_eq!(a.thumbprint().expect("thumbprint").len(), 43);
        assert_ne!(a.thumbprint(), key_b().thumbprint());
    }

    /// The thumbprint hashes coordinates as written: an alternative spelling of the same key
    /// must be refused, not given a second thumbprint.
    #[test]
    fn a_non_canonical_coordinate_is_refused() {
        let mut jwk = key_a().jwk.clone();
        if let AlgorithmParameters::EllipticCurve(params) = &mut jwk.algorithm {
            params.x.push('=');
        }
        assert_eq!(thumbprint(&jwk), Err(DpopError::Key));
    }

    #[test]
    fn a_proof_names_its_key_thumbprint() {
        let key = key_a();
        let proof = key
            .sign(
                "GET",
                "https://reader.example/",
                None,
                None,
                OffsetDateTime::now_utc(),
            )
            .expect("sign");
        assert_eq!(proof_key_thumbprint(&proof), key.thumbprint().ok());
        assert_eq!(proof_key_thumbprint("garbage"), None);
    }

    #[test]
    fn the_token_hash_is_base64url_sha256() {
        assert_eq!(
            access_token_hash("abc"),
            "ungWv48Bz-pBQUDeXa4iI7ADYaOWF3qctBD_YfIAFa0"
        );
    }
}
