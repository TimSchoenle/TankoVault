//! Owns the session endpoints (refresh and logout) and the mint every sign-in path funnels
//! through, over the tessera session system (`crate::session_host`): rotation, reuse detection
//! and the session lifetimes live there.

use axum::Json;
use axum::extract::{FromRequestParts, OriginalUri, State};
use axum::http::request::Parts;
use axum_extra::extract::cookie::CookieJar;
use secrecy::ExposeSecret as _;
use tankovault_domain::User;
use tessera_axum::RefreshCookie;
use tessera_core::{Minted, SessionError};
use time::OffsetDateTime;

use super::login::TokenResponse;
use crate::error::{ApiError, ApiResult};
use crate::openapi::AUTH_TAG;
use crate::session_host::SessionSubject;
use crate::state::AppState;

/// Refresh the access token
///
/// Reads the `refresh_token` `HttpOnly` cookie, rotates it, and issues a fresh access token.
/// Presenting a token that was already rotated (reuse) revokes the whole token family. The one
/// exception is a token presented within a short grace window of its own rotation while its
/// family is still live: that is an interrupted or raced rotation by a client that never took
/// delivery of the successor, and it is served (collapsing the family to the single token it
/// issues) instead of counted as theft.
#[utoipa::path(
    post,
    path = "/v1/auth/refresh",
    tag = AUTH_TAG,
    responses(
        (status = 200, description = "Refreshed; new access token issued", body = TokenResponse),
        (status = 401, description = "Missing, expired, or already-rotated refresh token", body = crate::error::ProblemDetails),
    )
)]
pub async fn refresh(
    State(state): State<AppState>,
    ProvenKey(key): ProvenKey,
    jar: CookieJar,
) -> ApiResult<(CookieJar, Json<TokenResponse>)> {
    let cookie = RefreshCookie::new(state.cookie_secure);
    let presented = cookie.read(&jar).ok_or(ApiError::Unauthorized)?;
    match state
        .sessions
        .refresh(&presented, key.as_deref(), OffsetDateTime::now_utc())
        .await
    {
        Ok(minted) => Ok(respond(&state, jar, minted)),
        // A suspension applied since this session began ends it: the holder of a live refresh
        // cookie must not keep minting access tokens until the cookie expires.
        Err(SessionError::Refused(status)) => Err(ApiError::refused_status(status)),
        Err(SessionError::Store(error)) => {
            tracing::error!(%error, "refreshing a session failed");
            Err(ApiError::Internal)
        }
        Err(SessionError::Mint(_) | SessionError::InvalidSubject) => Err(ApiError::Internal),
        Err(_) => Err(ApiError::Unauthorized),
    }
}

/// Log out
///
/// Revokes the presented refresh-token family (if any) and clears the cookie.
#[utoipa::path(
    post,
    path = "/v1/auth/logout",
    tag = AUTH_TAG,
    responses((status = 200, description = "Logged out; refresh cookie cleared"))
)]
pub async fn logout(State(state): State<AppState>, jar: CookieJar) -> ApiResult<CookieJar> {
    let cookie = RefreshCookie::new(state.cookie_secure);
    if let Some(presented) = cookie.read(&jar) {
        state
            .sessions
            .logout(&presented, OffsetDateTime::now_utc())
            .await
            .map_err(|error| {
                tracing::error!(%error, "ending a session at logout failed");
                ApiError::Internal
            })?;
    }
    // The removal matches the cookie's name, path and `Secure`, or the browser keeps its copy.
    Ok(jar.remove(cookie.removal()))
}

/// The `DPoP` key a sign-in or refresh proves, if it carries a proof; a proof that fails, or a
/// missing one while binding is required, refuses the request.
///
/// A session started with one is bound to that key: its tokens are minted bound, and it
/// refreshes only with a proof from the same key.
pub struct ProvenKey(pub Option<String>);

impl FromRequestParts<AppState> for ProvenKey {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        let path = parts
            .extensions
            .get::<OriginalUri>()
            .map_or_else(|| parts.uri.path(), |original| original.path());
        state
            .access_gate
            .proven_key(
                state.sessions.keys(),
                &parts.headers,
                parts.method.as_str(),
                path,
            )
            .await
            .map(Self)
            .map_err(ApiError::from)
    }
}

/// Starts a session for `user`, bound to `key` when the sign-in proved one, and returns its
/// cookie and access token, wrapped for [`login`] and the other sign-in paths.
pub(super) async fn issue_session(
    state: &AppState,
    jar: CookieJar,
    user: &User,
    key: Option<&str>,
) -> ApiResult<(CookieJar, Json<TokenResponse>)> {
    let (jar, resp) = issue_session_tokens(state, jar, user, key).await?;
    Ok((jar, Json(resp)))
}

/// The core of [`issue_session`], returning the raw [`TokenResponse`] so callers (`register`)
/// can embed it in a different envelope.
pub(super) async fn issue_session_tokens(
    state: &AppState,
    jar: CookieJar,
    user: &User,
    key: Option<&str>,
) -> ApiResult<(CookieJar, TokenResponse)> {
    let minted = state
        .sessions
        .start(
            &SessionSubject(user.id),
            key,
            None,
            OffsetDateTime::now_utc(),
        )
        .await
        .map_err(|error| match error {
            SessionError::Refused(status) => ApiError::refused_status(status),
            error => {
                tracing::error!(%error, "starting a session failed");
                ApiError::Internal
            }
        })?;
    let (jar, Json(resp)) = respond(state, jar, minted);
    Ok((jar, resp))
}

/// The response to a minted pair: the refresh cookie, and the access token in the body.
fn respond(state: &AppState, jar: CookieJar, minted: Minted) -> (CookieJar, Json<TokenResponse>) {
    let cookie =
        RefreshCookie::new(state.cookie_secure).build(&minted.refresh, minted.refresh_max_age);
    // RFC 9449 §5: a bound token is announced as `DPoP`, so the client presents it under that
    // scheme with a proof.
    let bound = matches!(
        tessera_core::verify::<crate::session_host::TankoClaims>(
            state.sessions.keys(),
            minted.access.expose_secret(),
            time::Duration::ZERO,
            OffsetDateTime::now_utc(),
        ),
        Ok(tessera_core::Verified::Current(claims)) if claims.cnf.is_some()
    );
    let resp = TokenResponse {
        access_token: minted.access,
        token_type: if bound { "DPoP" } else { "Bearer" },
        expires_in: minted.expires_in.whole_seconds(),
    };
    (jar.add(cookie), Json(resp))
}
