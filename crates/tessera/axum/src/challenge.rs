//! The `WWW-Authenticate` challenges a refusal carries (RFC 9449 §7.1, RFC 6750 §3).

use axum::http::HeaderValue;

/// The response header a fresh nonce travels in.
pub const DPOP_NONCE: &str = "dpop-nonce";

/// Why a request's credentials were refused, as the challenge reports it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Challenge {
    /// No usable credentials, or the session ended.
    Unauthorized,
    /// The token is genuine but stale: refresh and retry.
    InvalidToken,
    /// The proof was refused.
    InvalidProof,
    /// Retry with the nonce in [`DPOP_NONCE`].
    UseNonce,
}

/// The `WWW-Authenticate` value for `challenge`.
#[must_use]
pub fn challenge(challenge: Challenge) -> HeaderValue {
    HeaderValue::from_static(match challenge {
        Challenge::Unauthorized => r#"DPoP algs="ES256""#,
        Challenge::InvalidToken => r#"DPoP error="invalid_token", algs="ES256""#,
        Challenge::InvalidProof => r#"DPoP error="invalid_dpop_proof", algs="ES256""#,
        Challenge::UseNonce => r#"DPoP error="use_dpop_nonce""#,
    })
}

#[cfg(test)]
mod tests {
    use super::{Challenge, challenge};

    /// The error codes are RFC 9449's; a client branches on them, so a typo is a broken client.
    #[test]
    fn each_challenge_names_its_rfc_error() {
        let text = |c| challenge(c).to_str().expect("ascii").to_owned();
        assert!(text(Challenge::UseNonce).contains(r#"error="use_dpop_nonce""#));
        assert!(text(Challenge::InvalidProof).contains(r#"error="invalid_dpop_proof""#));
        assert!(text(Challenge::InvalidToken).contains(r#"error="invalid_token""#));
        assert!(!text(Challenge::Unauthorized).contains("error="));
    }
}
