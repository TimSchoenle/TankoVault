//! Owns the adapter dry-run: `POST /internal/providers/{id}/test`, proxied from the API. Runs
//! through [`Engine::provider_context`] so it shares the provider's cached fetch stack and
//! rate limiter with scans, instead of getting a private request budget.

use std::sync::Arc;
use std::time::Duration;

use axum::extract::{Path, State};
use axum::http::{Method, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::{Json, Router, routing::post};
use tankovault_contracts::internal::{
    AdapterDryRun, AdapterTestRequest, ChapterItem, ChapterListing, LatestItem, LatestSample,
    Probe, SeriesMeta, SeriesSample,
};
use tankovault_domain::ProviderId;
use tankovault_service::InternalRoute;
use tankovault_service::problem::{IntoProblem, Problem};

use crate::engine::Engine;

/// How long a dry run may take before it is abandoned.
///
/// Shorter than the API's own upstream request timeout, so a hung provider surfaces here as a
/// timeout with a useful message instead of there as an opaque gateway error.
const DRY_RUN_TIMEOUT: Duration = Duration::from_secs(25);

/// Everything that can go wrong before a sample exists.
///
/// An adapter failure is not one of these: that's what the operator ran this to find
/// out, so it's reported in the `200` body as `{"ok": false, "error": …}`.
#[derive(Debug, thiserror::Error)]
pub(crate) enum DryRunError {
    #[error("provider not found")]
    NotFound,
    #[error("adapter build failed: {0}")]
    BuildFailed(String),
    #[error("adapter test timed out")]
    TimedOut,
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
}

impl IntoProblem for DryRunError {
    fn into_problem(self) -> Problem {
        match self {
            Self::NotFound => Problem::new(StatusCode::NOT_FOUND, "not_found", self.to_string()),
            Self::BuildFailed(_) | Self::TimedOut => {
                Problem::new(StatusCode::BAD_REQUEST, "bad_request", self.to_string())
            }
            Self::Internal(e) => {
                tracing::error!(error = %e, "adapter dry run failed");
                Problem::internal()
            }
        }
    }
}

impl IntoResponse for DryRunError {
    fn into_response(self) -> Response {
        self.into_problem().into_response()
    }
}

// Shared with `services/api`, so the router, the table below and the caller name one path.
use tankovault_contracts::routes::worker::TEST_ADAPTER;

/// The dry-run route, merged into the worker's internally-authenticated router, not
/// into `ops_router`, which stays reachable without a credential.
pub(crate) fn router(engine: Arc<Engine>) -> Router {
    Router::new()
        .route(TEST_ADAPTER, post(test_adapter))
        .with_state(engine)
}

/// Who may reach this service's privileged routes.
///
/// `api` alone: the dry-run runs the crawl stack against an operator-named provider, and the
/// console is the only thing that asks for it. The worker itself is a *caller* elsewhere in the
/// tier (it drives `challenge-solver` and `render`), and under one shared token its credential
/// would also open this route.
pub(crate) static INTERNAL_ROUTES: &[InternalRoute] = &[InternalRoute {
    method: Method::POST,
    path: TEST_ADAPTER,
    callers: &["api"],
}];

/// Runs the provider's adapter against the live site and returns whatever it parsed.
async fn test_adapter(
    State(engine): State<Arc<Engine>>,
    Path(id): Path<ProviderId>,
    body: Option<Json<AdapterTestRequest>>,
) -> Result<Json<AdapterDryRun>, DryRunError> {
    let req = body.map_or_default(|b| b.0);
    let provider = tankovault_db::repo::providers::get(&engine.pool, id)
        .await
        .map_err(|e| match e {
            tankovault_db::DbError::NotFound => DryRunError::NotFound,
            other => DryRunError::Internal(other.into()),
        })?;

    let (adapter, ctx) = engine
        .provider_context(&provider)
        .map_err(|e| DryRunError::BuildFailed(e.to_string()))?;

    let sample = tokio::time::timeout(DRY_RUN_TIMEOUT, async {
        let latest = match adapter.list_latest(&ctx).await {
            Ok(items) => Probe::Ok(LatestSample {
                items: items
                    .into_iter()
                    .take(10)
                    .map(|u| LatestItem {
                        path: u.path,
                        title: u.title,
                        latest_chapter: u.latest_chapter,
                    })
                    .collect(),
            }),
            Err(e) => Probe::Failed(e.to_string()),
        };
        let series = match req.path.as_deref() {
            Some(path) => {
                let meta = match adapter.fetch_series(&ctx, path).await {
                    Ok(m) => Probe::Ok(SeriesMeta {
                        title: m.title,
                        alt_titles: m.alt_titles,
                        description: m.description,
                        cover_url: m.cover_url,
                        tags: m.tags,
                        status: m.status,
                        content_type: m.content_type,
                    }),
                    Err(e) => Probe::Failed(e.to_string()),
                };
                let chapters = match adapter.fetch_chapters(&ctx, path).await {
                    Ok(list) => Probe::Ok(ChapterListing {
                        count: list.len(),
                        sample: list
                            .into_iter()
                            .take(10)
                            .map(|c| ChapterItem {
                                number: c.number,
                                title: c.title,
                                path: c.path,
                            })
                            .collect(),
                    }),
                    Err(e) => Probe::Failed(e.to_string()),
                };
                Some(SeriesSample { meta, chapters })
            }
            None => None,
        };
        AdapterDryRun {
            provider: provider.slug.clone(),
            base_url: provider.base_url.clone(),
            latest,
            series,
        }
    })
    .await
    .map_err(|_| DryRunError::TimedOut)?;

    Ok(Json(sample))
}

#[cfg(test)]
mod tests {
    use super::DryRunError;
    use axum::http::StatusCode;
    use tankovault_service::problem::IntoProblem as _;

    /// The status must mean "the request was wrong", never "the adapter was"; otherwise
    /// the console shows a red banner for the answer the operator asked for.
    #[test]
    fn only_a_request_level_failure_is_an_error_status() {
        assert_eq!(
            DryRunError::NotFound.into_problem().status,
            StatusCode::NOT_FOUND
        );
        assert_eq!(
            DryRunError::BuildFailed("bad selector".to_owned())
                .into_problem()
                .status,
            StatusCode::BAD_REQUEST
        );
        assert_eq!(
            DryRunError::TimedOut.into_problem().status,
            StatusCode::BAD_REQUEST
        );
    }

    /// An internal failure must not put its `Display` on the wire: `DbError` can carry
    /// connection strings and SQL.
    #[test]
    fn an_internal_failure_discloses_nothing() {
        let problem = DryRunError::Internal(anyhow::anyhow!(
            "connection to postgres://user:hunter2@db/tankovault failed"
        ))
        .into_problem();
        assert_eq!(problem.status, StatusCode::INTERNAL_SERVER_ERROR);
        assert!(!problem.detail.contains("hunter2"));
    }
}
