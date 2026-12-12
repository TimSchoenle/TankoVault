//! Hand-written request signing for the generated [`Client`], which carries a
//! [`Signer`] as its inner type.
//!
//! With a signer attached, every request is handed to it just before it is sent, so each attempt
//! (a retry included) carries a proof of its own, and every response's headers are reported back
//! for the `DPoP-Nonce` and `Date` a proof depends on (RFC 9449). A token the server refuses as
//! stale is renewed through the signer and the request sent once more. Without a signer the client
//! sends exactly what it sent before signing existed.

use crate::Client;
use progenitor_client::{ClientHooks, ClientInfo, Error, OperationInfo};
use reqwest::header::{AUTHORIZATION, HeaderMap, HeaderName, HeaderValue, WWW_AUTHENTICATE};
use std::fmt;
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;

/// The header a proof travels in.
pub const DPOP: HeaderName = HeaderName::from_static("dpop");

/// The response header carrying the nonce the next proof must include.
pub const DPOP_NONCE: HeaderName = HeaderName::from_static("dpop-nonce");

/// What a signer is told about the request it signs.
#[derive(Debug)]
pub struct SignRequest<'a> {
    /// The operation's id in `openapi.json`, for a signer that treats sign-in calls specially.
    pub operation_id: &'static str,
    /// The request method: the proof's `htm`.
    pub method: &'a reqwest::Method,
    /// The request URI without its query and fragment: the proof's `htu`.
    pub htu: &'a str,
}

/// The headers a signer adds to one request.
#[derive(Default)]
pub struct SignedHeaders {
    /// Replaces the client's default `Authorization` (a bound token goes as `DPoP <token>`).
    pub authorization: Option<HeaderValue>,
    /// The `DPoP` proof.
    pub proof: Option<HeaderValue>,
}

// Hand-written: both values are credentials.
impl fmt::Debug for SignedHeaders {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SignedHeaders")
            .field(
                "authorization",
                &self.authorization.as_ref().map(|_| "[redacted]"),
            )
            .field("proof", &self.proof.as_ref().map(|_| "[redacted]"))
            .finish()
    }
}

/// Why a request could not be signed; the call fails with [`Error::Custom`] carrying it.
#[derive(Debug)]
pub struct SignError(pub String);

/// The future [`RequestSigner::sign`] returns. Not `Send`: the browser's `WebCrypto` is not.
pub type SignFuture<'a> = Pin<Box<dyn Future<Output = Result<SignedHeaders, SignError>> + 'a>>;

/// The future [`RequestSigner::renew`] returns.
pub type RenewFuture<'a> = Pin<Box<dyn Future<Output = bool> + 'a>>;

/// Signs requests and learns from responses.
pub trait RequestSigner {
    /// The headers to add to `request`, built fresh for this attempt.
    fn sign<'a>(&'a self, request: SignRequest<'a>) -> SignFuture<'a>;

    /// Called with every response's headers, error responses included.
    fn observe(&self, headers: &HeaderMap);

    /// Called once after the server refused the access token a request carried as stale:
    /// whether a new token for the same session is now in place for the next [`Self::sign`].
    fn renew(&self) -> RenewFuture<'_>;
}

/// The generated client's inner value: a request signer, or none.
#[derive(Clone, Default)]
pub struct Signer(Option<Rc<dyn RequestSigner>>);

impl Signer {
    /// No signing: requests go out exactly as the client builds them.
    pub fn none() -> Self {
        Self(None)
    }

    /// Signs every request through `signer`.
    pub fn new(signer: Rc<dyn RequestSigner>) -> Self {
        Self(Some(signer))
    }

    fn get(&self) -> Option<&dyn RequestSigner> {
        self.0.as_deref()
    }
}

// Hand-written so a signer's state, which holds keys and tokens, can never reach a log.
impl fmt::Debug for Signer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(if self.0.is_some() {
            "Signer(attached)"
        } else {
            "Signer(none)"
        })
    }
}

impl ClientHooks<Signer> for Client {
    async fn pre<E>(
        &self,
        request: &mut reqwest::Request,
        info: &OperationInfo,
    ) -> Result<(), Error<E>> {
        match self.inner().get() {
            Some(signer) => apply(signer, request, info.operation_id)
                .await
                .map_err(|SignError(reason)| Error::Custom(reason)),
            None => Ok(()),
        }
    }

