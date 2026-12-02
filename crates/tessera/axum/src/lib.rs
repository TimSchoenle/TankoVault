//! The HTTP side of the tessera session system: authenticating a request once in a middleware,
//! the extractor handlers take, the refresh cookie's rules, reading the credential headers, the
//! `WWW-Authenticate` challenges, and the coarse device label taken from a user agent.

mod authenticate;
mod challenge;
mod cookie;
mod device;
mod headers;

pub use authenticate::{Authenticated, Authenticator, Outcome, Refusal, authenticate};
pub use challenge::{Challenge, DPOP_NONCE, challenge};
pub use cookie::RefreshCookie;
pub use device::classify;
pub use headers::{Credentials, DPOP, HeaderError, Scheme, credentials, dpop_proof};
