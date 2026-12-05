//! The token endpoint's answer: the JSON body, and the refresh cookie when the transport sets one.

use axum_extra::extract::cookie::Cookie;
use secrecy::{ExposeSecret as _, SecretString};
use serde::Serialize;
use tessera_core::Minted;

use crate::transport::{Delivery, RefreshTransport, TransportError};

/// A token response body (RFC 6749 §5.1).
///
/// `token_type` is [`Minted::token_type`], never a literal, so a client can detect a downgrade to
/// an unbound token (RFC 9449 §5).
#[derive(Debug, Serialize)]
pub struct TokenResponse {
    /// The access token.
    #[serde(serialize_with = "expose")]
    pub access_token: SecretString,
    /// `DPoP` for a bound token, `Bearer` for an unbound one.
    pub token_type: &'static str,
    /// The access token's lifetime in seconds.
    pub expires_in: i64,
    /// The refresh token, only under [`RefreshTransport::Header`].
    #[serde(
        serialize_with = "expose_some",
        skip_serializing_if = "Option::is_none"
    )]
    pub refresh_token: Option<SecretString>,
}

impl TokenResponse {
    /// The answer to `minted` over `transport`: the body, and the `Set-Cookie` the cookie
    /// transport adds to the response.
    ///
    /// # Errors
    /// [`TransportError::Unbound`] when the header transport would put an unbound session's
    /// refresh token in a body.
    pub fn issue(
        minted: Minted,
        transport: &RefreshTransport,
    ) -> Result<(Self, Option<Cookie<'static>>), TransportError> {
        let (cookie, refresh_token) = match transport.deliver(&minted)? {
            Delivery::Cookie(cookie) => (Some(cookie), None),
            Delivery::Body(token) => (None, Some(token)),
        };
        Ok((
            Self {
                token_type: minted.token_type().as_str(),
                expires_in: minted.expires_in.whole_seconds(),
                access_token: minted.access,
                refresh_token,
            },
            cookie,
        ))
    }
}

// The one place these tokens leave their `SecretString`: onto the wire, to their holder.
fn expose<S: serde::Serializer>(secret: &SecretString, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(secret.expose_secret())
}

#[expect(
    clippy::ref_option,
    reason = "serde's `serialize_with` passes the field by reference"
)]
fn expose_some<S: serde::Serializer>(
    secret: &Option<SecretString>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    match secret {
        Some(secret) => serializer.serialize_str(secret.expose_secret()),
        None => serializer.serialize_none(),
    }
}

#[cfg(test)]
mod tests {
    use super::TokenResponse;
    use crate::cookie::RefreshCookie;
    use crate::transport::{RefreshHeader, RefreshTransport};
    use secrecy::SecretString;
    use tessera_core::Minted;
    use time::Duration;
    use uuid::Uuid;

    fn minted(jkt: Option<&str>) -> Minted {
        Minted {
            access: SecretString::from("access"),
            expires_in: Duration::minutes(15),
            refresh: SecretString::from("refresh-value"),
            refresh_max_age: Duration::days(30),
            session: Uuid::nil(),
            jkt: jkt.map(str::to_owned),
        }
    }

    /// The body says `Bearer` for an unbound session, whatever the host would have assumed.
    ///
    /// The bug this pins: a token response that announced `DPoP` from a literal hid a downgrade
    /// to an unbound token from the client (RFC 9449 §5).
    #[test]
    fn the_body_announces_the_binding_the_token_has() {
        let transport = RefreshTransport::Cookie(RefreshCookie::default());
        let (bound, cookie) = TokenResponse::issue(minted(Some("jkt")), &transport).expect("bound");
        assert!(cookie.is_some(), "the cookie transport sets the cookie");
        let body = serde_json::to_value(&bound).expect("serialises");
        assert_eq!(body["token_type"], "DPoP");
        assert_eq!(body["access_token"], "access");
        assert_eq!(body["expires_in"], 900);
        assert!(
            body.get("refresh_token").is_none(),
            "a cookie token stays out of the body"
        );

        let (unbound, _) = TokenResponse::issue(minted(None), &transport).expect("unbound");
        assert_eq!(
            serde_json::to_value(&unbound).expect("serialises")["token_type"],
            "Bearer"
        );
    }

    /// The header transport puts the refresh token in the body and sets no cookie.
    #[test]
    fn the_header_transport_answers_in_the_body() {
        let transport = RefreshTransport::Header(RefreshHeader::default());
        let (body, cookie) = TokenResponse::issue(minted(Some("jkt")), &transport).expect("bound");
        assert!(cookie.is_none());
        let body = serde_json::to_value(&body).expect("serialises");
        assert_eq!(body["refresh_token"], "refresh-value");
    }
}
