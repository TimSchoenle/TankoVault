//! Owns the typed API error and its RFC 9457 problem+json rendering. Internal errors never leak
//! details.

use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde::Serialize;
use tankovault_auth::AuthError;
use tankovault_db::DbError;
use tankovault_service::problem::{IntoProblem, Problem};
use utoipa::ToSchema;

/// The closed vocabulary of `title` values an API response can carry.
///
/// Published as a schema enum so clients branch on a generated type, not on string literals.
/// That makes the list a **contract**: a token missing from here fails to deserialise in the
/// generated client, which turns a clean error response into
/// `progenitor_client::Error::InvalidResponsePayload`; the server's message is lost and the
/// caller sees "unreadable response" instead of the refusal. So every problem body reachable on
/// an API route needs a variant, including the two the shared middleware emits without ever
/// building an [`ApiError`]: [`Self::FeatureDisabled`] and [`Self::RateLimited`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, serde::Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum ProblemKind {
    NotFound,
    Conflict,
    Unauthorized,
    /// The access token is genuine but stale (expired, or minted before a change to what the
    /// account holds): refresh and retry. Distinct from [`Self::Unauthorized`], which signs out.
    TokenStale,
    /// The `DPoP` proof needs the nonce in the response's `DPoP-Nonce` header: retry with it.
    UseDpopNonce,
    /// The `DPoP` proof was refused.
    InvalidDpopProof,
    /// Distinct from [`Self::Unauthorized`]: the deployment admits no anonymous callers at all,
    /// so the client shows its sign-in surface instead of reporting a failed request.
    /// Emitted only by `crate::account_gate`.
    AccountRequired,
    Forbidden,
    EmailNotVerified,
    AccountSuspended,
    /// Distinct from [`Self::AccountSuspended`]: the account is being erased and will not come
    /// back, so the client shows that instead of telling the user to contact an administrator.
    AccountErasing,
    StepUpRequired,
    MfaEnrolmentRequired,
    /// Also emitted by `tankovault_service::flags::enforce`, which never builds an [`ApiError`].
    FeatureDisabled,
    /// Emitted only by `tankovault_service::ratelimit`, never by [`ApiError`].
    RateLimited,
    BadRequest,
    Unavailable,
    UpstreamUnavailable,
    UpstreamTimeout,
    Internal,
}

impl ProblemKind {
    /// Every published token, for the tests reconciling this list against what is emitted. An
    /// omission here fails those tests; the enum itself is what `openapi.json` is built from.
    #[cfg(test)]
    pub const ALL: [Self; 20] = [
        Self::NotFound,
        Self::Conflict,
        Self::Unauthorized,
        Self::TokenStale,
        Self::UseDpopNonce,
        Self::InvalidDpopProof,
        Self::AccountRequired,
        Self::Forbidden,
        Self::EmailNotVerified,
        Self::AccountSuspended,
        Self::AccountErasing,
        Self::StepUpRequired,
        Self::MfaEnrolmentRequired,
        Self::FeatureDisabled,
        Self::RateLimited,
        Self::BadRequest,
        Self::Unavailable,
        Self::UpstreamUnavailable,
        Self::UpstreamTimeout,
        Self::Internal,
    ];

    /// The wire token, as it appears in `title` and in the fragment of `type`.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::NotFound => "not_found",
            Self::Conflict => "conflict",
            Self::Unauthorized => "unauthorized",
            Self::TokenStale => "token_stale",
            Self::UseDpopNonce => "use_dpop_nonce",
            Self::InvalidDpopProof => "invalid_dpop_proof",
            Self::AccountRequired => "account_required",
            Self::Forbidden => "forbidden",
            Self::EmailNotVerified => "email_not_verified",
            Self::AccountSuspended => "account_suspended",
            Self::AccountErasing => "account_erasing",
            Self::StepUpRequired => "step_up_required",
            Self::MfaEnrolmentRequired => "mfa_enrolment_required",
            Self::FeatureDisabled => "feature_disabled",
            Self::RateLimited => "rate_limited",
            Self::BadRequest => "bad_request",
            Self::Unavailable => "unavailable",
            Self::UpstreamUnavailable => "upstream_unavailable",
            Self::UpstreamTimeout => "upstream_timeout",
            Self::Internal => "internal",
        }
    }
}

