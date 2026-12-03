//! A P-256 key held by Windows CNG: in the TPM where there is one, otherwise in the software key
//! storage provider, created non-exportable either way.
//!
//! The key never enters this process. CNG hands back a handle and signs on request, so a copy of
//! the credential store (or of this process's memory) yields a key name, not a key. On the TPM the
//! key cannot leave the chip at all; in the software provider it is DPAPI-protected and the API
//! refuses to export it.

// The whole of this crate's `unsafe`: every NCrypt function in `windows` is an `unsafe fn` over
// raw handles, and no safe binding exists (`winsafe` has none). Each call below passes handles
// owned by the RAII types in this file and buffers whose lengths come from the slices.
#![expect(
    unsafe_code,
    reason = "NCrypt is reachable only through `windows`' unsafe FFI; confined to this file"
)]

use crate::{KeyError, ProofSigner, PublicJwk};
use sha2::{Digest as _, Sha256};
use std::future::{ready, Future};
use windows::core::{HSTRING, PCWSTR};
use windows::Win32::Security::Cryptography::{
    NCryptCreatePersistedKey, NCryptDeleteKey, NCryptExportKey, NCryptFinalizeKey,
    NCryptFreeObject, NCryptOpenKey, NCryptOpenStorageProvider, NCryptSetProperty, NCryptSignHash,
    BCRYPT_ECCKEY_BLOB, BCRYPT_ECCPUBLIC_BLOB, BCRYPT_ECDSA_PUBLIC_P256_MAGIC, CERT_KEY_SPEC,
    MS_KEY_STORAGE_PROVIDER, MS_PLATFORM_CRYPTO_PROVIDER, NCRYPT_ECDSA_P256_ALGORITHM,
    NCRYPT_EXPORT_POLICY_PROPERTY, NCRYPT_FLAGS, NCRYPT_HANDLE, NCRYPT_KEY_HANDLE,
    NCRYPT_PROV_HANDLE, NCRYPT_SILENT_FLAG,
};

/// `NTE_BAD_KEYSET`: no key of that name in the provider.
const NO_SUCH_KEY: i32 = 0x8009_0016_u32.cast_signed();

/// Which CNG provider holds a key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CngProvider {
    /// The TPM, through the Microsoft Platform Crypto Provider.
    Platform,
    /// The Microsoft Software Key Storage Provider: non-exportable and DPAPI-protected, not
    /// hardware-backed.
    Software,
}

impl CngProvider {
    fn name(self) -> PCWSTR {
        match self {
            Self::Platform => MS_PLATFORM_CRYPTO_PROVIDER,
            Self::Software => MS_KEY_STORAGE_PROVIDER,
        }
    }
}

/// An open storage provider, freed on drop.
struct Provider(NCRYPT_PROV_HANDLE);

impl Provider {
    fn open(provider: CngProvider) -> Result<Self, KeyError> {
        let mut handle = NCRYPT_PROV_HANDLE::default();
        // SAFETY: `handle` is a valid out-pointer; the provider name is a static wide string.
        unsafe { NCryptOpenStorageProvider(&raw mut handle, provider.name(), 0) }
            .map_err(|_| KeyError::Unsupported)?;
        Ok(Self(handle))
    }
}

impl Drop for Provider {
    fn drop(&mut self) {
        // SAFETY: the handle came from `NCryptOpenStorageProvider` and is freed once, here.
        let _freed = unsafe { NCryptFreeObject(NCRYPT_HANDLE(self.0 .0)) };
    }
}

/// An open key, freed on drop unless [`CngKey::delete`] consumed it.
struct Key(NCRYPT_KEY_HANDLE);

impl Drop for Key {
    fn drop(&mut self) {
        // SAFETY: the handle came from `NCryptCreatePersistedKey` or `NCryptOpenKey` and is
        // freed once, here.
        let _freed = unsafe { NCryptFreeObject(NCRYPT_HANDLE(self.0 .0)) };
    }
}

