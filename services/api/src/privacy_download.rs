//! Owns the download of an export volume, the one route whose credential is in its path.
//!
//! The ticket must not reach a log, a span or an error: the shared HTTP stack redacts every path
//! under [`EXPORT_DOWNLOAD_PREFIX`](tankovault_service::http::EXPORT_DOWNLOAD_PREFIX) before anything
//! that records a URI runs.

use crate::audit::audit_download;
use crate::error::{ApiError, ApiResult};
use crate::openapi::ME_ACCOUNT_TAG;
use crate::state::{AppState, ClientContext};
use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::{HeaderName, HeaderValue, Method, header};
use axum::response::Response;
use base64::Engine as _;
use secrecy::SecretString;
use tankovault_domain::{AccountStatus, UserId};

const CONTENT_DIGEST: HeaderName = HeaderName::from_static("content-digest");

/// Download an export volume
///
/// Streams one volume of a personal-data export as a ZIP archive. The single-use ticket in the
/// path is the credential, from `POST /v1/me/privacy/exports/{id}/volumes/{n}/ticket`: no bearer
/// token is read. A ticket that is unknown, spent or expired, or whose volume is gone, answers
/// `404`.
///
/// The body is authenticated as it is sent. A connection that closes before `Content-Length` bytes
/// did not deliver the archive.
#[utoipa::path(
    get,
    path = "/v1/privacy/downloads/{ticket}",
    tag = ME_ACCOUNT_TAG,
    params(("ticket" = String, Path, description = "Single-use download ticket")),
    responses(
        (status = 200, description = "The archive", body = Vec<u8>, content_type = "application/zip"),
        (status = 404, description = "no such ticket, or background export jobs are switched off", body = crate::error::ProblemDetails),
        (status = 500, description = "the archive cannot be read", body = crate::error::ProblemDetails),
    )
)]
pub async fn download_export_volume(
    State(state): State<AppState>,
    client: ClientContext,
    method: Method,
    Path(ticket): Path<String>,
) -> ApiResult<Response> {
    // axum routes `HEAD` here too: a link preview must not spend the ticket.
    if method != Method::GET {
        return Err(ApiError::NotFound);
    }
    let ticket = SecretString::from(ticket);
    let blobs = state.export_jobs.blobs()?;
    let download = state
        .export_jobs
        .redeem(&ticket)
        .await?
        .ok_or(ApiError::NotFound)?;

    // `AuthUser` is not read here, so a suspended or erased account is refused by hand.
    let subject = UserId::from_uuid(download.subject);
    let principal = tankovault_db::repo::permissions::resolve(&state.pool, subject).await?;
    if principal.is_none_or(|p| p.status != AccountStatus::Active) {
        return Err(ApiError::NotFound);
    }

    let body = match state.export_jobs.open(blobs.as_ref(), &download).await {
        Ok(body) => body,
        Err(error) => {
            // Nothing was sent: our failure must not use up the subject's downloads.
            state.export_jobs.refund(&download).await;
            return Err(error);
        }
    };
    audit_download(&state, &client, subject, download.job, download.volume).await;

    // An error in the stream aborts the connection short of `Content-Length`, so a truncated
    // archive never looks complete.
    let mut response = Response::new(Body::from_stream(body));
    let headers = response.headers_mut();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/zip"),
    );
    headers.insert(header::CONTENT_LENGTH, HeaderValue::from(download.bytes));
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        header::CONTENT_DISPOSITION,
        value(&format!("attachment; filename=\"{}\"", download.file_name))?,
    );
    headers.insert(CONTENT_DIGEST, value(&content_digest(&download.sha256)?)?);
    Ok(response)
}

fn value(text: &str) -> Result<HeaderValue, ApiError> {
    HeaderValue::from_str(text).map_err(|_| ApiError::Internal)
}

/// The RFC 9530 field for a lowercase hex sha256.
fn content_digest(sha256: &str) -> Result<String, ApiError> {
    let bytes = (0..sha256.len())
        .step_by(2)
        .map(|at| {
            sha256
                .get(at..at + 2)
                .and_then(|pair| u8::from_str_radix(pair, 16).ok())
        })
        .collect::<Option<Vec<u8>>>()
        .filter(|bytes| bytes.len() == 32)
        .ok_or(ApiError::Internal)?;
    let encoded = base64::engine::general_purpose::STANDARD.encode(bytes);
    Ok(format!("sha-256=:{encoded}:"))
}

#[cfg(test)]
mod tests {
    use super::content_digest;

    #[test]
    fn the_digest_is_the_rfc_9530_form() {
        // sha256 of the empty string.
        let hex = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";
        assert_eq!(
            content_digest(hex).ok().as_deref(),
            Some("sha-256=:47DEQpj8HBSa+/TImW+5JCeuQeRkm5NMpJWZG3hSuFU=:")
        );
        for bad in ["", "e3", "zz", &hex[1..], "€€€"] {
            assert!(content_digest(bad).is_err(), "{bad:?} was accepted");
        }
    }
}