/// RFC 9457 `application/problem+json` error body shape produced by [`ApiError`]. Declared
/// purely for `OpenAPI` documentation: `tankovault_service::problem` builds the JSON, so runtime
/// callers never construct this type. It mirrors `problem::ProblemBody`; a test asserts the two
/// agree field for field, since only this copy is published to clients.
#[derive(Serialize, serde::Deserialize, ToSchema)]
#[schema(example = json!({
    "type": "about:blank#not_found",
    "title": "not_found",
    "status": 404,
    "detail": "resource not found",
}))]
pub struct ProblemDetails {
    pub r#type: String,
    pub title: ProblemKind,
    pub status: u16,
    pub detail: String,
}

/// The single error type all handlers return.
#[derive(Debug, thiserror::Error)]
pub enum ApiError {
    #[error("not found")]
    NotFound,
    #[error("{0}")]
    Conflict(String),
    #[error("unauthorized")]
    Unauthorized,
    /// A genuine access token that is expired or predates a change to the account: refresh.
    #[error("access token stale")]
    TokenStale,
    /// The `DPoP` proof needs a current nonce, carried in `DPoP-Nonce` when the proof's key could
    /// be read.
    #[error("DPoP nonce required")]
    UseDpopNonce(Option<String>),
    /// The `DPoP` proof was refused.
    #[error("invalid DPoP proof")]
    InvalidDpopProof,
    /// This deployment requires an account and the request carried none.
    ///
    /// `401` like [`Self::Unauthorized`], but its own type: the client has to tell "your session
    /// ended" apart from "there is nothing here for a signed-out visitor" to decide whether to
    /// report a failure or to put its sign-in screen up. See [`crate::account_gate`].
    #[error("account required")]
    AccountRequired,
    #[error("forbidden")]
    Forbidden,
    /// Login attempted before the account's email address was confirmed; distinct from
    /// [`Self::Forbidden`] so the frontend can offer to resend the link.
    #[error("email not verified")]
    EmailNotVerified,
    /// The account has been suspended by an administrator. Distinct from [`Self::Forbidden`]:
    /// suspension means the account may not act at all, not that it lacks a grantable permission.
    #[error("account suspended")]
    Suspended,
    /// The account is frozen by an erasure that is removing its data. Refused exactly where
    /// [`Self::Suspended`] is, with its own type: it is final, not an administrator's decision.
    #[error("account being erased")]
    Erasing,
    /// The route needs a fresh second-factor presentation and the request carried none.
    ///
    /// `403`, not `401`, and the distinction is load-bearing: the caller *is* authenticated, and
    /// a `401` would drive the SPA's sign-out path, turning "confirm it is you" into "you have
    /// been logged out". The distinct problem type is what the client branches on to open its
    /// re-authentication prompt and retry.
    #[error("step-up authentication required")]
    StepUpRequired,
    /// The caller holds a privileged grant (or the deployment requires it of everyone) but has
    /// no second factor enrolled.
    ///
    /// Also `403` with its own type, so the console can route to the enrolment page instead of
    /// showing "insufficient privileges" to someone whose privileges are fine.
    #[error("two-factor enrolment required")]
    MfaEnrolmentRequired,
    /// The requested capability exists in the code but is switched off for this deployment.
    ///
    /// `404`, matching `tankovault_service::flags::enforce`. Handlers use this where
    /// route-level middleware can't express it, such as a request body asking for a disabled
    /// *mode* instead of a disabled path.
    #[error("feature disabled")]
    FeatureDisabled(tankovault_domain::Feature),
    #[error("{0}")]
    BadRequest(String),
    #[error("service unavailable")]
    Unavailable,
    /// An internal service this request depends on is unreachable or answered with something
    /// this service cannot represent. Distinct from [`Self::Internal`]: an upstream outage is
    /// not a bug here.
    #[error("upstream unavailable")]
    BadGateway,
    /// An internal service did not answer within its budget.
    #[error("upstream timed out")]
    GatewayTimeout,
    /// A `Range` the resource cannot satisfy; the caller adds `Content-Range: bytes */<size>`.
    /// Published as `bad_request` with status `416`: a kind of its own would add a value to the
    /// closed `ProblemKind` vocabulary every operation's error responses carry.
    #[error("range not satisfiable")]
    RangeNotSatisfiable,
    #[error("internal error")]
    Internal,
}

impl ApiError {
    /// The refusal for an account whose `status` may not authenticate: its erasure, or its
    /// suspension.
    #[must_use]
    pub fn refused_status(status: tankovault_domain::AccountStatus) -> Self {
        if status == tankovault_domain::AccountStatus::Erasing {
            Self::Erasing
        } else {
            Self::Suspended
        }
    }

