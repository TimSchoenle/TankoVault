//! Owns the password-reset flow: request a link, then consume it.
//!
//! Both endpoints answer identically whether or not the address is registered, so neither can
//! be used to probe which emails have accounts.

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use secrecy::{ExposeSecret as _, SecretString};
use serde::Deserialize;
use tankovault_auth::{generate_refresh_token, hash_refresh_token};
use time::{Duration, OffsetDateTime};
use utoipa::ToSchema;

use super::validate::validate_password;
use crate::error::{ApiError, ApiResult};
use crate::mailer;
use crate::openapi::AUTH_TAG;
use crate::state::AppState;

/// How long a password-reset link stays valid. Short by design: long enough to arrive by
/// email and be clicked, short enough to limit the blast radius of a leaked inbox.
const RESET_TOKEN_TTL: Duration = Duration::hours(1);

#[derive(Debug, Deserialize, ToSchema)]
pub struct ForgotPasswordRequest {
    /// The account's email address. Unknown addresses are accepted silently.
    pub email: String,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct ResetPasswordRequest {
    /// The opaque token from the emailed reset link.
    // A bearer credential, wrapped the same as the password beside it.
    #[schema(value_type = String)]
    pub token: SecretString,
    /// The new password (same policy as registration: at least 8 characters).
    #[schema(value_type = String)]
    pub new_password: SecretString,
}

/// Request a password-reset email
///
/// Always responds `202 Accepted`, whether or not the address is registered, so the
/// endpoint can't be used to probe which emails have accounts. When the address does exist
/// and email is configured, a single-use, time-limited reset link is sent.
///
/// **Every** account-dependent step happens on a detached task. Otherwise timing defeats the
/// uniform `202`: the known-address branch generates a token, hashes it and performs an
/// `INSERT` (a write, so a WAL flush) before answering, while the unknown branch returns
/// straight after the lookup. That is a smaller gap than `login`'s two orders of magnitude but
/// it is the same oracle, and it needs no credentials at all to read. With the whole body
/// spawned, this handler's only statement is the spawn, so there is no branch for a response
/// time to disclose.
///
/// The return type is deliberately `StatusCode`, not `ApiResult<StatusCode>`: the
/// anti-enumeration property is "this endpoint has exactly one answer", and making that a
/// type instead of a convention means a later edit cannot introduce a second one.
#[utoipa::path(
    post,
    path = "/v1/auth/password/forgot",
    tag = AUTH_TAG,
    request_body = ForgotPasswordRequest,
    responses(
        (status = 202, description = "If the address is registered, a reset email has been sent"),
    )
)]
pub async fn forgot_password(
    State(state): State<AppState>,
    Json(req): Json<ForgotPasswordRequest>,
) -> StatusCode {
    let email = req.email.trim().to_owned();
    // Detached, but not out of the trace: the request that asked for the mail is what
    // explains a delivery failure. See `tankovault_service::in_current_trace`.
    tokio::spawn(tankovault_service::in_current_trace(async move {
        deliver_reset_link(state, email).await;
    }));
    StatusCode::ACCEPTED
}

/// Mints, stores and sends a reset link for `email`, if it belongs to an account.
///
/// Runs detached: a failure here is logged and dropped, same as a success looks to the
/// caller. Awaited, not backgrounded again: this task already is the background.
async fn deliver_reset_link(state: AppState, email: String) {
    let found = tankovault_db::repo::users::find_by_email(&state.pool, &email).await;
    let user = match found {
        Ok(Some(user)) => user,
        Ok(None) => return,
        Err(e) => {
            tracing::warn!(error = %e, "password-reset lookup failed");
            return;
        }
    };

    // Reuse the high-entropy opaque-token generator; only the SHA-256 hash is stored.
    let raw = generate_refresh_token();
    let token_hash = hash_refresh_token(&raw);
    let expires_at = OffsetDateTime::now_utc() + RESET_TOKEN_TTL;
    match store_reset_token(&state, &user, &token_hash, expires_at).await {
        Ok(true) => {}
        // The address was replaced since the lookup.
        Ok(false) => return,
        Err(e) => {
            tracing::warn!(error = %e, "failed to store a password-reset token");
            return;
        }
    }

    if !state.mailer.is_enabled() {
        return;
    }
    // Deliberate unwrapping: the token must appear in the link for it to work. Never logged;
    // the failure branch below records only the error.
    let link = format!(
        "{}/reset-password?token={}",
        state.email_base_url.trim_end_matches('/'),
        raw.expose_secret(),
    );
    if let Err(e) = state
        .mailer
        .send(mailer::password_reset(
            state.branding.name(),
            &user.email,
            &link,
        ))
        .await
    {
        tracing::warn!(error = %e, "failed to send the password-reset email");
    }
}

