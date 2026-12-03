//! Owns reading claims out of an access token.
//!
//! Every decode here is **unverified**: the payload segment is base64-decoded and parsed,
//! and the signature is ignored. That is safe because nothing security-relevant hangs off it,
//! and it is safe *by construction* instead of by care: the token carries no authorization
//! claims at all (see `tankovault_auth::AccessClaims`). What is left is a display name
//! and an expiry, which decide who to greet and when to schedule the next silent refresh.
//! Forging either buys nothing.

use base64::Engine;
use serde_json::Value;

/// Decodes a JWT's payload segment. `None` for anything that isn't a well-formed,
/// base64url-encoded JSON object in the second dot-separated position.
fn payload(token: &str) -> Option<Value> {
    let encoded = token.split('.').nth(1)?;
    let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(encoded)
        .ok()?;
    serde_json::from_slice(&bytes).ok()
}

/// A human-facing display name: the first of `username`, `name`, `sub` that carries a
/// non-blank string.
pub(crate) fn username(token: &str) -> Option<String> {
    let claims = payload(token)?;
    ["username", "name", "sub"]
        .iter()
        .find_map(|key| {
            // Must filter blanks inside the search: after it, an empty `username` claim would
            // swallow the lookup instead of falling through to `sub`.
            claims
                .get(*key)
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|name| !name.is_empty())
        })
        .map(str::to_owned)
}

/// The `sub` claim: which account the token speaks for, unchanged across renewals.
pub(crate) fn subject(token: &str) -> Option<String> {
    payload(token)?
        .get("sub")
        .and_then(Value::as_str)
        .map(str::to_owned)
}

/// The `sid` claim: which server session the token belongs to, unchanged across renewals.
pub(crate) fn session_id(token: &str) -> Option<String> {
    payload(token)?
        .get("sid")
        .and_then(Value::as_str)
        .map(str::to_owned)
}

/// Whether session id `a` was minted after `b`. Session ids are `UUIDv7`, whose byte order is
/// their mint order, and the hyphenated hex form keeps that order.
pub(crate) fn newer_session(a: &str, b: &str) -> bool {
    a.to_ascii_lowercase() > b.to_ascii_lowercase()
}

/// The `exp` claim as unix seconds.
pub(crate) fn expires_at(token: &str) -> Option<i64> {
    payload(token)?.get("exp").and_then(Value::as_i64)
}

/// The `iat` claim as unix seconds.
pub(crate) fn issued_at(token: &str) -> Option<i64> {
    payload(token)?.get("iat").and_then(Value::as_i64)
}

/// The thumbprint of the proof key the token is bound to (`cnf.jkt`, RFC 9449 §6), if any.
///
/// Read unverified like everything here: it only picks the `Authorization` scheme and which key
/// signs, and the server checks both against the token it verifies.
pub(crate) fn bound_thumbprint(token: &str) -> Option<String> {
    payload(token)?
        .get("cnf")?
        .get("jkt")
        .and_then(Value::as_str)
        .map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::Engine;

    /// Builds an unsigned token whose payload is `claims`. The signature segment is junk on
    /// purpose: these decoders must not care.
    fn token(claims: &str) -> String {
        let payload = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(claims);
        format!("header.{payload}.signature")
    }

    #[test]
    fn reads_claims_from_a_well_formed_token() {
        let t = token(r#"{"username":"kaz","iat":1699999100,"exp":1700000000}"#);
        assert_eq!(username(&t).as_deref(), Some("kaz"));
        assert_eq!(expires_at(&t), Some(1_700_000_000));
        assert_eq!(issued_at(&t), Some(1_699_999_100));
    }

    /// A bound token sent as `Bearer`, or an unbound one as `DPoP`, is refused; the scheme
    /// follows the token's own `cnf.jkt`.
    #[test]
    fn reads_the_bound_key_thumbprint() {
        assert_eq!(
            bound_thumbprint(&token(r#"{"sub":"x","cnf":{"jkt":"abc"}}"#)).as_deref(),
            Some("abc")
        );
        assert_eq!(bound_thumbprint(&token(r#"{"sub":"x"}"#)), None);
        assert_eq!(
            bound_thumbprint(&token(r#"{"cnf":{"x5t#S256":"y"}}"#)),
            None
        );
        assert_eq!(bound_thumbprint("garbage"), None);
    }

    #[test]
    fn prefers_username_then_name_then_sub() {
        assert_eq!(
            username(&token(r#"{"name":"Kaz","sub":"uuid"}"#)).as_deref(),
            Some("Kaz")
        );
        assert_eq!(
            username(&token(r#"{"sub":"uuid"}"#)).as_deref(),
            Some("uuid")
        );
    }

    #[test]
    fn ignores_blank_display_names() {
        assert_eq!(
            username(&token(r#"{"username":"   ","sub":"x"}"#)).as_deref(),
            Some("x")
        );
    }

    #[test]
    fn the_subject_is_read_from_sub_alone() {
        assert_eq!(
            subject(&token(r#"{"username":"kaz","sub":"uuid"}"#)).as_deref(),
            Some("uuid")
        );
        assert_eq!(subject(&token(r#"{"username":"kaz"}"#)), None);
    }

    #[test]
    fn malformed_tokens_decode_to_nothing_rather_than_panicking() {
        for bad in ["", "not-a-jwt", "a.!!!.c", "a.eyJib2d1cw.c"] {
            assert!(username(bad).is_none());
            assert!(subject(bad).is_none());
            assert!(expires_at(bad).is_none());
            assert!(issued_at(bad).is_none());
        }
    }
}
