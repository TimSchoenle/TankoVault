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
use axum::http::{HeaderMap, HeaderName, HeaderValue, Method, StatusCode, header};
use axum::response::{IntoResponse as _, Response};
use base64::Engine as _;
use secrecy::SecretString;
use tankovault_domain::{AccountStatus, UserId};

const CONTENT_DIGEST: HeaderName = HeaderName::from_static("content-digest");
const REPR_DIGEST: HeaderName = HeaderName::from_static("repr-digest");

/// Download an export volume
///
/// Streams one volume of a personal-data export as a ZIP archive. The single-use ticket in the
/// path is the credential, from `POST /v1/me/privacy/exports/{id}/volumes/{n}/ticket`: no bearer
/// token is read. A ticket that is unknown, spent or expired, or whose volume is gone, answers
/// `404`.
///
/// The body is authenticated as it is sent. A connection that closes before `Content-Length` bytes
/// did not deliver the archive.
///
/// A single `Range: bytes=start-end`, `bytes=start-` or `bytes=-suffix` resumes an interrupted
/// download with `206` and `Content-Range`; the ticket is spent either way, so each resume needs a
/// new ticket, and each counts as a download. A range past the end answers `416` and costs no
/// download. Several ranges in one header are answered with the whole archive.
#[utoipa::path(
    get,
    path = "/v1/privacy/downloads/{ticket}",
    tag = ME_ACCOUNT_TAG,
    // `Range` is the standard HTTP header and is described above, not declared: the generated
    // client cannot take an optional header parameter.
    params(("ticket" = String, Path, description = "Single-use download ticket")),
    responses(
        (status = 200, description = "The archive", body = Vec<u8>, content_type = "application/zip"),
        (status = 206, description = "The requested range of the archive", body = Vec<u8>, content_type = "application/zip"),
        (status = 416, description = "the range starts past the end of the archive", body = crate::error::ProblemDetails),
        (status = 404, description = "no such ticket, or background export jobs are switched off", body = crate::error::ProblemDetails),
        (status = 500, description = "the archive cannot be read", body = crate::error::ProblemDetails),
    )
)]
pub async fn download_export_volume(
    State(state): State<AppState>,
    client: ClientContext,
    method: Method,
    headers: HeaderMap,
    Path(ticket): Path<String>,
) -> ApiResult<Response> {
    // axum routes `HEAD` here too: a link preview must not spend the ticket.
    if method != Method::GET {
        return Err(ApiError::NotFound);
    }
    let ticket = SecretString::from(ticket);
    let range = headers
        .get(header::RANGE)
        .and_then(|v| v.to_str().ok())
        .and_then(ByteRange::parse);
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

    // Counting: a ticket is single-use and is spent by `redeem` above, which counts one download
    // of this volume. That is the only place a download is counted, so it is once per ticket,
    // whatever range the request asked for; a resumed download mints a new ticket and counts
    // again. A response that sends nothing (an unsatisfiable range, a volume that will not
    // open) refunds it.
    let span = match range.map(|r| r.resolve(download.bytes)) {
        None => None,
        Some(Some(span)) => Some(span),
        Some(None) => {
            state.export_jobs.refund(&download).await;
            let mut response = ApiError::RangeNotSatisfiable.into_response();
            let headers = response.headers_mut();
            headers.insert(
                header::CONTENT_RANGE,
                value(&format!("bytes */{}", download.bytes))?,
            );
            headers.insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
            headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
            return Ok(response);
        }
    };

    let opened = match span {
        Some((start, end)) => {
            state
                .export_jobs
                .open_range(blobs.as_ref(), &download, start, end)
                .await
        }
        None => state.export_jobs.open(blobs.as_ref(), &download).await,
    };
    let body = match opened {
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
    headers.insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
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
    let digest = content_digest(&download.sha256)?;
    if let Some((start, end)) = span {
        *response.status_mut() = StatusCode::PARTIAL_CONTENT;
        let headers = response.headers_mut();
        headers.insert(header::CONTENT_LENGTH, HeaderValue::from(end - start));
        headers.insert(
            header::CONTENT_RANGE,
            value(&format!("bytes {start}-{}/{}", end - 1, download.bytes))?,
        );
        // The digest is of the whole archive, which this body is only part of (RFC 9530).
        headers.insert(REPR_DIGEST, value(&digest)?);
    } else {
        let headers = response.headers_mut();
        headers.insert(header::CONTENT_LENGTH, HeaderValue::from(download.bytes));
        headers.insert(CONTENT_DIGEST, value(&digest)?);
    }
    Ok(response)
}

/// One byte range from a `Range` header, before the archive's size is known.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ByteRange {
    /// `bytes=a-b`, both inclusive.
    Bounded(u64, u64),
    /// `bytes=a-`.
    From(u64),
    /// `bytes=-n`: the last `n` bytes.
    Suffix(u64),
}

