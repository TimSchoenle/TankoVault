//! Tests what a switched-off feature actually does to a real request: that the gate layer is
//! mounted, that `tankovault_api::route_features` names paths that actually exist, and that a
//! disabled route gets the documented answer instead of running anyway. `crates/service`'s unit
//! tests cover only the resolution logic, not this end-to-end path.

#![cfg(feature = "integration")]

use axum::http::StatusCode;
use tankovault_api_test_support::{TestApp, TestConfig};
use tankovault_domain::{AccountStatus, Feature};

/// A gated route answers `404` with the RFC 9457 body, and the body names the feature.
///
/// `404`, not `403`: a disabled feature is not part of the deployment's API, whereas `403` would
/// falsely claim a permission problem. Naming the feature lets an operator debug the 404 from the
/// response alone.
#[tokio::test]
async fn a_disabled_feature_answers_404_and_names_itself() {
    let app = TestApp::spawn_with(
        TestConfig::new()
            .without_rate_limiting()
            .with_features_disabled(&[Feature::TrackingWatchlist]),
    )
    .await;
    let user = app.seed_user("reader", &[], AccountStatus::Active).await;
    let token = app.bearer(user);

    let (status, body) = app
        .call("GET", "/v1/me/watchlist", Some(&token), None)
        .await;

    assert_eq!(
        status,
        StatusCode::NOT_FOUND,
        "a switched-off feature is absent, not forbidden"
    );
    assert_eq!(body["title"], "feature_disabled");
    assert_eq!(
        body["feature"], "tracking.watchlist",
        "the body must name the feature, or an operator cannot act on the 404"
    );
    assert_eq!(
        body["status"], 404,
        "RFC 9457 requires the body's status member to echo the HTTP one"
    );
}

/// Switching one feature off leaves every other route alone.
///
/// Rules out a prefix rule wider than it looks: `/v1/me` prefixes the entire signed-in surface,
/// so `route_features` gates by exact path, and a regression there would look like a one-word
/// table change while taking down the whole application.
#[tokio::test]
async fn switching_off_self_erasure_leaves_the_rest_of_the_signed_in_surface_alone() {
    let app = TestApp::spawn_with(
        TestConfig::new()
            .without_rate_limiting()
            .with_features_disabled(&[Feature::PrivacySelfErasure]),
    )
    .await;
    let user = app.seed_user("reader", &[], AccountStatus::Active).await;
    let token = app.bearer(user);

    let (status, _) = app.call("DELETE", "/v1/me", Some(&token), None).await;
    assert_eq!(
        status,
        StatusCode::NOT_FOUND,
        "self-service erasure is the route that was switched off"
    );

    for path in ["/v1/me/watchlist", "/v1/me/notifications", "/v1/me/stats"] {
        let (status, _) = app.call("GET", path, Some(&token), None).await;
        assert_ne!(
            status,
            StatusCode::NOT_FOUND,
            "`{path}` shares the `/v1/me` prefix but not the flag; gating that prefix rather \
             than the exact path would take the whole signed-in surface down"
        );
    }
}

/// With every feature on, the same route behaves normally.
///
/// Not redundant with the tests above: a gate that answered `404` unconditionally would pass
/// both and break the deployment. This proves the `404` came from the flag, not a mis-mounted
/// layer.
#[tokio::test]
async fn the_same_route_is_reachable_with_the_feature_on() {
    let app = TestApp::spawn_with(TestConfig::new().without_rate_limiting()).await;
    let user = app.seed_user("reader", &[], AccountStatus::Active).await;
    let token = app.bearer(user);

    let (status, _) = app
        .call("GET", "/v1/me/watchlist", Some(&token), None)
        .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "the watchlist must serve normally when its feature is on"
    );
}

