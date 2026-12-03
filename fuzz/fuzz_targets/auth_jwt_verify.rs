//! Owns the fuzz target that exercises `tessera_core::verify`, the signature and claims check
//! behind every access token the API admits: a string that gets past it is a principal.
//! `jsonwebtoken` parses the token; what this target covers is what the session system adds
//! around it: the key chosen by `kid` among held keys only, the algorithm taken from that key and
//! never from the header, the required `typ`, `iss` and `aud`, and the classification of an
//! expired token as stale.
//!
//! # Oracle
//! 1. No panic, over arbitrary UTF-8.
//! 2. A token that verifies carries `alg: EdDSA` and `typ: at+jwt` in its own header: the defence
//!    against JWT algorithm-confusion (swap `alg` for `none` or a symmetric algorithm keyed with
//!    the public key), checked via `decode_header` so a disagreement between what verified and
//!    what the header says fails here.
//! 3. A token that verifies under one key does not verify under another, nor for another
//!    audience.
//!
//! # Seeds
//! `seeds/auth_jwt_verify/` holds malformed and mis-signed tokens (algorithm swapped, signature
//! stripped, payload edited unsigned). None verifies; they keep the header and signature parse
//! reachable.

#![no_main]

use jsonwebtoken::{Algorithm, decode_header};
use libfuzzer_sys::fuzz_target;
use secrecy::SecretSlice;
use std::sync::{Arc, LazyLock};
use tessera_core::{Ed25519Signer, Rotation, TokenKeys, TokenProfile, Verified, verify};
use time::{Duration, OffsetDateTime};

/// The PKCS#8 DER prefix of an Ed25519 private key; the 32-byte seed follows it.
const PKCS8_ED25519_PREFIX: [u8; 16] = [
    0x30, 0x2e, 0x02, 0x01, 0x00, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x04, 0x22, 0x04, 0x20,
];

/// Keys for a fixed seed: a fuzzing constant that seals nothing.
fn keys(seed: u8, audience: &str) -> TokenKeys {
    let mut der = PKCS8_ED25519_PREFIX.to_vec();
    der.extend_from_slice(&[seed; 32]);
    let signer = Ed25519Signer::from_pkcs8_der(&SecretSlice::from(der)).expect("fixed key");
    TokenKeys::signing(
        TokenProfile {
            issuer: "https://fuzz.example".to_owned(),
            audience: audience.to_owned(),
        },
        Arc::new(signer),
        Rotation::default(),
    )
    .expect("fixed profile")
}

/// The keys under test, built once per process to keep them out of the hot loop.
static KEYS: LazyLock<TokenKeys> = LazyLock::new(|| keys(7, "tankovault-api"));
/// Another key, same profile. Only its difference from [`KEYS`] matters.
static OTHER_KEY: LazyLock<TokenKeys> = LazyLock::new(|| keys(9, "tankovault-api"));
/// The same key for another audience.
static OTHER_AUDIENCE: LazyLock<TokenKeys> = LazyLock::new(|| keys(7, "another-service"));

fuzz_target!(|data: &str| {
    let now = OffsetDateTime::now_utc();
    let leeway = Duration::seconds(30);
    let Ok(verified) = verify::<serde_json::Value>(&KEYS, data, leeway, now) else {
        // The common outcome, and still worth reaching: it walks the header/signature parse.
        return;
    };

    // (2) The algorithm and type are pinned, not read from the token.
    match decode_header(data) {
        Ok(header) => {
            assert_eq!(
                header.alg,
                Algorithm::EdDSA,
                "a token verified while its own header declared {:?}",
                header.alg
            );
            assert_eq!(header.typ.as_deref(), Some("at+jwt"));
        }
        Err(e) => panic!("a token verified but its header does not parse: {e}"),
    }

    // (3) The signature is over this key, for this audience, and no other.
    assert!(
        verify::<serde_json::Value>(&OTHER_KEY, data, leeway, now).is_err(),
        "a token verified under two different keys"
    );
    assert!(
        verify::<serde_json::Value>(&OTHER_AUDIENCE, data, leeway, now).is_err(),
        "a token verified for two different audiences"
    );
    let _ = matches!(verified, Verified::Current(_));
});
