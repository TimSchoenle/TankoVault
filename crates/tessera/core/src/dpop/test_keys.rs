//! Throwaway P-256 keys for the tests (generated for this purpose; they protect nothing), and a
//! shared replay guard in memory.

use super::jti::ReplayGuard;
use super::key::ProofKey;
use base64::Engine as _;

const KEY_A: &str = "MIGHAgEAMBMGByqGSM49AgEGCCqGSM49AwEHBG0wawIBAQQgo/bg2K0F/NAbYH5esUsjRn9eEHtwj5bjmUCPKY1XtwihRANCAARA8CQxf9TtU0MNXuKmpFMbYa6CF7NBrYsx4GY0fmOCAGLhQWlIf4GUJlgD3NJe8q89wTLfFTptFp0rwLnCtDHF";
const KEY_B: &str = "MIGHAgEAMBMGByqGSM49AgEGCCqGSM49AwEHBG0wawIBAQQgI+nMdASBt/qh+DPwkRD9S2zDJRMko5bD/BtRTYBj2M2hRANCAAT4JfO4CO+M8YYAYyGvSKEUFRcPu12k9231m8x8VwcNTiO6Yaaeuu8t3ZJbeTnQEk6Y+31P9l31V0XS12ekHU7J";

fn load(der_base64: &str) -> ProofKey {
    let der = base64::engine::general_purpose::STANDARD
        .decode(der_base64)
        .expect("test key decodes");
    ProofKey::from_pkcs8_der(&der).expect("test key loads")
}

pub(crate) fn key_a() -> ProofKey {
    load(KEY_A)
}

pub(crate) fn key_b() -> ProofKey {
    load(KEY_B)
}

/// A shared guard in memory, or one whose store is down.
#[derive(Default)]
pub(crate) struct TestGuard {
    pub(crate) claimed: std::sync::Mutex<std::collections::HashSet<[u8; 32]>>,
    pub(crate) down: bool,
}

/// The error of a guard that is down.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
#[error("the guard is down")]
pub(crate) struct Down;

impl ReplayGuard for TestGuard {
    type Error = Down;

    fn claim(
        &self,
        key: [u8; 32],
        _expires_at: time::OffsetDateTime,
    ) -> impl std::future::Future<Output = Result<bool, Down>> + Send {
        std::future::ready(if self.down {
            Err(Down)
        } else {
            Ok(self.claimed.lock().expect("lock").insert(key))
        })
    }
}
