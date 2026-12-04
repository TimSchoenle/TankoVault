//! Owns the deployment-wide account requirement: with `accounts.required` on, nothing outside the
//! sign-in surface answers a caller who has no account.
//!
//! The inverse of [`tankovault_service::flags::enforce`], which withdraws a route when its
//! feature is *off*. This one places a requirement on the *caller*, so it is a mounted layer
//! instead of a row in `route_features`: a rule keyed on path would have to name every public
//! route, and the one nobody remembered to name would be the hole the flag exists to close.
//!
//! # Why a layer and not an extractor
//!
//! Default-closed. Every route is gated unless [`is_sign_in_surface`] names it, so a public
//! route added later is private on a private deployment without anyone editing a table.
//! Putting it in the `Option<AuthUser>` extractor instead would gate only the routes that
//! happen to ask for a principal, and `/v1/tags`, `/v1/providers` and the legal documents do
//! not ask for one.
//!
//! # What "has an account" means here
//!
//! A credential the access gate admits ([`crate::state::admit`]): the token, its `DPoP` proof
//! when it is bound, and the revocation cache, which refuses a token whose session ended or
//! whose account changed; when the cache cannot vouch, the database settles both. No permission
//! resolution: this gate decides whether the caller is *the public*, not what they may do, and
//! every route that grants anything still resolves the principal through
//! [`crate::state::AuthUser`]. The verdict is reached once per request, so the route's
//! extractors reuse it rather than verifying a single-use proof again.

use crate::error::ApiError;
use crate::session_host::Credential;
use crate::state::AppState;
use axum::extract::{MatchedPath, Request, State};
use axum::middleware::Next;
use axum::response::{IntoResponse as _, Response};
use tankovault_domain::Feature;

/// The axum middleware. Mount **outside** the feature gate, so a walled deployment answers a
/// signed-out caller without first telling them which of its features are switched off.
pub(crate) async fn enforce(State(state): State<AppState>, req: Request, next: Next) -> Response {
    if !state.features.is_enabled(Feature::AccountsRequired) {
        return next.run(req).await;
    }

    // The matched pattern, not the raw URI: a path parameter must not be able to spell its way
    // out of the gate, and `/v1/auth/…` has none to spell with.
    let path = req
        .extensions()
        .get::<MatchedPath>()
        .map_or_else(|| req.uri().path(), MatchedPath::as_str);
    if is_sign_in_surface(path) {
        return next.run(req).await;
    }

    // The full admission, not a signature peek: a copied key-bound token without its proof is
    // no account. Reached once; the route's own extractors reuse the verdict.
    let (mut parts, body) = req.into_parts();
    let admitted = match crate::state::admit(&mut parts, &state).await {
        // The cache could not vouch, so it has not ruled out an ended session or a changed
        // account: the database must, or a route that never resolves the principal (`/v1/tags`)
        // would serve a signed-out caller for as long as the cache stays degraded.
        Ok(Some(Credential::Unvouched {
            user,
            session,
            epoch,
        })) => crate::state::confirm_unvouched(&state, user, Some(session), Some(epoch))
            .await
            .map(|_| true),
        Ok(Some(Credential::Vouched { .. })) => Ok(true),
        Ok(None) => Ok(false),
        Err(error) => Err(error),
    };
    match admitted {
        Ok(true) => next.run(Request::from_parts(parts, body)).await,
        // A credential the client can repair answers as such, so it refreshes or retries
        // instead of showing the sign-in screen. A refused account keeps its own refusal, as
        // `AuthUser` would answer it, and a failed lookup is the server's fault, not a missing
        // account.
        Err(
            error @ (ApiError::TokenStale
            | ApiError::UseDpopNonce(_)
            | ApiError::InvalidDpopProof
            | ApiError::Unavailable
            | ApiError::Erasing
            | ApiError::Suspended
            | ApiError::Internal
            | ApiError::GatewayTimeout),
        ) => error.into_response(),
        Ok(false) | Err(_) => {
            metrics::counter!(tankovault_service::metrics::names::ACCOUNT_REQUIRED).increment(1);
            ApiError::AccountRequired.into_response()
        }
    }
}

