//! Owns email confirmation: the link a new account must click, and resending it.

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use secrecy::{ExposeSecret as _, SecretString};
use serde::Deserialize;
use tankovault_auth::{generate_refresh_token, hash_refresh_token};
use tankovault_domain::User;
use time::{Duration, OffsetDateTime};
use utoipa::ToSchema;

use crate::error::{ApiError, ApiResult};
use crate::mailer;
use crate::openapi::AUTH_TAG;
use crate::state::AppState;

/// How long an email-confirmation link stays valid. Longer than a reset link since a new
/// user may not check their inbox immediately, but still bounded so stale links expire.
const VERIFY_TOKEN_TTL: Duration = Duration::hours(24);

#[derive(Debug, Deserialize, ToSchema)]
pub struct VerifyEmailRequest {
    /// The opaque token from the emailed confirmation link.
    // A bearer credential, wrapped like every other one.
    #[schema(value_type = String)]
    pub token: SecretString,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct ResendVerificationRequest {
    /// The account's email address. Unknown or already-confirmed addresses are accepted
    /// silently so the endpoint can't be used to probe which emails have accounts.
    pub email: String,
}

/// Confirm an email address with a token
///
/// Consumes a valid, unexpired, unused confirmation token and marks the address verified.
///
/// Issues no session: the user signs in afterwards with their password and second factor, so
/// whoever reads the confirmation mail gets no credential of their own.
#[utoipa::path(
    post,
    path = "/v1/auth/verify-email",
    tag = AUTH_TAG,
    request_body = VerifyEmailRequest,
    responses(
        (status = 204, description = "Email confirmed; no session issued"),
        (status = 400, description = "Invalid or expired confirmation token", body = crate::error::ProblemDetails),
    )
)]
pub async fn verify_email(
    State(state): State<AppState>,
    Json(req): Json<VerifyEmailRequest>,
) -> ApiResult<StatusCode> {
    let token_hash = hash_refresh_token(&req.token);
    let record = tankovault_db::repo::users::find_email_verification(&state.pool, &token_hash)
        .await?
        .ok_or_else(|| ApiError::BadRequest("invalid or expired confirmation token".into()))?;
    if record.used_at.is_some() || record.expires_at <= OffsetDateTime::now_utc() {
        return Err(ApiError::BadRequest(
            "invalid or expired confirmation token".into(),
        ));
    }

    // Locked against an address change, which voids the links sent before it: between consuming
    // one and marking the account, the address it was sent to must not be replaced.
    let mut tx = tankovault_db::begin(&state.pool).await?;
    tankovault_db::repo::users::lock_sessions(&mut tx, record.user_id).await?;
    // Single-use guard: atomic `used_at` flip closes the race; the loser sees 0 rows.
    let consumed =
        tankovault_db::repo::users::consume_email_verification(&mut *tx, record.id).await?;
    if consumed == 0 {
        return Err(ApiError::BadRequest(
            "invalid or expired confirmation token".into(),
        ));
    }

    tankovault_db::repo::users::mark_email_verified(&mut *tx, record.user_id).await?;
    let user = tankovault_db::repo::users::get(&mut *tx, record.user_id).await?;
    tankovault_db::commit(tx).await?;
    // Now that the address is confirmed, send the welcome email that registration deferred.
    mailer::send_in_background(
        &state,
        mailer::welcome(state.branding.name(), &user.email, &user.username),
    );
    Ok(StatusCode::NO_CONTENT)
}

/// Resend the email-confirmation link
///
/// Always responds `202 Accepted`, whether or not the address is registered or already
/// confirmed, so the endpoint can't be used to probe which emails have accounts. A fresh
/// link is only sent when the address exists, is still unconfirmed, and email is configured.
///
/// Spawned in full, for the reason `auth::password::forgot_password` explains at length. This
/// endpoint's channel is the wider of the two: the known-and-unconfirmed branch performs the
/// token `INSERT`, while both "no such address" *and* "already confirmed" return straight after
/// the lookup, so the timing would separate three states, not two, and "this address exists and
/// has not been confirmed" is the more useful answer of the pair.
#[utoipa::path(
    post,
    path = "/v1/auth/verify-email/resend",
    tag = AUTH_TAG,
    request_body = ResendVerificationRequest,
    responses(
        (status = 202, description = "If the address is registered and unconfirmed, a confirmation email has been sent"),
    )
)]
pub async fn resend_verification(
    State(state): State<AppState>,
    Json(req): Json<ResendVerificationRequest>,
) -> StatusCode {
    let email = req.email.trim().to_owned();
    // Detached, but not out of the trace; see `tankovault_service::in_current_trace`.
    tokio::spawn(tankovault_service::in_current_trace(async move {
        deliver_verification_resend(state, email).await;
    }));
    StatusCode::ACCEPTED
}