/// Deletes `key` from its provider, freeing its handle whether or not the deletion succeeds.
///
/// # Errors
/// [`KeyError::Storage`] when the provider refuses.
fn delete_key(key: Key) -> Result<(), KeyError> {
    // No flags: the platform provider refuses `NCRYPT_SILENT_FLAG` here (`NTE_BAD_FLAGS`).
    // SAFETY: the handle is open and not used after this call.
    unsafe { NCryptDeleteKey(key.0, 0) }.map_err(|_| KeyError::Storage)?;
    // A successful `NCryptDeleteKey` has freed the handle, so the guard must not free it again;
    // after a failure the handle stays valid and the guard frees it.
    std::mem::forget(key);
    Ok(())
}

/// A persisted, non-exportable CNG proof key, found again by its name.
pub struct CngKey {
    // Declared before the provider: a key handle is freed before the provider it came from.
    key: Key,
    _provider: Provider,
    provider: CngProvider,
    name: String,
    jwk: PublicJwk,
}

impl std::fmt::Debug for CngKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CngKey")
            .field("provider", &self.provider)
            .field("name", &self.name)
            .finish_non_exhaustive()
    }
}

impl CngKey {
    /// Creates a key named `name` in `provider`, non-exportable.
    ///
    /// # Errors
    /// [`KeyError::Unsupported`] when the provider is not there (no TPM) or refuses the key.
    pub fn create(provider: CngProvider, name: &str) -> Result<Self, KeyError> {
        let store = Provider::open(provider)?;
        let mut handle = NCRYPT_KEY_HANDLE::default();
        let name_w = HSTRING::from(name);
        // SAFETY: `store` is open; `handle` is a valid out-pointer; both strings outlive the call.
        unsafe {
            NCryptCreatePersistedKey(
                store.0,
                &raw mut handle,
                NCRYPT_ECDSA_P256_ALGORITHM,
                &name_w,
                CERT_KEY_SPEC(0),
                NCRYPT_FLAGS(0),
            )
        }
        .map_err(|_| KeyError::Unsupported)?;
        let key = Key(handle);
        // Zero is "not exportable in any form"; set explicitly rather than trusted as a default.
        let policy = 0_u32.to_le_bytes();
        // SAFETY: `key` is an unfinalized key handle; the property value is a 4-byte buffer.
        unsafe {
            NCryptSetProperty(
                NCRYPT_HANDLE(key.0 .0),
                NCRYPT_EXPORT_POLICY_PROPERTY,
                &policy,
                NCRYPT_FLAGS(0),
            )
        }
        .map_err(|_| KeyError::Unsupported)?;
        // SAFETY: `key` is open and not yet finalized.
        unsafe { NCryptFinalizeKey(key.0, NCRYPT_SILENT_FLAG) }
            .map_err(|_| KeyError::Unsupported)?;
        let jwk = match public_jwk(&key) {
            Ok(jwk) => jwk,
            Err(error) => {
                // The key is persisted once finalized: releasing the handle alone would leave it
                // on disk with nothing referring to it.
                let _deleted = delete_key(key);
                return Err(error);
            }
        };
        Ok(Self {
            key,
            _provider: store,
            provider,
            name: name.to_owned(),
            jwk,
        })
    }

    /// The key named `name` in `provider`; `None` when there is none (deleted, or the TPM was
    /// cleared), which for a session bound to it is key loss.
    ///
    /// # Errors
    /// [`KeyError::Unsupported`] when the provider is not there, [`KeyError::Storage`] when it
    /// fails otherwise.
    pub fn open(provider: CngProvider, name: &str) -> Result<Option<Self>, KeyError> {
        let store = Provider::open(provider)?;
        let mut handle = NCRYPT_KEY_HANDLE::default();
        let name_w = HSTRING::from(name);
        // SAFETY: `store` is open; `handle` is a valid out-pointer; the name outlives the call.
        let opened = unsafe {
            NCryptOpenKey(
                store.0,
                &raw mut handle,
                &name_w,
                CERT_KEY_SPEC(0),
                NCRYPT_SILENT_FLAG,
            )
        };
        match opened {
            Ok(()) => {}
            Err(error) if error.code().0 == NO_SUCH_KEY => return Ok(None),
            Err(_) => return Err(KeyError::Storage),
        }
        let key = Key(handle);
        let jwk = public_jwk(&key)?;
        Ok(Some(Self {
            key,
            _provider: store,
            provider,
            name: name.to_owned(),
            jwk,
        }))
    }

