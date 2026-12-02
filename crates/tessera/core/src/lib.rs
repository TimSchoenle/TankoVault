//! The I/O-free core of the tessera session system: the signing-key ring, access-token mint and
//! verify, the in-memory revocation cache that lets a request skip the database, and the
//! decisions a refresh-token rotation makes.
//!
//! Host-agnostic: a host supplies its subject type ([`Subject`]) and its own claims, flattened
//! beside the reserved ones (`ver`, `sub`, `sid`, `uep`, `cnf`, `iat`, `exp`, `jti`). Tokens can
//! be sender-constrained with `DPoP` ([`dpop`]).

mod cache;
mod device;
pub mod dpop;
mod gate;
mod keys;
pub mod opaque;
mod policy;
mod refresh;
mod sessions;
mod subject;
#[cfg(test)]
mod test_executor;
mod token;

pub use cache::{Event, Health, RevocationCache, Verdict};
pub use device::{BrowserFamily, DeviceLabel, OsFamily};
pub use gate::{Admitted, Gate, Presented, Rejection};
pub use keys::{KeyError, KeyRing, MIN_KEY_BYTES};
pub use policy::Policy;
pub use refresh::{Decision, Refusal, SessionState, TokenState, decide};
pub use sessions::{
    Admission, AuditEvent, EndReason, Host, Minted, NewSession, NewToken, SessionError,
    SessionInfo, SessionRow, Sessions, Store, TokenRow,
};
pub use subject::{Subject, valid_ref};
pub use token::{
    AccessClaims, RESERVED_CLAIMS, TOKEN_VERSION, TokenError, Verified, mint,
    reserved_claim_collision, verify,
};