/// Background exports switched off close exactly tabula's router under `/v1/privacy`: the
/// request queue under `/v1/me/privacy` stays open.
#[tokio::test]
async fn export_jobs_off_leave_the_request_queue_alone() {
    let app = TestApp::spawn_with(
        TestConfig::new()
            .without_rate_limiting()
            .with_features_disabled(&[Feature::PrivacyAsyncExport]),
    )
    .await;
    let user = app.seed_user("reader", &[], AccountStatus::Active).await;
    let token = app.bearer(user);

    let (status, body) = app
        .call("GET", "/v1/privacy/requests", Some(&token), None)
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(body["feature"], "privacy.async_export");

    let grant = app.enrolled_and_elevated(user).await;
    let job = uuid::Uuid::now_v7();
    for (method, path) in [
        ("POST", "/v1/privacy/exports".to_owned()),
        ("DELETE", format!("/v1/privacy/requests/{job}")),
        ("DELETE", format!("/v1/privacy/requests/{job}/volumes")),
        (
            "POST",
            format!("/v1/privacy/requests/{job}/volumes/1/tickets"),
        ),
        ("GET", "/v1/privacy/downloads/some-ticket".to_owned()),
    ] {
        let (status, body) = app
            .call_elevated(method, &path, Some(&token), Some(&grant), None)
            .await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{method} {path}");
        assert_eq!(body["feature"], "privacy.async_export", "{method} {path}");
    }

    let (status, _) = app
        .call("GET", "/v1/me/privacy/requests", Some(&token), None)
        .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "the request queue is a different flag"
    );
}

