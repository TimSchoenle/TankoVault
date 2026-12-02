//! The access-token signing keys: one that signs, and at most one previous key that still
//! verifies during a rotation.

use secrecy::{ExposeSecret as _, SecretSlice};
use sha2::{Digest as _, Sha256};
use std::fmt::Write as _;

/// Why a key ring could not be built.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum KeyError {
    /// A key is empty.
    #[error("a signing key is empty")]
    Empty,
    /// A key is shorter than [`MIN_KEY_BYTES`]: HS256 needs 256 bits (RFC 7518 §3.2), and the
    /// public `kid` fingerprints the key, so a short one could be recovered by trying candidates.
    #[error("a signing key is shorter than {MIN_KEY_BYTES} bytes")]
    TooShort,
    /// The previous key is the current one, which would make a rotation a no-op.
    #[error("the previous signing key equals the current one")]
    Repeated,
}

/// The shortest signing key accepted, in bytes.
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

/// The current signing key and, during a rotation, the previous one.
///
/// Rotation without signing anyone out: move the old key to `previous`, set a new `current`,
/// and drop `previous` once every token it signed has expired. A token names its key in the
/// `kid` header, and only a key held here is ever used to verify; nothing in a token can point
/// verification anywhere else.
#[derive(Debug)]
pub struct KeyRing {
    current: Key,
    previous: Option<Key>,
}

impl KeyRing {
    /// A ring that signs with `current` and also accepts tokens signed with `previous`.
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

    /// The id and secret new tokens are signed with.
    pub(crate) fn signing(&self) -> (&str, &SecretSlice<u8>) {
        (&self.current.id, &self.current.secret)
    }

    /// Every secret the ring holds, current first.
    pub(crate) fn all(&self) -> impl Iterator<Item = &SecretSlice<u8>> {
        std::iter::once(&self.current)
            .chain(&self.previous)
            .map(|key| &key.secret)
    }

    /// The secret for `kid`, if this ring holds it.
    pub(crate) fn verifying(&self, kid: &str) -> Option<&SecretSlice<u8>> {
        std::iter::once(&self.current)
            .chain(&self.previous)
            .find(|key| key.id == kid)
            .map(|key| &key.secret)
    }
}

/// The first 8 bytes of SHA-256 over the key, as lower-case hex.
///
/// Derived, so it never has to be configured or kept in step with the key, and safe to put in
/// every token: a fingerprint of a high-entropy key reveals nothing about it.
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
    use super::{KeyError, KeyRing};
    use secrecy::SecretSlice;

    fn key(bytes: &[u8]) -> SecretSlice<u8> {
        SecretSlice::from(bytes.to_vec())
    }

    #[test]
    fn the_current_key_signs_and_both_keys_verify() {
        let ring = KeyRing::new(
            key(b"current-key-0123456789abcdefghij"),
            Some(key(b"previous-key-0123456789abcdefghi")),
        )
        .expect("ring");
        let (kid, _) = ring.signing();
        assert_eq!(kid.len(), 16);
        assert!(ring.verifying(kid).is_some());
        let previous = KeyRing::new(key(b"previous-key-0123456789abcdefghi"), None).expect("ring");
        assert!(ring.verifying(previous.signing().0).is_some());
        assert!(ring.verifying("0000000000000000").is_none());
    }

    /// The review caught it: a one-byte key was accepted, and its public `kid` gave it away in
    /// at most 256 guesses.
    #[test]
    fn keys_shorter_than_256_bits_are_refused_in_either_slot() {
        let long = key(b"current-0123456789abcdefghijklmnop");
        assert_eq!(
            KeyRing::new(key(b"short"), None).err(),
            Some(KeyError::TooShort)
        );
        assert_eq!(
            KeyRing::new(long, Some(key(b"short"))).err(),
            Some(KeyError::TooShort)
        );
    }

    #[test]
    fn empty_and_repeated_keys_are_refused() {
        assert_eq!(KeyRing::new(key(b""), None).err(), Some(KeyError::Empty));
        assert_eq!(
            KeyRing::new(
                key(b"same-0123456789abcdefghijklmnopq"),
                Some(key(b"same-0123456789abcdefghijklmnopq"))
            )
            .err(),
            Some(KeyError::Repeated)
        );
    }
}