/// Stores a reset token for `user`, or returns `false` if the address is no longer theirs.
///
/// Under the session lock: a link stored behind an address change would survive the voiding and
/// let whoever reads the old mailbox set the password.
async fn store_reset_token(
    state: &AppState,
    user: &tankovault_domain::User,
    token_hash: &str,
    expires_at: OffsetDateTime,
) -> ApiResult<bool> {
    let mut tx = tankovault_db::begin(&state.pool).await?;
    crate::session_host::lock_sessions(&state.sessions, &mut tx, user.id).await?;
    let current = tankovault_db::repo::users::find_by_email(&mut *tx, &user.email).await?;
    if current.is_none_or(|current| current.id != user.id) {
        return Ok(false);
    }
    tankovault_db::repo::users::insert_password_reset(&mut *tx, user.id, token_hash, expires_at)
        .await?;
    tankovault_db::commit(tx).await?;
    Ok(true)
}

/// Reset a password with a token
///
/// Consumes a valid, unexpired, unused reset token, sets the new password, and revokes all
/// of the user's active sessions so any stolen refresh token dies with the old credential.
#[utoipa::path(
    post,
    path = "/v1/auth/password/reset",
    tag = AUTH_TAG,
    request_body = ResetPasswordRequest,
    responses(
        (status = 200, description = "Password changed; existing sessions revoked"),
        (status = 400, description = "Invalid/expired token or weak password", body = crate::error::ProblemDetails),
    )
)]
pub async fn reset_password(
    State(state): State<AppState>,
    Json(req): Json<ResetPasswordRequest>,
) -> ApiResult<StatusCode> {
    validate_password(&req.new_password)?;

    let token_hash = hash_refresh_token(&req.token);
    let record = tankovault_db::repo::users::find_password_reset(&state.pool, &token_hash)
        .await?
        .ok_or_else(|| ApiError::BadRequest("invalid or expired reset token".into()))?;
    if record.used_at.is_some() || record.expires_at <= OffsetDateTime::now_utc() {
        return Err(ApiError::BadRequest(
            "invalid or expired reset token".into(),
        ));
    }

    // Hashed before the token is consumed: a shed (503) under load must not burn the reset link.
    let hash = super::kdf::hash_password(&req.new_password, &state.password_pepper).await?;

    // One transaction: a failure after the token is spent must not leave the password changed
    // with the old sessions or step-up grants still live, and no link left to retry with.
    let mut tx = tankovault_db::begin(&state.pool).await?;
    crate::session_host::lock_sessions(&state.sessions, &mut tx, record.user_id).await?;
    // Atomic `used_at` flip closes the race between concurrent resets; the loser sees 0 rows.
    let consumed = tankovault_db::repo::users::consume_password_reset(&mut *tx, record.id).await?;
    if consumed == 0 {
        return Err(ApiError::BadRequest(
            "invalid or expired reset token".into(),
        ));
    }
    tankovault_db::repo::users::update_password(&mut *tx, record.user_id, &hash).await?;
    tankovault_db::repo::users::void_password_resets(&mut *tx, record.user_id).await?;
    let ended = state
        .sessions
        .end_all(
            &mut tx,
            &crate::session_host::SessionSubject(record.user_id),
            crate::session_host::SessionEnd::PasswordReset.into(),
            OffsetDateTime::now_utc(),
        )
        .await?;
    // In the transaction as well as in `finish`: an elevation earned under the old credential
    // must not outlive it even if the process stops before `finish` runs.
    tankovault_db::repo::users::mfa::revoke_step_ups(&mut *tx, record.user_id).await?;
    tankovault_db::commit(tx).await?;
    state.sessions.finish(ended).await;
    Ok(StatusCode::OK)
}
