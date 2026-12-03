//! How a refresh token travels: a cookie for browsers, a header for native, mobile and command-line
//! clients that keep no cookie jar.

use crate::cookie::RefreshCookie;
use axum::http::{HeaderMap, HeaderName};
use axum_extra::extract::cookie::{Cookie, CookieJar};
use secrecy::{ExposeSecret as _, SecretString};
use tessera_core::Minted;

/// The header a native client presents its refresh token in, unless the host names another.
pub const DEFAULT_REFRESH_HEADER: &str = "refresh-token";

/// Why a refresh token could not be read or delivered over a transport.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum TransportError {
    /// The configured header name is not a valid header name.
    #[error("the refresh header name is not a valid header name")]
    HeaderName,
    /// The header appears more than once, or is not text.
    #[error("the refresh header is repeated or malformed")]
    Malformed,
    /// A header-transported refresh token came without a `DPoP` proof.
    #[error("a refresh token sent in a header needs a DPoP proof")]
    ProofRequired,
    /// The session is not bound to a key, so its refresh token may not leave in a body.
    #[error("a refresh token is delivered in a body only to a session bound to a DPoP key")]
    Unbound,
}

/// The header a refresh token travels in for clients without a cookie jar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RefreshHeader {
    name: HeaderName,
}

impl RefreshHeader {
    /// The header named `name`.
    ///
    /// # Errors
    /// [`TransportError::HeaderName`] when `name` is not a valid header name.
    pub fn new(name: &str) -> Result<Self, TransportError> {
        HeaderName::from_bytes(name.as_bytes())
            .map(|name| Self { name })
            .map_err(|_| TransportError::HeaderName)
    }

    /// Its name.
    #[must_use]
    pub fn name(&self) -> &HeaderName {
        &self.name
    }
}

impl Default for RefreshHeader {
    fn default() -> Self {
        Self {
            name: HeaderName::from_static(DEFAULT_REFRESH_HEADER),
        }
    }
}

/// A refresh token on its way to the client.
#[derive(Debug)]
pub enum Delivery {
    /// A `Set-Cookie` for the response.
    Cookie(Cookie<'static>),
    /// The value the host puts in its JSON body.
    Body(SecretString),
}

/// How a deployment's clients present and receive their refresh tokens.
///
/// **A header-transported token is only ever paired with a `DPoP` key.** A cookie is
/// `HttpOnly`, so script cannot read it; a header value is held by the client's own code, and
/// anything that reads that code's memory or logs reads the token too. So a header-borne token is
/// accepted only with a proof, which makes the refresh need the key as well, and it is delivered
/// only to a session bound to a key, so a copied token is useless without it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RefreshTransport {
    /// A cookie, for browsers.
    Cookie(RefreshCookie),
    /// A request header and a body field, for native clients.
    Header(RefreshHeader),
}

impl RefreshTransport {
    /// The refresh token the request presents, if any; `proof_jkt` is the thumbprint of the key
    /// the request's `DPoP` proof was verified with.
    ///
    /// # Errors
    /// [`TransportError::ProofRequired`] for a header-transported token without a verified proof,
    /// and [`TransportError::Malformed`] for a repeated or non-text header.
    pub fn read(
        &self,
        headers: &HeaderMap,
        proof_jkt: Option<&str>,
    ) -> Result<Option<SecretString>, TransportError> {
        match self {
            Self::Cookie(cookie) => Ok(cookie.read(&CookieJar::from_headers(headers))),
            Self::Header(header) => {
                let mut values = headers.get_all(header.name()).iter();
                let Some(value) = values.next() else {
                    return Ok(None);
                };
                if values.next().is_some() {
                    return Err(TransportError::Malformed);
                }
                let value = value.to_str().map_err(|_| TransportError::Malformed)?;
                if proof_jkt.is_none() {
                    return Err(TransportError::ProofRequired);
                }
                Ok(Some(SecretString::from(value)))
            }
        }
    }

    /// How `minted`'s refresh token goes back to the client.
    ///
    /// # Errors
    /// [`TransportError::Unbound`] when the header transport would hand a session that is bound to
    /// no key its token in a body.
    pub fn deliver(&self, minted: &Minted) -> Result<Delivery, TransportError> {
        match self {
            Self::Cookie(cookie) => Ok(Delivery::Cookie(
                cookie.build(&minted.refresh, minted.refresh_max_age),
            )),
            Self::Header(_) if minted.jkt.is_none() => Err(TransportError::Unbound),
            // Deliberate unwrapping into a fresh secret: the body is where this token goes.
            Self::Header(_) => Ok(Delivery::Body(SecretString::from(
                minted.refresh.expose_secret(),
            ))),
        }
    }

