//! The keyed digest an erasure ledger records instead of the erased account's id.
//!
//! HMAC-SHA256 under a key of its own, never the password pepper: the ledger outlives the
//! account, and a digest anyone could recompute from a guessed id would re-identify it.

use std::fmt::Write as _;

use base64::Engine as _;
use hmac::{Hmac, KeyInit as _, Mac as _};
use secrecy::{ExposeSecret as _, SecretSlice, SecretString};
use sha2::Sha256;
use uuid::Uuid;

/// Shortest ledger key accepted, in bytes.
pub const MIN_KEY_BYTES: usize = 32;

/// Why a ledger key was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum LedgerKeyError {
    /// Not set.
    #[error("the erasure ledger key is not set")]
    Missing,
    /// Not standard base64.
    #[error("the erasure ledger key is not valid base64")]
    NotBase64,
    /// Shorter than [`MIN_KEY_BYTES`].
    #[error("the erasure ledger key must decode to at least {MIN_KEY_BYTES} bytes")]
    TooShort,
    /// Every byte the same, as a placeholder such as `AAAA…` is.
    #[error("the erasure ledger key is a placeholder; generate one")]
    Placeholder,
}

/// Decodes a ledger key from standard base64, refusing one that is missing, malformed, short or
/// a placeholder.
///
/// # Errors
/// The [`LedgerKeyError`] naming what is wrong.
pub fn decode_ledger_key(encoded: &SecretString) -> Result<SecretSlice<u8>, LedgerKeyError> {
    let text = encoded.expose_secret().trim();
    if text.is_empty() {
        return Err(LedgerKeyError::Missing);
    }
    let decoded: SecretSlice<u8> = base64::engine::general_purpose::STANDARD
        .decode(text)
        .map_err(|_| LedgerKeyError::NotBase64)?
        .into();
    let bytes = decoded.expose_secret();
    if bytes.len() < MIN_KEY_BYTES {
        return Err(LedgerKeyError::TooShort);
    }
    if bytes.iter().all(|b| *b == bytes[0]) {
        return Err(LedgerKeyError::Placeholder);
    }
    Ok(decoded)
}

/// The ledger digest of `user`: lowercase hex HMAC-SHA256 of its hyphenated id.
#[must_use]
pub fn subject_digest(key: &SecretSlice<u8>, user: Uuid) -> String {
    let mut mac = <Hmac<Sha256>>::new_from_slice(key.expose_secret())
        .unwrap_or_else(|_| unreachable!("HMAC accepts a key of any length"));
    mac.update(user.hyphenated().to_string().as_bytes());
    mac.finalize()
        .into_bytes()
        .iter()
        .fold(String::with_capacity(64), |mut hex, b| {
            let _ = write!(hex, "{b:02x}");
            hex
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(bytes: &[u8]) -> SecretString {
        SecretString::from(base64::engine::general_purpose::STANDARD.encode(bytes))
    }

    /// Pins a ledger that would start under a key anyone knows, making every recorded digest
    /// reversible by hashing guessed ids.
    #[test]
    fn missing_malformed_short_and_placeholder_keys_are_refused() {
        assert_eq!(
            decode_ledger_key(&SecretString::from(String::new())).err(),
            Some(LedgerKeyError::Missing)
        );
        assert_eq!(
            decode_ledger_key(&SecretString::from("not base64!".to_owned())).err(),
            Some(LedgerKeyError::NotBase64)
        );
        assert_eq!(
            decode_ledger_key(&key(&[7; 16])).err(),
            Some(LedgerKeyError::TooShort)
        );
        assert_eq!(
            decode_ledger_key(&key(&[0; 32])).err(),
            Some(LedgerKeyError::Placeholder)
        );
        let bytes: Vec<u8> = (0..32).collect();
        assert!(decode_ledger_key(&key(&bytes)).is_ok());
    }

    #[test]
    fn the_digest_is_keyed_stable_and_hex() {
        let a: SecretSlice<u8> = (0..32).collect::<Vec<u8>>().into();
        let b: SecretSlice<u8> = (1..33).collect::<Vec<u8>>().into();
        let user = Uuid::from_u128(42);
        let digest = subject_digest(&a, user);
        assert_eq!(digest.len(), 64);
        assert!(
            digest
                .bytes()
                .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
        );
        assert_eq!(digest, subject_digest(&a, user));
        assert_ne!(digest, subject_digest(&b, user));
        assert_ne!(digest, subject_digest(&a, Uuid::from_u128(43)));
    }
}
