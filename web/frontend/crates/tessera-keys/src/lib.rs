//! Proof keys for the tessera session system: [`tessera_client::ProofSigner`] backends, one per
//! place a key can be held.
//!
//! - `web`: a non-extractable `WebCrypto` ECDSA P-256 key, persisted in `IndexedDB` by structured
//!   clone, so script can use it but never read it.
//! - `software`: a P-256 key in process memory, for a native client that stores the scalar in the
//!   OS credential store; [`NativeKey`] picks it when nothing better is there.
//! - `windows-cng`: a non-exportable Windows CNG key, on the TPM where there is one. The crate's
//!   only `unsafe` is `NCrypt`'s FFI, confined to its module.

#[cfg(feature = "software")]
mod native;
#[cfg(feature = "software")]
mod software;
#[cfg(feature = "web")]
mod web;
#[cfg(all(windows, feature = "windows-cng"))]
mod windows;

#[cfg(feature = "software")]
pub use native::{first_available, Attempt, NativeKey, StoredRef};
#[cfg(feature = "software")]
pub use software::SoftwareKey;
pub use tessera_client::{KeyError, ProofSigner, PublicJwk};
#[cfg(feature = "web")]
pub use web::{WebKey, DATABASE};
#[cfg(all(windows, feature = "windows-cng"))]
pub use windows::{CngKey, CngProvider};

/// Polls a future that completes at once, as every native signer's does.
#[cfg(feature = "software")]
pub(crate) fn now<T>(future: impl std::future::Future<Output = T>) -> T {
    use std::task::{Context, Poll, Waker};
    match std::pin::pin!(future).poll(&mut Context::from_waker(Waker::noop())) {
        Poll::Ready(output) => output,
        // Unreachable: native signing is synchronous behind its future.
        Poll::Pending => unreachable!("a native signer suspended"),
    }
}