impl ByteRange {
    /// The single range in `header`, or `None` for a header to ignore: another unit, a malformed
    /// range, or several ranges, which are answered with the whole archive (RFC 9110 §14.2 lets a
    /// server ignore `Range`).
    fn parse(header: &str) -> Option<Self> {
        let spec = header.trim().strip_prefix("bytes=")?.trim();
        if spec.contains(',') {
            return None;
        }
        let (first, last) = spec.split_once('-')?;
        let number = |text: &str| -> Option<u64> {
            let text = text.trim();
            (!text.is_empty() && text.bytes().all(|b| b.is_ascii_digit()))
                .then(|| text.parse().ok())
                .flatten()
        };
        match (first.trim().is_empty(), last.trim().is_empty()) {
            (true, false) => Some(Self::Suffix(number(last)?)),
            (false, true) => Some(Self::From(number(first)?)),
            (false, false) => {
                let (a, b) = (number(first)?, number(last)?);
                (a <= b).then_some(Self::Bounded(a, b))
            }
            (true, true) => None,
        }
    }

    /// The half-open span this range covers in `size` bytes, or `None` when it cannot be
    /// satisfied.
    fn resolve(self, size: u64) -> Option<(u64, u64)> {
        let (start, end) = match self {
            Self::Bounded(a, b) => (a, b.saturating_add(1).min(size)),
            Self::From(a) => (a, size),
            Self::Suffix(n) => (size.saturating_sub(n), size),
        };
        (start < end).then_some((start, end))
    }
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
    use super::{ByteRange, content_digest};

    #[test]
    fn one_range_is_read_and_anything_else_is_ignored() {
        assert_eq!(
            ByteRange::parse("bytes=0-99"),
            Some(ByteRange::Bounded(0, 99))
        );
        assert_eq!(ByteRange::parse("bytes=100-"), Some(ByteRange::From(100)));
        assert_eq!(ByteRange::parse("bytes=-5"), Some(ByteRange::Suffix(5)));
        assert_eq!(
            ByteRange::parse(" bytes= 7 - 9 "),
            Some(ByteRange::Bounded(7, 9))
        );
        for ignored in [
            "bytes=0-1,5-9",
            "items=0-1",
            "bytes=9-1",
            "bytes=-",
            "bytes=a-b",
            "bytes=+1-2",
            "bytes=99999999999999999999999-",
            "",
        ] {
            assert_eq!(ByteRange::parse(ignored), None, "{ignored:?}");
        }
    }

    #[test]
    fn a_range_resolves_against_the_size_or_is_unsatisfiable() {
        assert_eq!(ByteRange::Bounded(0, 9).resolve(100), Some((0, 10)));
        assert_eq!(ByteRange::Bounded(90, 500).resolve(100), Some((90, 100)));
        assert_eq!(ByteRange::From(99).resolve(100), Some((99, 100)));
        assert_eq!(ByteRange::Suffix(500).resolve(100), Some((0, 100)));
        assert_eq!(ByteRange::From(100).resolve(100), None);
        assert_eq!(ByteRange::Bounded(100, 200).resolve(100), None);
        assert_eq!(ByteRange::Suffix(0).resolve(100), None);
    }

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