    fn parts(&self) -> (StatusCode, ProblemKind, String) {
        match self {
            Self::NotFound => (
                StatusCode::NOT_FOUND,
                ProblemKind::NotFound,
                "resource not found".into(),
            ),
            Self::Conflict(m) => (StatusCode::CONFLICT, ProblemKind::Conflict, m.clone()),
            Self::Unauthorized => (
                StatusCode::UNAUTHORIZED,
                ProblemKind::Unauthorized,
                "authentication required".into(),
            ),
            Self::TokenStale => (
                StatusCode::UNAUTHORIZED,
                ProblemKind::TokenStale,
                "the access token is stale; refresh it and retry".into(),
            ),
            Self::UseDpopNonce(_) => (
                StatusCode::UNAUTHORIZED,
                ProblemKind::UseDpopNonce,
                "retry with the nonce in the DPoP-Nonce header".into(),
            ),
            Self::InvalidDpopProof => (
                StatusCode::UNAUTHORIZED,
                ProblemKind::InvalidDpopProof,
                "the DPoP proof was refused".into(),
            ),
            Self::AccountRequired => (
                StatusCode::UNAUTHORIZED,
                ProblemKind::AccountRequired,
                "this deployment requires an account; sign in to continue".into(),
            ),
            Self::Forbidden => (
                StatusCode::FORBIDDEN,
                ProblemKind::Forbidden,
                "insufficient privileges".into(),
            ),
            Self::EmailNotVerified => (
                StatusCode::FORBIDDEN,
                ProblemKind::EmailNotVerified,
                "please confirm your email address before signing in".into(),
            ),
            Self::Suspended => (
                StatusCode::FORBIDDEN,
                ProblemKind::AccountSuspended,
                "this account has been suspended; contact an administrator".into(),
            ),
            Self::Erasing => (
                StatusCode::FORBIDDEN,
                ProblemKind::AccountErasing,
                "this account is being erased".into(),
            ),
            Self::StepUpRequired => (
                StatusCode::FORBIDDEN,
                ProblemKind::StepUpRequired,
                "confirm your identity with your second factor to continue".into(),
            ),
            Self::MfaEnrolmentRequired => (
                StatusCode::FORBIDDEN,
                ProblemKind::MfaEnrolmentRequired,
                "set up two-factor authentication before using this".into(),
            ),
            Self::FeatureDisabled(feature) => (
                StatusCode::NOT_FOUND,
                ProblemKind::FeatureDisabled,
                format!(
                    "the \"{}\" feature is switched off on this deployment",
                    feature.title()
                ),
            ),
            Self::BadRequest(m) => (StatusCode::BAD_REQUEST, ProblemKind::BadRequest, m.clone()),
            Self::RangeNotSatisfiable => (
                StatusCode::RANGE_NOT_SATISFIABLE,
                ProblemKind::BadRequest,
                "the requested range starts past the end of the archive".into(),
            ),
            Self::Unavailable => (
                StatusCode::SERVICE_UNAVAILABLE,
                ProblemKind::Unavailable,
                "a service this request depends on is temporarily unavailable; please try again"
                    .into(),
            ),
            Self::BadGateway => (
                StatusCode::BAD_GATEWAY,
                ProblemKind::UpstreamUnavailable,
                "a service this request depends on is unavailable; please try again".into(),
            ),
            Self::GatewayTimeout => (
                StatusCode::GATEWAY_TIMEOUT,
                ProblemKind::UpstreamTimeout,
                "a service this request depends on did not respond in time".into(),
            ),
            Self::Internal => (
                StatusCode::INTERNAL_SERVER_ERROR,
                ProblemKind::Internal,
                "internal server error".into(),
            ),
        }
    }
}

impl IntoProblem for ApiError {
    fn into_problem(self) -> Problem {
        let (status, kind, detail) = self.parts();
        Problem::new(status, kind.as_str(), detail)
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let challenge = match &self {
            Self::Unauthorized => Some(tessera_axum::Challenge::Unauthorized),
            Self::TokenStale => Some(tessera_axum::Challenge::InvalidToken),
            Self::UseDpopNonce(_) => Some(tessera_axum::Challenge::UseNonce),
            Self::InvalidDpopProof => Some(tessera_axum::Challenge::InvalidProof),
            _ => None,
        };
        let nonce = match &self {
            Self::UseDpopNonce(nonce) => nonce
                .as_deref()
                .and_then(|n| axum::http::HeaderValue::from_str(n).ok()),
            _ => None,
        };
        let mut response = self.into_problem().into_response();
        let headers = response.headers_mut();
        if let Some(challenge) = challenge {
            headers.insert(
                axum::http::header::WWW_AUTHENTICATE,
                tessera_axum::challenge(challenge),
            );
        }
        if let Some(nonce) = nonce {
            headers.insert(tessera_axum::DPOP_NONCE, nonce);
        }
        response
    }
}

