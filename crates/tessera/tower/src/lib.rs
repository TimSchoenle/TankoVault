//! The framework-neutral HTTP side of the tessera session system: a tower layer that
//! authenticates a request once and leaves its [`Outcome`] in the request's extensions, the
//! credential headers, and the `WWW-Authenticate` challenges a refusal carries.

mod authenticate;
mod challenge;
mod headers;
mod layer;

pub use authenticate::{Authenticator, DEFAULT_PROOF_MEMORY, Outcome, ProofRefused, Refusal};
pub use challenge::{Challenge, DPOP_NONCE, challenge};
pub use headers::{Credentials, DPOP, HeaderError, Scheme, credentials, dpop_proof};
pub use layer::{AuthLayer, AuthService};