    /// Sends the request, retrying a `DPoP` challenge with a new proof, and once more with a
    /// renewed token when the server refused the one it carried as stale. Never more than once.
    ///
    /// Here rather than at each call site: every outstanding token goes stale when a claim it
    /// carries changes (a setting, a permission, a second factor), so any call can meet one.
    async fn exec(
        &self,
        request: reqwest::Request,
        info: &OperationInfo,
    ) -> reqwest::Result<reqwest::Response> {
        let Some(signer) = self.inner().get() else {
            return self.client().execute(request).await;
        };
        let renewal = request.try_clone();
        let response = send_signed(self, signer, request, info).await?;
        let Some(mut retry) =
            renewal.filter(|_| refuses_the_token(response.status(), response.headers()))
        else {
            return Ok(response);
        };
        signer.observe(response.headers());
        if !signer.renew().await || apply(signer, &mut retry, info.operation_id).await.is_err() {
            return Ok(response);
        }
        send_signed(self, signer, retry, info).await
    }

    async fn post<E>(
        &self,
        result: &reqwest::Result<reqwest::Response>,
        _info: &OperationInfo,
    ) -> Result<(), Error<E>> {
        if let (Some(signer), Ok(response)) = (self.inner().get(), result) {
            signer.observe(response.headers());
        }
        Ok(())
    }
}

/// Sends a signed request, and once more with a new proof when the server answered with a `DPoP`
/// challenge that a new proof can satisfy: a nonce it wants, or a proof it refused, which after a
/// clock resync from the answer's `Date` may succeed. Never more than once.
async fn send_signed(
    client: &Client,
    signer: &dyn RequestSigner,
    request: reqwest::Request,
    info: &OperationInfo,
) -> reqwest::Result<reqwest::Response> {
    let signed = request.headers().contains_key(DPOP);
    let retry = request.try_clone();
    let response = client.client().execute(request).await?;
    let Some(mut retry) =
        retry.filter(|_| signed && wants_new_proof(response.status(), response.headers()))
    else {
        return Ok(response);
    };
    signer.observe(response.headers());
    if apply(signer, &mut retry, info.operation_id).await.is_err() {
        return Ok(response);
    }
    client.client().execute(retry).await
}

/// Signs `request` through `signer` and sets what it returned.
async fn apply(
    signer: &dyn RequestSigner,
    request: &mut reqwest::Request,
    operation_id: &'static str,
) -> Result<(), SignError> {
    let method = request.method().clone();
    let mut htu = request.url().clone();
    htu.set_query(None);
    htu.set_fragment(None);
    let signed = signer
        .sign(SignRequest {
            operation_id,
            method: &method,
            htu: htu.as_str(),
        })
        .await?;
    set_signed(request.headers_mut(), signed);
    Ok(())
}

/// Sets what a signer returned, marked sensitive so `Debug` output of the request redacts it.
fn set_signed(headers: &mut HeaderMap, signed: SignedHeaders) {
    for (name, value) in [(AUTHORIZATION, signed.authorization), (DPOP, signed.proof)] {
        if let Some(mut value) = value {
            value.set_sensitive(true);
            headers.insert(name, value);
        }
    }
}

/// Whether a response is a `401` whose `DPoP` challenge a freshly signed proof can answer.
fn wants_new_proof(status: reqwest::StatusCode, headers: &HeaderMap) -> bool {
    status == reqwest::StatusCode::UNAUTHORIZED
        && headers
            .get_all(WWW_AUTHENTICATE)
            .iter()
            .filter_map(|value| value.to_str().ok())
            .filter_map(dpop_error)
            .any(|error| matches!(error, "use_dpop_nonce" | "invalid_dpop_proof"))
}

/// Whether a response is a `401` refusing the access token as stale (`error="invalid_token"`),
/// which a refresh can answer. A bare challenge (no session, a wrong password) is not: resending
/// that would repeat a sign-in attempt the server already counted.
fn refuses_the_token(status: reqwest::StatusCode, headers: &HeaderMap) -> bool {
    status == reqwest::StatusCode::UNAUTHORIZED
        && headers
            .get_all(WWW_AUTHENTICATE)
            .iter()
            .filter_map(|value| value.to_str().ok())
            .filter_map(dpop_error)
            .any(|error| error == "invalid_token")
}