    /// The `Set-Cookie` that clears the client's copy at sign-out; `None` for the header
    /// transport, whose client discards its own.
    #[must_use]
    pub fn clear(&self) -> Option<Cookie<'static>> {
        match self {
            Self::Cookie(cookie) => Some(cookie.removal()),
            Self::Header(_) => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        DEFAULT_REFRESH_HEADER, Delivery, RefreshHeader, RefreshTransport, TransportError,
    };
    use crate::cookie::RefreshCookie;
    use axum::http::{HeaderMap, HeaderValue, header::COOKIE};
    use secrecy::{ExposeSecret as _, SecretString};
    use tessera_core::Minted;
    use time::Duration;
    use uuid::Uuid;

    fn minted(jkt: Option<&str>) -> Minted {
        Minted {
            access: SecretString::from("access"),
            expires_in: Duration::minutes(30),
            refresh: SecretString::from("refresh-value"),
            refresh_max_age: Duration::days(30),
            session: Uuid::nil(),
            jkt: jkt.map(str::to_owned),
        }
    }

    fn headers(name: &str, value: &str) -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert(
            axum::http::HeaderName::from_bytes(name.as_bytes()).expect("name"),
            HeaderValue::from_str(value).expect("value"),
        );
        headers
    }

    /// A refresh token in a header works only together with a `DPoP` proof, and leaves only to a
    /// session bound to a key.
    ///
    /// The bug this pins: a header-borne token, which the client's own code holds and can leak,
    /// would otherwise be a bearer credential that renews a session on its own.
    #[test]
    fn a_header_refresh_token_is_paired_with_a_dpop_key_both_ways() {
        let transport = RefreshTransport::Header(RefreshHeader::default());
        let presented = headers(DEFAULT_REFRESH_HEADER, "refresh-value");
        assert_eq!(
            transport.read(&presented, None).map(|t| t.is_some()),
            Err(TransportError::ProofRequired)
        );
        let read = transport
            .read(&presented, Some("a-thumbprint"))
            .expect("read")
            .expect("present");
        assert_eq!(read.expose_secret(), "refresh-value");

        assert!(matches!(
            transport.deliver(&minted(None)),
            Err(TransportError::Unbound)
        ));
        match transport.deliver(&minted(Some("a-thumbprint"))) {
            Ok(Delivery::Body(token)) => assert_eq!(token.expose_secret(), "refresh-value"),
            other => panic!("expected a body delivery, got {other:?}"),
        }
        assert!(transport.clear().is_none());
    }

    #[test]
    fn a_repeated_refresh_header_is_refused() {
        let transport = RefreshTransport::Header(RefreshHeader::default());
        let mut presented = headers(DEFAULT_REFRESH_HEADER, "one");
        presented.append(DEFAULT_REFRESH_HEADER, HeaderValue::from_static("two"));
        assert_eq!(
            transport
                .read(&presented, Some("a-thumbprint"))
                .map(|t| t.is_some()),
            Err(TransportError::Malformed)
        );
    }

    #[test]
    fn the_cookie_transport_reads_and_sets_the_configured_cookie() {
        let cookie = RefreshCookie::default();
        let transport = RefreshTransport::Cookie(cookie.clone());
        let presented = headers(COOKIE.as_str(), "__Host-refresh_token=refresh-value");
        let read = transport
            .read(&presented, None)
            .expect("read")
            .expect("present");
        assert_eq!(read.expose_secret(), "refresh-value");
        match transport.deliver(&minted(None)) {
            Ok(Delivery::Cookie(set)) => {
                assert_eq!(set.name(), cookie.name());
                assert_eq!(set.value(), "refresh-value");
            }
            other => panic!("expected a cookie delivery, got {other:?}"),
        }
        assert!(transport.clear().is_some());
    }

    #[test]
    fn a_configured_header_name_is_validated() {
        assert_eq!(
            RefreshHeader::new("not a header"),
            Err(TransportError::HeaderName)
        );
        let header = RefreshHeader::new("x-session-renewal").expect("valid");
        assert_eq!(header.name().as_str(), "x-session-renewal");
    }
}