impl From<DbError> for ApiError {
    fn from(e: DbError) -> Self {
        match e {
            DbError::NotFound => Self::NotFound,
            DbError::Conflict(m) => Self::Conflict(m),
            // A statement past its ceiling is the database being slow, not this process faulting:
            // a `504` is logged at `WARN` and files no Sentry issue per occurrence.
            other if other.is_statement_cancelled() => {
                tracing::warn!(error = %other, "database statement cancelled");
                Self::GatewayTimeout
            }
            other => {
                tracing::error!(error = %other, "database error");
                Self::Internal
            }
        }
    }
}

impl From<tessera_pg::PgStoreError> for ApiError {
    fn from(e: tessera_pg::PgStoreError) -> Self {
        match e {
            // Through the database mapping, so a cancelled statement is a timeout here too.
            tessera_pg::PgStoreError::Sqlx(error) => DbError::Sqlx(error).into(),
            corrupt @ tessera_pg::PgStoreError::Corrupt(_) => {
                tracing::error!(error = %corrupt, "session storage error");
                Self::Internal
            }
        }
    }
}

impl From<AuthError> for ApiError {
    fn from(e: AuthError) -> Self {
        match e {
            AuthError::MalformedHash => Self::Unauthorized,
            other => {
                tracing::error!(error = %other, "auth error");
                Self::Internal
            }
        }
    }
}

/// Handler result alias.
pub type ApiResult<T> = Result<T, ApiError>;

#[cfg(test)]
mod tests {
    use super::{ApiError, ProblemDetails, ProblemKind};
    use axum::body::to_bytes;
    use axum::http::StatusCode;
    use axum::http::header::CONTENT_TYPE;
    use axum::response::{IntoResponse as _, Response};
    use tankovault_domain::Feature;
    use tankovault_service::problem::{IntoProblem as _, PROBLEM_JSON};

    /// Every `ApiError` variant, so the loops below cannot quietly stop covering one.
    ///
    /// The exhaustive match below the list is what makes that hold: a new variant stops this
    /// file compiling, so it cannot reach the wire without someone standing here deciding what
    /// its status and token are. A hand-picked list silently omits variants, and the first ones
    /// it dropped were the three `403`s the console branches on.
    fn every_variant() -> Vec<ApiError> {
        let all = vec![
            ApiError::NotFound,
            ApiError::Conflict("dup".to_owned()),
            ApiError::Unauthorized,
            ApiError::TokenStale,
            ApiError::UseDpopNonce(Some("a-nonce".to_owned())),
            ApiError::InvalidDpopProof,
            ApiError::AccountRequired,
            ApiError::Forbidden,
            ApiError::EmailNotVerified,
            ApiError::Suspended,
            ApiError::Erasing,
            ApiError::StepUpRequired,
            ApiError::MfaEnrolmentRequired,
            ApiError::FeatureDisabled(Feature::AccountsMfa),
            ApiError::BadRequest("bad".to_owned()),
            ApiError::Unavailable,
            ApiError::BadGateway,
            ApiError::GatewayTimeout,
            ApiError::RangeNotSatisfiable,
            ApiError::Internal,
        ];
        for error in &all {
            match error {
                ApiError::NotFound
                | ApiError::Conflict(_)
                | ApiError::Unauthorized
                | ApiError::TokenStale
                | ApiError::UseDpopNonce(_)
                | ApiError::InvalidDpopProof
                | ApiError::AccountRequired
                | ApiError::Forbidden
                | ApiError::EmailNotVerified
                | ApiError::Suspended
                | ApiError::Erasing
                | ApiError::StepUpRequired
                | ApiError::MfaEnrolmentRequired
                | ApiError::FeatureDisabled(_)
                | ApiError::BadRequest(_)
                | ApiError::Unavailable
                | ApiError::BadGateway
                | ApiError::GatewayTimeout
                | ApiError::RangeNotSatisfiable
                | ApiError::Internal => {}
            }
        }
        all
    }

