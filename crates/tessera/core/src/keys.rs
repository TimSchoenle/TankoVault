//! The `DPoP` nonce keys: one that issues, and at most one previous key whose nonces are still
//! accepted during a rotation. Symmetric, unlike the token keys: a nonce is only ever checked by
//! the instances that issue it.

use secrecy::{ExposeSecret as _, SecretSlice};
use sha2::{Digest as _, Sha256};
use std::fmt::Write as _;

/// Why the nonce keys could not be built.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum KeyError {
    /// A key is empty.
    #[error("a nonce key is empty")]
    Empty,
    /// A key is shorter than [`MIN_KEY_BYTES`]: an HMAC-SHA-256 key needs 256 bits to give the
    /// MAC its full strength (RFC 2104 §3).
    #[error("a nonce key is shorter than {MIN_KEY_BYTES} bytes")]
    TooShort,
    /// The previous key is the current one, which would make a rotation a no-op.
    #[error("the previous nonce key equals the current one")]
    Repeated,
}

/// The shortest nonce key accepted, in bytes.
pub const MIN_KEY_BYTES: usize = 32;

/// A key and the id tokens name it by.
#[derive(Debug)]
struct Key {
    id: String,
    secret: SecretSlice<u8>,
}

impl Key {
    fn new(secret: SecretSlice<u8>) -> Result<Self, KeyError> {
        let length = secret.expose_secret().len();
        if length == 0 {
            return Err(KeyError::Empty);
        }
        if length < MIN_KEY_BYTES {
            return Err(KeyError::TooShort);
        }
        Ok(Self {
            id: key_id(secret.expose_secret()),
            secret,
        })
    }
}

/// The current nonce key and, during a rotation, the previous one.
///
/// Rotation without a retry storm: move the old key to `previous`, set a new `current`, and drop
/// `previous` once two nonce buckets have passed.
#[derive(Debug)]
pub struct NonceKeys {
    current: Key,
    previous: Option<Key>,
}

impl NonceKeys {
    /// Keys that issue with `current` and also accept nonces issued with `previous`.
    ///
    /// # Errors
    /// [`KeyError::Empty`] or [`KeyError::TooShort`] for an unusable key, [`KeyError::Repeated`]
    /// if both keys are the same.
    pub fn new(
        current: SecretSlice<u8>,
        previous: Option<SecretSlice<u8>>,
    ) -> Result<Self, KeyError> {
        let current = Key::new(current)?;
        let previous = previous.map(Key::new).transpose()?;
        if previous.as_ref().is_some_and(|p| p.id == current.id) {
            return Err(KeyError::Repeated);
        }
        Ok(Self { current, previous })
    }

    /// The secret new nonces are issued with.
    pub(crate) fn current(&self) -> &SecretSlice<u8> {
        &self.current.secret
    }

    /// Every secret held, current first.
    pub(crate) fn all(&self) -> impl Iterator<Item = &SecretSlice<u8>> {
        std::iter::once(&self.current)
            .chain(&self.previous)
            .map(|key| &key.secret)
    }
}

/// The first 8 bytes of SHA-256 over the key, as lower-case hex.
///
/// Only compared, to refuse a rotation onto the same key; never published.
fn key_id(secret: &[u8]) -> String {
    let digest = Sha256::digest(secret);
    let mut out = String::with_capacity(16);
    for b in &digest[..8] {
        let _ = write!(out, "{b:02x}");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{KeyError, NonceKeys};
    use secrecy::SecretSlice;

    fn key(bytes: &[u8]) -> SecretSlice<u8> {
        SecretSlice::from(bytes.to_vec())
    }

    #[test]
    fn the_current_key_issues_and_both_keys_are_held() {
        let ring = NonceKeys::new(
            key(b"current-key-0123456789abcdefghij"),
            Some(key(b"previous-key-0123456789abcdefghi")),
        )
        .expect("ring");
        assert_eq!(ring.all().count(), 2);
        assert!(std::ptr::eq(
            ring.current(),
            ring.all().next().expect("current")
        ));
    }

    /// The review caught it: a one-byte key was accepted, weakening every nonce MAC.
    #[test]
    fn keys_shorter_than_256_bits_are_refused_in_either_slot() {
        let long = key(b"current-0123456789abcdefghijklmnop");
        assert_eq!(
            NonceKeys::new(key(b"short"), None).err(),
            Some(KeyError::TooShort)
        );
        assert_eq!(
            NonceKeys::new(long, Some(key(b"short"))).err(),
            Some(KeyError::TooShort)
        );
    }

    #[test]
    fn empty_and_repeated_keys_are_refused() {
        assert_eq!(NonceKeys::new(key(b""), None).err(), Some(KeyError::Empty));
        assert_eq!(
            NonceKeys::new(
                key(b"same-0123456789abcdefghijklmnopq"),
                Some(key(b"same-0123456789abcdefghijklmnopq"))
            )
            .err(),
            Some(KeyError::Repeated)
        );
    }
}