/// With the flag on, a second request while one export is active returns that export instead
/// of starting another, and another account cannot read it: its id answers `404`, the same as an
/// unknown one.
#[tokio::test]
async fn an_export_job_is_one_at_a_time_and_owner_scoped() {
    let app = TestApp::spawn_with(
        TestConfig::new()
            .without_rate_limiting()
            .with_features_enabled(&[Feature::PrivacyAsyncExport]),
    )
    .await;
    let owner = app.seed_user("owner", &[], AccountStatus::Active).await;
    let token = app.bearer(owner);
    let grant = app.enrolled_and_elevated(owner).await;

    let (status, created) = app
        .call_elevated(
            "POST",
            "/v1/privacy/exports",
            Some(&token),
            Some(&grant),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    assert_eq!(created["created"], true);
    assert_eq!(created["request"]["status"], "queued");
    let id = created["request"]["id"]
        .as_str()
        .expect("job id")
        .to_owned();

    let (status, again) = app
        .call_elevated(
            "POST",
            "/v1/privacy/exports",
            Some(&token),
            Some(&grant),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::OK, "one active export per account");
    assert_eq!(again["created"], false);
    assert_eq!(again["request"]["id"], id.as_str());

    let (status, list) = app
        .call("GET", "/v1/privacy/requests", Some(&token), None)
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(list["requests"].as_array().map(Vec::len), Some(1));

    let path = format!("/v1/privacy/requests/{id}");
    let (status, _) = app.call("GET", &path, Some(&token), None).await;
    assert_eq!(status, StatusCode::OK);

    let other = app.seed_user("other", &[], AccountStatus::Active).await;
    let (status, _) = app.call("GET", &path, Some(&app.bearer(other)), None).await;
    assert_eq!(
        status,
        StatusCode::NOT_FOUND,
        "another account's job is not disclosed"
    );

    assert!(
        app.audit
            .events()
            .iter()
            .any(|e| e.action == "account.export.requested"),
        "starting an export job is audited"
    );
}

/// Every prefix the API's route table gates still matches a published route: the anti-rot check
/// a `crates/service` unit test can't write, since `RouteFeatures` is a table of path strings a
/// rename can leave stale. Read out of the committed `openapi.json`.
///
/// # The bug this pins
///
/// `/v1/me/chapter-progress` was gated but no route ever had that path. The external-sync
/// suffixes are exempted by deriving from `tankovault_contracts::sync`, not by listing them,
/// so a suffix added there is exempted automatically.
#[tokio::test]
async fn every_gated_prefix_still_matches_a_published_route() {
    const SPEC: &str = include_str!("../../../openapi.json");
    let spec: serde_json::Value = serde_json::from_str(SPEC).expect("openapi.json parses");
    let published: Vec<&str> = spec["paths"]
        .as_object()
        .expect("the document declares paths")
        .keys()
        .map(String::as_str)
        .collect();

    let shared_sync: Vec<String> = tankovault_contracts::sync::sync_route_features()
        .iter()
        .map(|(suffix, _)| format!("/v1/me/sync{suffix}"))
        .collect();

    // The exemption is only sound while the surface it exempts still exists.
    assert!(
        published.iter().any(|path| path.starts_with("/v1/me/sync")),
        "the external-sync surface is exempted from the check below because it is gated \
         from a shared declaration; if the API stops publishing it, the exemption is covering \
         a real disappearance"
    );

    for (prefix, feature) in tankovault_api::route_features().rules() {
        if shared_sync.iter().any(|shared| shared == prefix) {
            continue;
        }
        assert!(
            published.iter().any(|path| path.starts_with(prefix)),
            "`{prefix}` is gated behind `{}`, but no published route begins with it — either \
             the route was renamed and its gate left behind, or the gate names a path that \
             never existed. Both leave the route ungated.",
            feature.key()
        );
    }
}

async fn account_status(app: &TestApp, user: tankovault_domain::UserId) -> Option<String> {
    sqlx::query_scalar("SELECT status::text FROM users WHERE id = $1")
        .bind(user.as_uuid())
        .fetch_optional(&app.db.pool)
        .await
        .expect("read status")
}

fn erasure_flag(on: bool) -> TestConfig {
    let cfg = TestConfig::new().without_rate_limiting();
    if on {
        cfg.with_features_enabled(&[Feature::PrivacyAsyncErasure])
    } else {
        cfg
    }
}

/// `privacy.async_erasure` decides what `DELETE /v1/me` does: off, the account is deleted in the
/// request (`204`); on, it is frozen and queued (`202` with the job), and the caller's own token
/// is refused at once with the erasing problem type.
#[tokio::test]
async fn self_erasure_follows_the_async_erasure_flag() {
    for on in [false, true] {
        let app = TestApp::spawn_with(erasure_flag(on)).await;
        let user = app.seed_user("leaver", &[], AccountStatus::Active).await;
        let token = app.bearer(user);
        let grant = app.enrolled_and_elevated(user).await;
        let (status, body) = app
            .call_elevated(
                "DELETE",
                "/v1/me",
                Some(&token),
                Some(&grant),
                Some(serde_json::json!({ "confirm_username": "leaver" })),
            )
            .await;
        if on {
            assert_eq!(status, StatusCode::ACCEPTED, "{body}");
            assert_eq!(body["status"], "queued");
            assert_eq!(body["sessions_revoked"], true);
            assert_eq!(account_status(&app, user).await.as_deref(), Some("erasing"));
            let (status, body) = app.call("GET", "/v1/me/sessions", Some(&token), None).await;
            assert_eq!(status, StatusCode::FORBIDDEN);
            assert_eq!(body["title"], "account_erasing");
        } else {
            assert_eq!(status, StatusCode::NO_CONTENT, "{body}");
            assert_eq!(account_status(&app, user).await, None);
        }
    }
}

/// Administrative erasure: `204` with the flag off, `202` with the job with it on, and the
/// caller's own account refused before anything is frozen.
#[tokio::test]
async fn administrative_erasure_follows_the_async_erasure_flag() {
    use tankovault_domain::Permission;
    for on in [false, true] {
        let app = TestApp::spawn_with(erasure_flag(on)).await;
        let admin = app
            .seed_user(
                "eraser",
                &[Permission::UsersDelete, Permission::UsersRead],
                AccountStatus::Active,
            )
            .await;
        let token = app.bearer(admin);
        let grant = app.enrolled_and_elevated(admin).await;
        let target = app.seed_user("target", &[], AccountStatus::Active).await;

        let own = format!("/v1/admin/users/{}", admin.as_uuid());
        let (status, _) = app
            .call_elevated(
                "DELETE",
                &own,
                Some(&token),
                Some(&grant),
                Some(serde_json::json!({ "confirm_username": "eraser" })),
            )
            .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "own account, flag {on}");
        assert_eq!(account_status(&app, admin).await.as_deref(), Some("active"));

        let path = format!("/v1/admin/users/{}", target.as_uuid());
        let (status, body) = app
            .call_elevated(
                "DELETE",
                &path,
                Some(&token),
                Some(&grant),
                Some(serde_json::json!({ "confirm_username": "target" })),
            )
            .await;
        if on {
            assert_eq!(status, StatusCode::ACCEPTED, "{body}");
            assert_eq!(body["status"], "queued");
            assert_eq!(
                account_status(&app, target).await.as_deref(),
                Some("erasing")
            );
        } else {
            assert_eq!(status, StatusCode::NO_CONTENT, "{body}");
            assert_eq!(account_status(&app, target).await, None);
        }
    }
}

