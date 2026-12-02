//! Stateless server nonces: valid on every instance that shares the signing key, with no store.

use crate::keys::KeyRing;
use base64::Engine as _;
use hmac::{Hmac, KeyInit as _, Mac as _};
use secrecy::{ExposeSecret as _, SecretSlice};
use sha2::Sha256;
use time::{Duration, OffsetDateTime};

/// Separates nonce MACs from any other use of the signing key.
const DOMAIN: &[u8] = b"tessera dpop nonce v1";

/// Bytes of MAC a nonce carries.
const TAG_BYTES: usize = 16;

/// Issues and checks nonces in time buckets.
///
/// A nonce is `bucket ‖ HMAC(key, domain ‖ bucket ‖ jkt)[..16]`, base64url: bound to one proof
/// key, accepted in its own bucket and the next, so it lives between one and two bucket lengths.
/// Nonces under the ring's previous key are still accepted during a key rotation.
#[derive(Debug, Clone, Copy)]
pub struct Nonces {
    bucket: Duration,
}

impl Nonces {
    /// Nonces in buckets of `bucket`.
    #[must_use]
    pub fn new(bucket: Duration) -> Self {
        Self { bucket }
    }

    /// The bucket `now` falls in.
    #[expect(
        clippy::cast_sign_loss,
        reason = "timestamps before 1970 do not occur at runtime; `max(0)` keeps one from wrapping"
    )]
    pub(crate) fn bucket_of(&self, now: OffsetDateTime) -> u64 {
        let length = self.bucket.whole_seconds().max(1);
        (now.unix_timestamp().max(0) / length) as u64
    }

    /// The nonce for proofs by the key with thumbprint `jkt`, current at `now`.
    #[must_use]
    pub fn issue(&self, keys: &KeyRing, jkt: &str, now: OffsetDateTime) -> String {
        let bucket = self.bucket_of(now);
        let (_, secret) = keys.signing();
        let mut bytes = bucket.to_be_bytes().to_vec();
        bytes.extend_from_slice(&tag(secret, bucket, jkt)[..TAG_BYTES]);
        base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
    }

    /// Whether `nonce` is current for `jkt` at `now`.
    pub(crate) fn accepts(
        &self,
        keys: &KeyRing,
        jkt: &str,
        nonce: &str,
        now: OffsetDateTime,
    ) -> bool {
        let Ok(bytes) = base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(nonce) else {
            return false;
        };
        let Some((bucket, presented)) = bytes.split_first_chunk::<8>() else {
            return false;
        };
        let bucket = u64::from_be_bytes(*bucket);
        let current = self.bucket_of(now);
        // `checked_add`: a nonce is client input, and `u64::MAX` as its bucket must be refused,
        // not overflow.
        let in_window = bucket == current || bucket.checked_add(1) == Some(current);
        if presented.len() != TAG_BYTES || !in_window {
            return false;
        }
        keys.all().any(|secret| {
            mac(secret, bucket, jkt)
                .verify_truncated_left(presented)
                .is_ok()
        })
    }
}

fn mac(secret: &SecretSlice<u8>, bucket: u64, jkt: &str) -> Hmac<Sha256> {
    // HMAC accepts any key length (short keys are padded, long ones hashed), so
    // `new_from_slice` cannot fail here.
    let mut mac = <Hmac<Sha256>>::new_from_slice(secret.expose_secret())
        .unwrap_or_else(|_| unreachable!("HMAC accepts a key of any length"));
    mac.update(DOMAIN);
    mac.update(&bucket.to_be_bytes());
    mac.update(jkt.as_bytes());
    mac
}

fn tag(secret: &SecretSlice<u8>, bucket: u64, jkt: &str) -> Vec<u8> {
    mac(secret, bucket, jkt).finalize().into_bytes().to_vec()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ring(current: &[u8], previous: Option<&[u8]>) -> KeyRing {
        KeyRing::new(
            SecretSlice::from(current.to_vec()),
            previous.map(|p| SecretSlice::from(p.to_vec())),
        )
        .expect("ring")
    }

    fn at(seconds: i64) -> OffsetDateTime {
        OffsetDateTime::from_unix_timestamp(1_800_000_000 + seconds).expect("timestamp")
    }

    #[test]
    fn a_nonce_lives_in_its_bucket_and_the_next_only() {
        let nonces = Nonces::new(Duration::seconds(120));
        let keys = ring(b"key-0123456789abcdefghijklmnopqr", None);
        let start = at(0) - Duration::seconds(at(0).unix_timestamp() % 120);
        let nonce = nonces.issue(&keys, "jkt", start);
        assert!(nonces.accepts(&keys, "jkt", &nonce, start + Duration::seconds(119)));
        assert!(nonces.accepts(&keys, "jkt", &nonce, start + Duration::seconds(239)));
        assert!(!nonces.accepts(&keys, "jkt", &nonce, start + Duration::seconds(240)));
    }

    #[test]
    fn a_nonce_is_bound_to_its_key_and_to_the_ring() {
        let nonces = Nonces::new(Duration::seconds(120));
        let keys = ring(b"key-0123456789abcdefghijklmnopqr", None);
        let nonce = nonces.issue(&keys, "jkt-a", at(0));
        assert!(!nonces.accepts(&keys, "jkt-b", &nonce, at(0)));
        assert!(!nonces.accepts(
            &ring(b"other-0123456789abcdefghijklmnop", None),
            "jkt-a",
            &nonce,
            at(0)
        ));
        assert!(!nonces.accepts(&keys, "jkt-a", "not-a-nonce", at(0)));
    }

    /// The review caught it: a nonce decoding to bucket `u64::MAX` overflowed `bucket + 1` and
    /// panicked the verifier, before the MAC was ever checked.
    #[test]
    fn a_nonce_at_the_largest_bucket_is_refused_without_panicking() {
        let nonces = Nonces::new(Duration::seconds(120));
        let mut bytes = u64::MAX.to_be_bytes().to_vec();
        bytes.extend_from_slice(&[0u8; TAG_BYTES]);
        let forged = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes);
        assert!(!nonces.accepts(
            &ring(b"key-0123456789abcdefghijklmnopqr", None),
            "jkt",
            &forged,
            at(0)
        ));
    }

    #[test]
    fn nonces_under_the_previous_key_survive_a_rotation() {
        let nonces = Nonces::new(Duration::seconds(120));
        let nonce = nonces.issue(
            &ring(b"old-0123456789abcdefghijklmnopqr", None),
            "jkt",
            at(0),
        );
        assert!(nonces.accepts(
            &ring(
                b"new-0123456789abcdefghijklmnopqr",
                Some(b"old-0123456789abcdefghijklmnopqr")
            ),
            "jkt",
            &nonce,
            at(0)
        ));
    }
}