    /// Deletes the key from its provider.
    ///
    /// # Errors
    /// [`KeyError::Storage`] when the provider refuses.
    pub fn delete(self) -> Result<(), KeyError> {
        // The key is handed on first, so on failure its handle is freed before the provider's.
        let Self { key, _provider, .. } = self;
        delete_key(key)
    }

    /// The provider holding it.
    #[must_use]
    pub fn provider(&self) -> CngProvider {
        self.provider
    }

    /// Its name in the provider: what the host stores to find it again.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Whether CNG would hand out the private key, which it must not.
    #[cfg(test)]
    fn exports_private(&self) -> bool {
        let mut needed = 0_u32;
        // SAFETY: `key` is open; asking for the size only, so no output buffer is passed.
        unsafe {
            NCryptExportKey(
                self.key.0,
                None,
                windows::Win32::Security::Cryptography::BCRYPT_ECCPRIVATE_BLOB,
                None,
                None,
                &raw mut needed,
                NCRYPT_SILENT_FLAG,
            )
        }
        .is_ok()
    }

    fn sign_digest(&self, digest: &[u8; 32]) -> Result<[u8; 64], KeyError> {
        let mut signature = [0_u8; 64];
        let mut written = 0_u32;
        // SAFETY: `key` is open; the digest and signature buffers are passed with their lengths.
        unsafe {
            NCryptSignHash(
                self.key.0,
                None,
                digest,
                Some(&mut signature),
                &raw mut written,
                NCRYPT_SILENT_FLAG,
            )
        }
        .map_err(|_| KeyError::Lost)?;
        // ECDSA P-256 in CNG is already the raw `r‖s` a JWS carries.
        if written == 64 {
            Ok(signature)
        } else {
            Err(KeyError::Lost)
        }
    }
}

impl ProofSigner for CngKey {
    fn public_jwk(&self) -> &PublicJwk {
        &self.jwk
    }

    fn sign(&self, message: &[u8]) -> impl Future<Output = Result<[u8; 64], KeyError>> {
        ready(self.sign_digest(&Sha256::digest(message).into()))
    }

    fn random_id(&self) -> Result<[u8; 16], KeyError> {
        let mut id = [0_u8; 16];
        getrandom::fill(&mut id).map_err(|_| KeyError::Random)?;
        Ok(id)
    }
}

/// The public half, from CNG's `BCRYPT_ECCPUBLIC_BLOB`.
fn public_jwk(key: &Key) -> Result<PublicJwk, KeyError> {
    let mut blob = [0_u8; size_of::<BCRYPT_ECCKEY_BLOB>() + 64];
    let mut written = 0_u32;
    // SAFETY: `key` is open; the output buffer is passed with its length.
    unsafe {
        NCryptExportKey(
            key.0,
            None,
            BCRYPT_ECCPUBLIC_BLOB,
            None,
            Some(&mut blob),
            &raw mut written,
            NCRYPT_SILENT_FLAG,
        )
    }
    .map_err(|_| KeyError::Malformed)?;
    let written = usize::try_from(written).map_err(|_| KeyError::Malformed)?;
    public_from_blob(blob.get(..written).ok_or(KeyError::Malformed)?)
}

