//! The best key a native client can hold, chosen at sign-in, and found again from what the host
//! stored.

use crate::{KeyError, ProofSigner, PublicJwk, SoftwareKey};
use secrecy::SecretString;
use std::future::Future;

#[cfg(all(windows, feature = "windows-cng"))]
use crate::windows::{CngKey, CngProvider};

/// A proof key held where this platform holds keys best.
#[derive(Debug)]
pub enum NativeKey {
    /// A Windows CNG key: on the TPM, or non-exportable in the software provider.
    #[cfg(all(windows, feature = "windows-cng"))]
    Cng(CngKey),
    /// A key in process memory, its scalar kept by the host in the OS credential store.
    Software(SoftwareKey),
}

/// What the host stores to find a [`NativeKey`] again: a backend's name, and its key's secret
/// (software) or handle (CNG). Only the software key's is a secret.
#[derive(Debug)]
pub struct StoredRef {
    /// The backend: [`NativeKey::kind`].
    pub kind: String,
    /// The software key's scalar.
    pub secret: Option<SecretString>,
    /// A CNG key's name in its provider.
    pub handle: Option<String>,
}

const SOFTWARE: &str = "software";
#[cfg(all(windows, feature = "windows-cng"))]
const WINDOWS_TPM: &str = "windows-tpm";
#[cfg(all(windows, feature = "windows-cng"))]
const WINDOWS_SOFTWARE: &str = "windows-software";

/// One way to make a key, tried in turn by [`first_available`].
pub type Attempt<'a, T> = Box<dyn FnOnce() -> Result<T, KeyError> + 'a>;

/// The first attempt that succeeds; every attempt's failure means the next is tried, and the
/// last failure is returned when all fail.
///
/// # Errors
/// The last attempt's error; [`KeyError::Unsupported`] when there are no attempts.
pub fn first_available<T>(attempts: Vec<Attempt<'_, T>>) -> Result<T, KeyError> {
    let mut last = KeyError::Unsupported;
    for attempt in attempts {
        match attempt() {
            Ok(key) => return Ok(key),
            Err(error) => last = error,
        }
    }
    Err(last)
}

impl NativeKey {
    /// A new key in the best place this machine offers: on Windows the TPM, then the CNG
    /// software provider, then a software key; elsewhere a software key. `name` names a CNG key
    /// in its provider, so it must be unique to this sign-in.
    ///
    /// # Errors
    /// The last backend's error when none can make a key.
    #[cfg_attr(
        not(all(windows, feature = "windows-cng")),
        expect(unused_variables, reason = "only a CNG key has a name")
    )]
    pub fn generate(name: &str) -> Result<Self, KeyError> {
        first_available(vec![
            #[cfg(all(windows, feature = "windows-cng"))]
            Box::new(|| CngKey::create(CngProvider::Platform, name).map(Self::Cng)),
            #[cfg(all(windows, feature = "windows-cng"))]
            Box::new(|| CngKey::create(CngProvider::Software, name).map(Self::Cng)),
            Box::new(|| SoftwareKey::generate().map(Self::Software)),
        ])
    }

    /// The key `stored` describes; `None` when it is gone (a deleted CNG key, a cleared TPM),
    /// which for a session bound to it is key loss.
    ///
    /// # Errors
    /// [`KeyError::Malformed`] for a backend this build does not know or a missing field; the
    /// backend's error when it fails.
    pub fn restore(stored: &StoredRef) -> Result<Option<Self>, KeyError> {
        match stored.kind.as_str() {
            SOFTWARE => {
                let secret = stored.secret.as_ref().ok_or(KeyError::Malformed)?;
                SoftwareKey::from_secret(secret).map(|key| Some(Self::Software(key)))
            }
            #[cfg(all(windows, feature = "windows-cng"))]
            WINDOWS_TPM | WINDOWS_SOFTWARE => {
                let name = stored.handle.as_deref().ok_or(KeyError::Malformed)?;
                CngKey::open(cng_provider(&stored.kind), name).map(|key| key.map(Self::Cng))
            }
            _ => Err(KeyError::Malformed),
        }
    }

    /// Deletes the key `stored` describes from its backend: a CNG key from its provider. A
    /// software key has nothing outside the host's own document to delete.
    ///
    /// # Errors
    /// The backend's error.
    pub fn delete(stored: &StoredRef) -> Result<(), KeyError> {
        match stored.kind.as_str() {
            #[cfg(all(windows, feature = "windows-cng"))]
            WINDOWS_TPM | WINDOWS_SOFTWARE => {
                let name = stored.handle.as_deref().ok_or(KeyError::Malformed)?;
                match CngKey::open(cng_provider(&stored.kind), name)? {
                    Some(key) => key.delete(),
                    None => Ok(()),
                }
            }
            _ => Ok(()),
        }
    }

    /// Which backend holds it, as stored.
    #[must_use]
    pub fn kind(&self) -> &'static str {
        match self {
            #[cfg(all(windows, feature = "windows-cng"))]
            Self::Cng(key) => match key.provider() {
                CngProvider::Platform => WINDOWS_TPM,
                CngProvider::Software => WINDOWS_SOFTWARE,
            },
            Self::Software(_) => SOFTWARE,
        }
    }

    /// What the host stores to find it again.
    #[must_use]
    pub fn stored_ref(&self) -> StoredRef {
        match self {
            #[cfg(all(windows, feature = "windows-cng"))]
            Self::Cng(key) => StoredRef {
                kind: self.kind().to_owned(),
                secret: None,
                handle: Some(key.name().to_owned()),
            },
            Self::Software(key) => StoredRef {
                kind: SOFTWARE.to_owned(),
                secret: Some(key.export_secret()),
                handle: None,
            },
        }
    }
}