/// The `error` parameter of a `DPoP` challenge, or `None` for another scheme or no error.
fn dpop_error(challenge: &str) -> Option<&str> {
    let challenge = challenge.trim_start();
    let (scheme, params) = challenge.split_once(char::is_whitespace)?;
    if !scheme.eq_ignore_ascii_case("DPoP") {
        return None;
    }
    params.split(',').find_map(|param| {
        let (name, value) = param.split_once('=')?;
        name.trim()
            .eq_ignore_ascii_case("error")
            .then(|| value.trim().trim_matches('"'))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use reqwest::StatusCode;

    fn challenged(value: &str) -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert(
            WWW_AUTHENTICATE,
            HeaderValue::from_str(value).expect("ascii"),
        );
        headers
    }

    /// Only a challenge a new proof can answer is retried: retrying any other 401 would resend
    /// a request the server already refused for another reason.
    #[test]
    fn only_a_nonce_or_proof_challenge_on_a_401_wants_a_new_proof() {
        let nonce = challenged(r#"DPoP error="use_dpop_nonce""#);
        assert!(wants_new_proof(StatusCode::UNAUTHORIZED, &nonce));
        assert!(wants_new_proof(
            StatusCode::UNAUTHORIZED,
            &challenged(r#"DPoP error="invalid_dpop_proof", algs="ES256""#)
        ));
        assert!(!wants_new_proof(StatusCode::BAD_REQUEST, &nonce));
        assert!(!wants_new_proof(
            StatusCode::UNAUTHORIZED,
            &challenged(r#"DPoP error="invalid_token""#)
        ));
        assert!(!wants_new_proof(
            StatusCode::UNAUTHORIZED,
            &HeaderMap::new()
        ));
    }

    /// The signer's `Authorization` must replace the client's default `Bearer`, and neither it
    /// nor the proof may print in a logged request.
    /// Pins the bug where a setting that changes the token's claims made every page but the home
    /// page answer "sign in": only the stale-token challenge is renewed, nothing else.
    #[test]
    fn only_a_stale_token_challenge_on_a_401_is_renewed() {
        let stale = challenged(r#"DPoP error="invalid_token", algs="ES256 EdDSA""#);
        assert!(refuses_the_token(StatusCode::UNAUTHORIZED, &stale));
        assert!(!refuses_the_token(StatusCode::FORBIDDEN, &stale));
        assert!(!refuses_the_token(
            StatusCode::UNAUTHORIZED,
            &challenged(r#"DPoP algs="ES256 EdDSA""#)
        ));
        assert!(!refuses_the_token(
            StatusCode::UNAUTHORIZED,
            &challenged(r#"DPoP error="use_dpop_nonce""#)
        ));
        assert!(!refuses_the_token(
            StatusCode::UNAUTHORIZED,
            &HeaderMap::new()
        ));
    }

    #[test]
    fn signed_headers_are_set_and_redacted() {
        let mut headers = HeaderMap::new();
        set_signed(
            &mut headers,
            SignedHeaders {
                authorization: Some(HeaderValue::from_static("DPoP token")),
                proof: Some(HeaderValue::from_static("proof")),
            },
        );
        assert_eq!(headers[AUTHORIZATION], "DPoP token");
        assert!(headers[AUTHORIZATION].is_sensitive());
        assert!(headers[DPOP].is_sensitive());
        assert!(!format!("{headers:?}").contains("token"));

        let mut untouched = HeaderMap::new();
        set_signed(&mut untouched, SignedHeaders::default());
        assert!(
            untouched.is_empty(),
            "no signer output, no header: the default stands"
        );
    }

    #[test]
    fn signed_headers_debug_hides_credentials() {
        let signed = SignedHeaders {
            authorization: Some(HeaderValue::from_static("DPoP secret-token")),
            proof: None,
        };
        assert!(!format!("{signed:?}").contains("secret-token"));
    }

    #[test]
    fn the_error_is_read_from_a_dpop_challenge_only() {
        assert_eq!(
            dpop_error(r#"DPoP error="use_dpop_nonce", error_description="fresh""#),
            Some("use_dpop_nonce")
        );
        assert_eq!(
            dpop_error(r#"dpop algs="ES256", error="invalid_dpop_proof""#),
            Some("invalid_dpop_proof")
        );
        assert_eq!(dpop_error(r#"DPoP algs="ES256""#), None);
        assert_eq!(dpop_error(r#"Bearer error="invalid_token""#), None);
        assert_eq!(dpop_error("DPoP"), None);
    }
}