/// Sends a fresh confirmation link for `email`, if it belongs to an unconfirmed account.
///
/// Detached, so nothing here reaches the caller; a failure is logged and dropped.
async fn deliver_verification_resend(state: AppState, email: String) {
    if !state.mailer.is_enabled() {
        return;
    }
    let found =
        tankovault_db::repo::users::find_by_email_with_verification(&state.pool, &email).await;
    let user = match found {
        Ok(Some((user, false))) => user,
        // No such address, or already confirmed: indistinguishable from here.
        Ok(_) => return,
        Err(e) => {
            tracing::warn!(error = %e, "confirmation-resend lookup failed");
            return;
        }
    };

    let link = match issue_resend_link(&state, &user).await {
        Ok(Some(link)) => link,
        // The address was replaced or confirmed since the lookup.
        Ok(None) => return,
        Err(e) => {
            tracing::warn!(error = %e, "failed to store a confirmation token");
            return;
        }
    };
    if let Err(e) = state
        .mailer
        .send(mailer::verification(
            state.branding.name(),
            &user.email,
            &user.username,
            link.expose_secret(),
        ))
        .await
    {
        tracing::warn!(error = %e, "failed to resend the confirmation email");
    }
}

/// Issues and emails a fresh single-use confirmation link for `user`, off the request path.
///
/// For [`super::register`], where a slow relay must not show up in the response.
pub(crate) async fn send_verification_email(state: &AppState, user: &User) -> ApiResult<()> {
    let link = issue_verification_link(&state.pool, state, user).await?;
    mail_verification_link(state, user, &link);
    Ok(())
}

/// Emails `link` to `user`, off the request path.
pub(crate) fn mail_verification_link(state: &AppState, user: &User, link: &SecretString) {
    mailer::send_in_background(
        state,
        mailer::verification(
            state.branding.name(),
            &user.email,
            &user.username,
            link.expose_secret(),
        ),
    );
}

/// Issues a link for `user`, unless the address stopped being theirs or unconfirmed meanwhile.
///
/// Under the session lock: a link issued behind an address change would survive the voiding and
/// confirm an address it was not sent to.
async fn issue_resend_link(state: &AppState, user: &User) -> ApiResult<Option<SecretString>> {
    let mut tx = tankovault_db::begin(&state.pool).await?;
    tankovault_db::repo::users::lock_sessions(&mut tx, user.id).await?;
    let current =
        tankovault_db::repo::users::find_by_email_with_verification(&mut *tx, &user.email).await?;
    if !current.is_some_and(|(current, verified)| current.id == user.id && !verified) {
        return Ok(None);
    }
    let link = issue_verification_link(&mut *tx, state, user).await?;
    tankovault_db::commit(tx).await?;
    Ok(Some(link))
}

/// Mints a confirmation token for `user`, stores its hash, and returns the link to send.
///
/// Split from [`send_verification_email`] so the delivery decision belongs to the caller; the
/// resend path is already detached and awaits the send itself.
///
/// An address change passes its own transaction, so the link is stored before anyone else can
/// change the address again and void it.
///
/// Reuses the high-entropy opaque-token generator; only the SHA-256 hash is stored.
pub(crate) async fn issue_verification_link<'e, E: tankovault_db::PgExecutor<'e>>(
    exec: E,
    state: &AppState,
    user: &User,
) -> ApiResult<SecretString> {
    let raw = generate_refresh_token();
    let token_hash = hash_refresh_token(&raw);
    let expires_at = OffsetDateTime::now_utc() + VERIFY_TOKEN_TTL;
    tankovault_db::repo::users::insert_email_verification(exec, user.id, &token_hash, expires_at)
        .await?;
    // Deliberate unwrapping: the token has to be in the emailed link for the link to work.
    // The link itself is never logged.
    Ok(format!(
        "{}/verify-email?token={}",
        state.email_base_url.trim_end_matches('/'),
        raw.expose_secret(),
    )
    .into())
}