    /// A client tells "refresh and retry" from "retry with this nonce" from "sign out" by the
    /// `WWW-Authenticate` error code (RFC 9449 §7.1); without it a stale token reads as a
    /// sign-out, and a missing nonce cannot be retried at all.
    #[test]
    fn each_credential_refusal_carries_its_challenge() {
        let challenge = |error: ApiError| {
            let response = error.into_response();
            assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
            let header = |name| {
                response
                    .headers()
                    .get(name)
                    .and_then(|v| v.to_str().ok())
                    .map(str::to_owned)
            };
            (header("www-authenticate"), header("dpop-nonce"))
        };
        let (stale, _) = challenge(ApiError::TokenStale);
        assert!(stale.is_some_and(|c| c.contains(r#"error="invalid_token""#)));
        let (proof, _) = challenge(ApiError::InvalidDpopProof);
        assert!(proof.is_some_and(|c| c.contains(r#"error="invalid_dpop_proof""#)));
        let (nonce, value) = challenge(ApiError::UseDpopNonce(Some("n-1".to_owned())));
        assert!(nonce.is_some_and(|c| c.contains(r#"error="use_dpop_nonce""#)));
        assert_eq!(value.as_deref(), Some("n-1"));
        let (signed_out, _) = challenge(ApiError::Unauthorized);
        assert!(signed_out.is_some_and(|c| !c.contains("error=")));
    }

    async fn documented_body(response: Response) -> ProblemDetails {
        let bytes = to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("read body");
        // Deserializing into the *documented* type is the assertion: a member renamed or dropped
        // on either side fails here, and so does a `title` outside the published vocabulary.
        serde_json::from_slice(&bytes).expect("body matches the published schema")
    }

    /// `ProblemDetails` is documentation only: `tankovault_service::problem` builds the runtime
    /// body. Two declarations of one wire shape drift apart, so the published schema is asserted
    /// against a real response instead of trusted.
    #[tokio::test]
    async fn the_documented_schema_matches_the_body_actually_sent() {
        let response = ApiError::NotFound.into_response();
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        assert_eq!(
            response
                .headers()
                .get(CONTENT_TYPE)
                .and_then(|v| v.to_str().ok()),
            Some(PROBLEM_JSON)
        );

        let documented = documented_body(response).await;
        assert_eq!(documented.r#type, "about:blank#not_found");
        assert_eq!(documented.title, ProblemKind::NotFound);
        assert_eq!(documented.status, 404);
        assert_eq!(documented.detail, "resource not found");
    }

    /// Every variant's status must agree with the `status` member in its own body, or a client
    /// that reads one and not the other sees a different error than the one that happened. Every
    /// variant, not a hand-picked list: a hand-picked list omitted the three `403`s the console
    /// branches on, which are the ones a mistake here would hurt most.
    #[tokio::test]
    async fn every_variant_echoes_its_own_status() {
        for error in every_variant() {
            let expected = error.parts().0;
            let response = error.into_response();
            assert_eq!(response.status(), expected);

            let documented = documented_body(response).await;
            assert_eq!(documented.status, expected.as_u16());
            assert_eq!(
                documented.r#type,
                format!("about:blank#{}", documented.title.as_str())
            );
            assert!(expected.is_client_error() || expected.is_server_error());
        }
    }

    /// The vocabulary published in `openapi.json` is closed, so a token emitted on an API route
    /// but missing from it deserialises as nothing at all in the generated client: the caller
    /// gets `InvalidResponsePayload` and the server's message is lost. This is what proves the
    /// list may be closed: it has to name *every* producer, and two of them never build an
    /// `ApiError`.
    #[test]
    fn every_problem_body_an_api_route_can_emit_is_in_the_vocabulary() {
        let published: Vec<&str> = ProblemKind::ALL.iter().map(|k| k.as_str()).collect();

        for error in every_variant() {
            let kind = error.parts().1;
            assert!(
                published.contains(&kind.as_str()),
                "`{}` is emitted but not published",
                kind.as_str()
            );
        }

        // The shared middleware writes its problem body by hand, not through `ApiError`,
        // so neither of these is reachable from the loop above.
        for kind in [
            tankovault_service::ratelimit::RATE_LIMITED_KIND,
            tankovault_service::flags::FEATURE_DISABLED_KIND,
        ] {
            assert!(
                published.contains(&kind),
                "the shared middleware emits `{kind}`, which the API does not publish"
            );
        }
    }

    /// The token is the contract; `ProblemKind`'s serde encoding and its `as_str` are two ways of
    /// spelling it, and only one of them reaches the wire.
    #[test]
    fn the_serde_encoding_and_the_wire_token_agree() {
        for kind in ProblemKind::ALL {
            assert_eq!(
                serde_json::to_value(kind).expect("kind serializes"),
                serde_json::Value::String(kind.as_str().to_owned())
            );
        }
    }

    /// The internal variant must not put its cause on the wire.
    #[test]
    fn the_internal_variant_says_nothing() {
        let problem = ApiError::Internal.into_problem();
        assert_eq!(problem.detail, "internal server error");
    }
}
