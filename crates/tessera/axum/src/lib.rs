//! The axum side of the tessera session system: the extractor handlers take, the token response,
//! the refresh cookie's rules, the refresh transports for browsers and for native clients, and the
//! coarse device label taken from a user agent. The framework-neutral pieces (the authenticating
//! layer, the credential headers, the challenges) live in `tessera-tower` and are re-exported here.

mod authenticate;
mod cookie;
mod device;
mod token;
mod transport;

pub use authenticate::{Authenticated, Rejected};
pub use cookie::{CookieError, RefreshCookie};
pub use device::classify;
pub use tessera_tower::{
    AuthLayer, AuthService, Authenticator, Challenge, Credentials, DEFAULT_PROOF_MEMORY, DPOP,
    DPOP_NONCE, HeaderError, Outcome, ProofRefused, Refusal, Scheme, challenge, credentials,
    dpop_proof,
};
pub use token::TokenResponse;
pub use transport::{
    DEFAULT_REFRESH_HEADER, Delivery, RefreshHeader, RefreshTransport, TransportError,
};
