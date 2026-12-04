//! Owns the opaque handles behind refresh tokens and the other single-use links. Access tokens
//! belong to the session system (`tessera-core`).

use secrecy::SecretString;

/// Generates a fresh opaque refresh token.
///
/// The raw value goes to the client in an httpOnly cookie, and only its hash is persisted. It
/// outlives an access token by weeks, so it is the more valuable of the two to leak.
#[must_use]
pub fn generate_refresh_token() -> SecretString {
    tessera_core::opaque::generate_handle()
}

/// Returns the hex SHA-256 of a refresh token, the only form stored server-side.
///
/// Delegates to [`tessera_core::opaque::hash_handle`]: every opaque credential must share one stored
/// encoding, so there is exactly one implementation of it.
#[must_use]
pub fn hash_refresh_token(raw: &SecretString) -> String {
    tessera_core::opaque::hash_handle(raw)
}

#[cfg(test)]
mod tests {
    use super::*;
    use secrecy::ExposeSecret as _;

    #[test]
    fn refresh_token_hash_is_stable_and_hides_raw() {
        let raw = generate_refresh_token();
        assert_eq!(hash_refresh_token(&raw), hash_refresh_token(&raw));
        assert_ne!(hash_refresh_token(&raw), raw.expose_secret());
        assert_eq!(hash_refresh_token(&raw).len(), 64); // 32 bytes hex
    }

    /// A refresh token may not be printable: `secrecy`'s `Debug` renders the type, never the
    /// value.
    #[test]
    fn a_refresh_token_is_redacted_in_debug() {
        let refresh = generate_refresh_token();
        assert!(format!("{refresh:?}").contains("REDACTED"));
        assert!(!format!("{refresh:?}").contains(refresh.expose_secret()));
    }
}