/// Reads a `BCRYPT_ECCPUBLIC_BLOB`: a little-endian magic and key length, then `X‖Y`.
fn public_from_blob(blob: &[u8]) -> Result<PublicJwk, KeyError> {
    let field = |at: usize| {
        blob.get(at..at + 4)
            .and_then(|bytes| bytes.try_into().ok())
            .map(u32::from_le_bytes)
            .ok_or(KeyError::Malformed)
    };
    if field(0)? != BCRYPT_ECDSA_PUBLIC_P256_MAGIC || field(4)? != 32 {
        return Err(KeyError::Malformed);
    }
    let point = blob
        .get(8..)
        .filter(|p| p.len() == 64)
        .ok_or(KeyError::Malformed)?;
    PublicJwk::from_coordinates(&point[..32], &point[32..])
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::Engine as _;
    use p256::ecdsa::signature::Verifier as _;
    use p256::ecdsa::{Signature, VerifyingKey};
    use std::pin::pin;
    use std::task::{Context, Poll, Waker};

    fn ready_now<F: Future>(future: F) -> F::Output {
        match pin!(future).poll(&mut Context::from_waker(Waker::noop())) {
            Poll::Ready(output) => output,
            Poll::Pending => panic!("CNG signing never suspends"),
        }
    }

    fn name() -> String {
        let mut id = [0_u8; 8];
        getrandom::fill(&mut id).expect("randomness");
        format!("tessera-keys-test-{}", u64::from_le_bytes(id))
    }

    fn verify(key: &CngKey, message: &[u8], signature: &[u8; 64]) {
        let b64 = base64::engine::general_purpose::URL_SAFE_NO_PAD;
        let mut sec1 = vec![4_u8];
        sec1.extend(b64.decode(key.public_jwk().x()).expect("x"));
        sec1.extend(b64.decode(key.public_jwk().y()).expect("y"));
        VerifyingKey::from_sec1_bytes(&sec1)
            .expect("a P-256 point")
            .verify(message, &Signature::from_slice(signature).expect("r‖s"))
            .expect("CNG's signature verifies with p256");
    }

    /// The whole life of a software-provider key, the path CI's Windows runner (no TPM) has:
    /// create, sign (verified independently with `p256`), refuse to export, find again by name
    /// after every handle is dropped, delete, and then be gone, which is key loss.
    fn life_of_a_key(provider: CngProvider) {
        let name = name();
        let key = CngKey::create(provider, &name).expect("create");
        let signature = ready_now(key.sign(b"header.claims")).expect("sign");
        verify(&key, b"header.claims", &signature);
        assert!(
            !key.exports_private(),
            "the private key must not be exportable"
        );
        let jwk = key.public_jwk().clone();
        drop(key);

        let reopened = CngKey::open(provider, &name)
            .expect("open")
            .expect("the key is still there");
        assert_eq!(reopened.public_jwk(), &jwk);
        let signature = ready_now(reopened.sign(b"again")).expect("sign");
        verify(&reopened, b"again", &signature);
        reopened.delete().expect("delete");
        assert!(CngKey::open(provider, &name).expect("open").is_none());
    }

    #[test]
    fn a_software_provider_key_signs_refuses_export_and_deletes() {
        life_of_a_key(CngProvider::Software);
    }

    /// The same on the TPM, where this machine has one; skipped (and said so) where not. Caught
    /// a bug the software provider hides: the platform provider refuses `NCRYPT_SILENT_FLAG` on
    /// delete (`NTE_BAD_FLAGS`), so every sign-out failed to delete the key and left it in the TPM.
    #[test]
    fn a_tpm_key_does_the_same_where_there_is_a_tpm() {
        if Provider::open(CngProvider::Platform).is_err() {
            eprintln!("no TPM provider here; skipped");
            return;
        }
        life_of_a_key(CngProvider::Platform);
    }

    #[test]
    fn a_public_blob_is_read_and_a_wrong_one_refused() {
        let mut blob = Vec::new();
        blob.extend(BCRYPT_ECDSA_PUBLIC_P256_MAGIC.to_le_bytes());
        blob.extend(32_u32.to_le_bytes());
        blob.extend([1_u8; 32]);
        blob.extend([2_u8; 32]);
        assert_eq!(
            public_from_blob(&blob),
            PublicJwk::from_coordinates(&[1; 32], &[2; 32])
        );
        assert_eq!(public_from_blob(&blob[..70]), Err(KeyError::Malformed));
        let mut wrong = blob.clone();
        wrong[0] ^= 1;
        assert_eq!(public_from_blob(&wrong), Err(KeyError::Malformed));
    }
}