#[cfg(all(windows, feature = "windows-cng"))]
fn cng_provider(kind: &str) -> CngProvider {
    if kind == WINDOWS_TPM {
        CngProvider::Platform
    } else {
        CngProvider::Software
    }
}

impl ProofSigner for NativeKey {
    fn public_jwk(&self) -> &PublicJwk {
        match self {
            #[cfg(all(windows, feature = "windows-cng"))]
            Self::Cng(key) => key.public_jwk(),
            Self::Software(key) => key.public_jwk(),
        }
    }

    fn sign(&self, message: &[u8]) -> impl Future<Output = Result<[u8; 64], KeyError>> {
        let signed = match self {
            #[cfg(all(windows, feature = "windows-cng"))]
            Self::Cng(key) => crate::now(key.sign(message)),
            Self::Software(key) => crate::now(key.sign(message)),
        };
        std::future::ready(signed)
    }

    fn random_id(&self) -> Result<[u8; 16], KeyError> {
        match self {
            #[cfg(all(windows, feature = "windows-cng"))]
            Self::Cng(key) => key.random_id(),
            Self::Software(key) => key.random_id(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    /// The fallback chain: with no TPM (every CI runner) and no CNG at all, the client must still
    /// sign in with the next backend instead of failing, and the first that works wins.
    #[test]
    fn the_first_backend_that_works_wins_and_failures_fall_through() {
        let tried = Cell::new(0);
        let chosen = first_available::<&str>(vec![
            Box::new(|| {
                tried.set(tried.get() + 1);
                Err(KeyError::Unsupported)
            }),
            Box::new(|| {
                tried.set(tried.get() + 1);
                Ok("second")
            }),
            Box::new(|| panic!("tried after one already worked")),
        ]);
        assert_eq!((chosen, tried.get()), (Ok("second"), 2));
        assert_eq!(
            first_available::<()>(vec![
                Box::new(|| Err(KeyError::Unsupported)),
                Box::new(|| Err(KeyError::Random)),
            ]),
            Err(KeyError::Random),
            "the last failure is the one reported"
        );
        assert_eq!(
            first_available::<()>(Vec::new()),
            Err(KeyError::Unsupported)
        );
    }

    #[test]
    fn a_generated_key_is_found_again_from_what_the_host_stores() {
        let key = NativeKey::generate("tessera-keys-native-test").expect("generate");
        let stored = key.stored_ref();
        let restored = NativeKey::restore(&stored)
            .expect("restore")
            .expect("still there");
        assert_eq!(restored.public_jwk(), key.public_jwk());
        NativeKey::delete(&stored).expect("delete");
    }

    #[test]
    fn an_unknown_backend_is_refused() {
        let stored = StoredRef {
            kind: "macos-se".to_owned(),
            secret: None,
            handle: Some("x".to_owned()),
        };
        assert!(matches!(
            NativeKey::restore(&stored),
            Err(KeyError::Malformed)
        ));
    }
}