/// Fulfilling an erasure request: off, the request is resolved and the account deleted in one
/// call (`200`); on, the account is frozen (`202`) and the request stays open for the job's
/// finalise to resolve. The super user is refused before any freeze either way.
#[tokio::test]
async fn fulfilling_an_erasure_request_follows_the_async_erasure_flag() {
    use tankovault_domain::Permission;
    for on in [false, true] {
        let app = TestApp::spawn_with(erasure_flag(on)).await;
        let operator = app
            .seed_user(
                "operator",
                &[Permission::PrivacyWrite, Permission::UsersDelete],
                AccountStatus::Active,
            )
            .await;
        let token = app.bearer(operator);
        let grant = app.enrolled_and_elevated(operator).await;
        let subject = app.seed_user("subject", &[], AccountStatus::Active).await;
        let owner = app
            .seed_user("owner", &[Permission::SuperUser], AccountStatus::Active)
            .await;
        let request = |user: tankovault_domain::UserId| {
            let pool = app.db.pool.clone();
            async move {
                sqlx::query_scalar::<_, uuid::Uuid>(
                    "INSERT INTO gdpr_requests (user_id, kind) VALUES ($1, 'erasure') RETURNING id",
                )
                .bind(user.as_uuid())
                .fetch_one(&pool)
                .await
                .expect("request")
            }
        };

        let refused = request(owner).await;
        let (status, _) = app
            .call_elevated(
                "POST",
                &format!("/v1/admin/privacy/requests/{refused}/fulfil-erasure"),
                Some(&token),
                Some(&grant),
                Some(serde_json::json!({ "confirm_username": "owner" })),
            )
            .await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "super user, flag {on}");
        assert_eq!(account_status(&app, owner).await.as_deref(), Some("active"));

        let id = request(subject).await;
        let (status, body) = app
            .call_elevated(
                "POST",
                &format!("/v1/admin/privacy/requests/{id}/fulfil-erasure"),
                Some(&token),
                Some(&grant),
                Some(serde_json::json!({ "confirm_username": "subject" })),
            )
            .await;
        let resolved: String =
            sqlx::query_scalar("SELECT status::text FROM gdpr_requests WHERE id = $1")
                .bind(id)
                .fetch_one(&app.db.pool)
                .await
                .expect("read");
        if on {
            assert_eq!(status, StatusCode::ACCEPTED, "{body}");
            assert_eq!(body["status"], "queued");
            assert_eq!(
                resolved, "pending",
                "the job's finalise resolves it, not this call"
            );
            assert_eq!(
                account_status(&app, subject).await.as_deref(),
                Some("erasing")
            );
        } else {
            assert_eq!(status, StatusCode::OK, "{body}");
            assert_eq!(resolved, "completed");
            assert_eq!(account_status(&app, subject).await, None);
        }
    }
}

/// The operator's erasure-job routes are withdrawn with the flag off and answer with it on.
#[tokio::test]
async fn the_erasure_job_routes_follow_the_async_erasure_flag() {
    use tankovault_domain::Permission;
    for on in [false, true] {
        let app = TestApp::spawn_with(erasure_flag(on)).await;
        let operator = app
            .seed_user(
                "operator",
                &[Permission::PrivacyRead],
                AccountStatus::Active,
            )
            .await;
        app.seed_totp(operator).await;
        let (status, body) = app
            .call(
                "GET",
                "/v1/admin/privacy/jobs",
                Some(&app.bearer(operator)),
                None,
            )
            .await;
        if on {
            assert_eq!(status, StatusCode::OK, "{body}");
        } else {
            assert_eq!(status, StatusCode::NOT_FOUND);
            assert_eq!(body["feature"], "privacy.async_erasure");
        }
    }
}