/// Routes that stay open to an anonymous caller while the deployment is private.
///
/// Exactly the surface needed to *obtain* an account, on the same reasoning as
/// `crate::state::exempt_from_mandatory_mfa`: a gate with no way through it is not a private
/// deployment but a bricked one, recoverable only by an operator switching the flag back off.
///
/// - `/v1/auth`: signing in, registering, resetting a password, confirming an address, and both
///   legs of a passkey or second-factor sign-in.
/// - `/v1/legal`: registering *is* the act of accepting the Terms, so a visitor has to be able
///   to read them before they have an account.
/// - `/v1/branding`: the sign-in screen is the whole of a private deployment's public face, and
///   it draws the wordmark, the tagline, the licence and the copyright line. Walled, the client
///   falls back to the *shipped* identity, so a rebranded private deployment would greet every
///   visitor under this project's name. It publishes nothing a visitor could not read off the
///   page it is rendered on.
/// - `/v1/client`: the desktop updater runs from the moment the app starts, so on a private
///   deployment it would otherwise never learn which releases its own server supports, and would
///   fall back to having no ceiling at all.
/// - `/v1/privacy/downloads/{ticket}`: the ticket is an account's credential, and a browser
///   download cannot carry the bearer token beside it.
/// - `/v1/me/stream` and `/v1/admin/stream`: authenticated by a single-use `?ticket=` that only
///   a walled `POST /v1/me/stream-ticket` mints, because `EventSource` cannot set an
///   `Authorization` header. Walled here, every signed-in client's stream was refused and its
///   reconnect loop minted and burned a ticket per attempt. Each handler redeems the ticket and
///   re-checks the account itself, so an anonymous caller still gets `401`.
///
/// `/v1/features` is deliberately **not** here. It is the probe the web app gates its UI
/// on, and its refusal is how a signed-out client learns this deployment is private at all: a
/// `401 account_required` there is the signal to show the sign-in screen, where a plain
/// `401 unauthorized` means only that this particular session has ended. Exempting it would
/// answer the same for both and leave the client unable to tell them apart.
fn is_sign_in_surface(path: &str) -> bool {
    path.starts_with("/v1/auth")
        || path.starts_with("/v1/legal")
        || path == "/v1/branding"
        || path == "/v1/client"
        || path == "/v1/privacy/downloads/{ticket}"
        || path == "/v1/me/stream"
        || path == "/v1/admin/stream"
}

#[cfg(test)]
mod tests {
    use super::is_sign_in_surface;

    #[test]
    fn the_whole_credential_surface_stays_open() {
        for path in [
            "/v1/auth/login",
            "/v1/auth/register",
            "/v1/auth/refresh",
            "/v1/auth/password/reset",
            "/v1/auth/verify-email",
            "/v1/auth/passkey/login/start",
            "/v1/auth/mfa/verify",
            "/v1/legal",
            "/v1/legal/{slug}",
            "/v1/branding",
            "/v1/client",
            "/v1/privacy/downloads/{ticket}",
            "/v1/me/stream",
            "/v1/admin/stream",
        ] {
            assert!(
                is_sign_in_surface(path),
                "`{path}` is how a visitor gets an account; walling it makes the flag a lockout"
            );
        }
    }

    /// The sign-in screen is a private deployment's whole public face, and it draws the
    /// wordmark. Walled, the client falls back to the shipped identity, so a rebranded private
    /// deployment would greet every visitor under this project's name.
    #[test]
    fn the_sign_in_screen_can_still_learn_what_this_deployment_is_called() {
        assert!(is_sign_in_surface("/v1/branding"));
    }

    /// The inverse leg. A predicate that answered `true` too readily would pass every test
    /// above while gating nothing, and the signed-in surface is where the reader's own data is.
    #[test]
    fn everything_else_is_behind_the_wall() {
        for path in [
            "/v1/series",
            "/v1/series/{id}",
            "/v1/tags",
            "/v1/providers",
            "/v1/me/watchlist",
            "/v1/me/stream-ticket",
            "/v1/admin/users",
            "/v1/admin/scans/stream",
            "/scalar",
        ] {
            assert!(!is_sign_in_surface(path), "`{path}` must not be exempt");
        }
    }

    /// The features probe carries the answer the signed-out client needs, so it has to be
    /// refused, not exempted; see [`is_sign_in_surface`].
    #[test]
    fn the_features_probe_is_not_exempt() {
        assert!(!is_sign_in_surface("/v1/features"));
    }
}
