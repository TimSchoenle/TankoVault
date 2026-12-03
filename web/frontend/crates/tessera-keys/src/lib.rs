//! Proof keys for the tessera session system: [`tessera_client::ProofSigner`] backends, one per
//! place a key can be held.
//!
//! - `web`: a non-extractable `WebCrypto` ECDSA P-256 key, persisted in `IndexedDB` by structured
//!   clone, so script can use it but never read it.
//! - `software`: a P-256 key in process memory, for a native client that stores the scalar in the
//!   OS credential store.

#[cfg(feature = "software")]
mod software;
#[cfg(feature = "web")]
mod web;

#[cfg(feature = "software")]
pub use software::SoftwareKey;
pub use tessera_client::{KeyError, ProofSigner, PublicJwk};
#[cfg(feature = "web")]
pub use web::{WebKey, DATABASE};
