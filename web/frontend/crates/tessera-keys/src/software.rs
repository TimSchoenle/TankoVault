//! A P-256 key held in process memory, for a native client.
//!
//! Its scalar is exported once, to be stored beside the refresh credential in the OS credential
//! store; local malware that reads that store gets both, as it would get the cookie alone today.
//! What the key adds is that a token or cookie leaked through a log, a proxy or a dump is useless
//! without it.

use base64::Engine as _;
use p256::ecdsa::signature::Signer as _;
use p256::ecdsa::{Signature, SigningKey};
use secrecy::{ExposeSecret as _, SecretString};
use std::future::Future;
use tessera_client::{KeyError, ProofSigner, PublicJwk};

const B64: base64::engine::GeneralPurpose = base64::engine::general_purpose::URL_SAFE_NO_PAD;

/// A software P-256 proof key. Its scalar zeroizes on drop and never appears in `Debug`.
pub struct SoftwareKey {
    key: SigningKey,
    jwk: PublicJwk,
}

impl SoftwareKey {
    /// A new key from the operating system's randomness.
    ///
    /// # Errors
    /// [`KeyError::Random`] when the OS has no randomness to give.
    pub fn generate() -> Result<Self, KeyError> {
        // A uniform 32-byte string is a valid scalar unless it is zero or at least the group
        // order, which happens with probability about 2^-32; draw again then.
        for _ in 0..8 {
            let mut scalar = [0u8; 32];
            getrandom::fill(&mut scalar).map_err(|_| KeyError::Random)?;
            let key = SigningKey::from_slice(&scalar);
            scalar.fill(0);
            if let Ok(key) = key {
                return Self::from_signing_key(key);
            }
        }
        Err(KeyError::Random)
    }

    /// The key [`Self::export_secret`] wrote.
    ///
    /// # Errors
    /// [`KeyError::Malformed`] unless `secret` is base64url of a valid P-256 scalar.
    pub fn from_secret(secret: &SecretString) -> Result<Self, KeyError> {
        let mut scalar = B64
            .decode(secret.expose_secret())
            .map_err(|_| KeyError::Malformed)?;
        let key = SigningKey::from_slice(&scalar);
        scalar.fill(0);
        Self::from_signing_key(key.map_err(|_| KeyError::Malformed)?)
    }

    /// The scalar as base64url, for the credential store and nowhere else.
    pub fn export_secret(&self) -> SecretString {
        SecretString::from(B64.encode(self.key.to_bytes()))
    }

    fn from_signing_key(key: SigningKey) -> Result<Self, KeyError> {
        let point = key.verifying_key().to_sec1_point(false);
        let bytes = point.as_bytes();
        // Uncompressed SEC1: `0x04 ‖ x ‖ y`.
        if bytes.len() != 65 {
            return Err(KeyError::Malformed);
        }
        let jwk = PublicJwk::from_coordinates(&bytes[1..33], &bytes[33..])?;
        Ok(Self { key, jwk })
    }
}

impl std::fmt::Debug for SoftwareKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SoftwareKey")
            .field("jkt", &self.jwk.thumbprint())
            .finish_non_exhaustive()
    }
}

impl ProofSigner for SoftwareKey {
    fn public_jwk(&self) -> &PublicJwk {
        &self.jwk
    }

    fn sign(&self, message: &[u8]) -> impl Future<Output = Result<[u8; 64], KeyError>> {
        let signature: Signature = self.key.sign(message);
        std::future::ready(
            signature
                .to_bytes()
                .as_slice()
                .try_into()
                .map_err(|_| KeyError::Malformed),
        )
    }

    fn random_id(&self) -> Result<[u8; 16], KeyError> {
        let mut id = [0u8; 16];
        getrandom::fill(&mut id).map_err(|_| KeyError::Random)?;
        Ok(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use p256::ecdsa::signature::Verifier as _;
    use p256::ecdsa::VerifyingKey;
    use std::pin::pin;
    use std::task::{Context, Poll, Waker};
    use tessera_client::ProofState;

    /// Polls a future that never suspends, as the software signer's do.
    fn ready<F: Future>(future: F) -> F::Output {
        match pin!(future).poll(&mut Context::from_waker(Waker::noop())) {
            Poll::Ready(output) => output,
            Poll::Pending => panic!("the software signer never suspends"),
        }
    }

    fn verifying_key(jwk: &PublicJwk) -> VerifyingKey {
        let mut sec1 = vec![4u8];
        sec1.extend(B64.decode(jwk.x()).expect("x"));
        sec1.extend(B64.decode(jwk.y()).expect("y"));
        VerifyingKey::from_sec1_bytes(&sec1).expect("a P-256 point")
    }

    /// The proof a server verifies: signed over `header.claims` with the key its header names.
    #[test]
    fn a_proof_verifies_against_the_key_in_its_own_header() {
        let key = SoftwareKey::generate().expect("generates");
        let proof = ready(ProofState::new().sign(
            &key,
            "POST",
            "https://reader.example/v1/auth/refresh",
            None,
            1_000,
        ))
        .expect("signs");
        let (input, signature) = proof.rsplit_once('.').expect("three segments");
        let signature =
            Signature::from_slice(&B64.decode(signature).expect("base64url")).expect("r‖s");
        verifying_key(key.public_jwk())
            .verify(input.as_bytes(), &signature)
            .expect("the signature verifies");
    }

    /// The desktop app restarts with the key it signed in with, or the refresh `jkt` mismatches
    /// and the server ends the session as key loss.
    #[test]
    fn an_exported_key_comes_back_as_the_same_key() {
        let key = SoftwareKey::generate().expect("generates");
        let restored = SoftwareKey::from_secret(&key.export_secret()).expect("restores");
        assert_eq!(restored.public_jwk(), key.public_jwk());
        assert_eq!(
            restored.public_jwk().thumbprint(),
            key.public_jwk().thumbprint()
        );
        assert_ne!(
            SoftwareKey::generate().expect("generates").public_jwk(),
            key.public_jwk(),
            "every sign-in gets a key of its own"
        );
    }

    #[test]
    fn a_malformed_secret_is_refused() {
        assert_eq!(
            SoftwareKey::from_secret(&SecretString::from("not base64!")).err(),
            Some(KeyError::Malformed)
        );
        assert_eq!(
            SoftwareKey::from_secret(&SecretString::from("")).err(),
            Some(KeyError::Malformed)
        );
        assert_eq!(
            SoftwareKey::from_secret(&SecretString::from(B64.encode([0u8; 32]))).err(),
            Some(KeyError::Malformed),
            "zero is not a scalar"
        );
    }

    #[test]
    fn debug_never_shows_the_scalar() {
        let key = SoftwareKey::generate().expect("generates");
        assert!(!format!("{key:?}").contains(key.export_secret().expose_secret()));
    }
}
