//! Restriction of processing and objection through the API: the operator's resolution with the
//! purposes it stops, the subject's list, the announced lift, and the recommendations a
//! restricted reader is served.
//!
//! Gated behind the `integration` feature (requires Docker).
#![cfg(feature = "integration")]

use axum::http::StatusCode;
use serde_json::{Value, json};
use tankovault_api_test_support::{TestApp, TestConfig};
use tankovault_db::repo::users::mfa::StepUpMethod;
use tankovault_domain::{AccountStatus, Feature, Permission, UserId};

async fn app() -> TestApp {
    TestApp::spawn_with(
        TestConfig::new()
            .without_rate_limiting()
            .with_features_enabled(&[Feature::PrivacyRequests]),
    )
    .await
}

struct Operator {
    bearer: String,
    grant: String,
}

async fn operator(app: &TestApp) -> Operator {
    let user = app
        .seed_user(
            "operator",
            &[Permission::PrivacyRead, Permission::PrivacyWrite],
            AccountStatus::Active,
        )
        .await;
    app.seed_totp(user).await;
    Operator {
        bearer: app.bearer(user),
        grant: app.step_up(user, StepUpMethod::Totp).await,
    }
}

async fn file(app: &TestApp, user: UserId, kind: &str) -> String {
    let id = tankovault_db::repo::gdpr::create(
        &app.db.pool,
        user,
        match kind {
            "restriction" => tankovault_db::repo::gdpr::RequestKind::Restriction,
            "objection" => tankovault_db::repo::gdpr::RequestKind::Objection,
            _ => tankovault_db::repo::gdpr::RequestKind::Access,
        },
        None,
    )
    .await
    .expect("file a request")
    .id;
    id.to_string()
}

async fn resolve(app: &TestApp, op: &Operator, request: &str, body: Value) -> (StatusCode, Value) {
    app.call_elevated(
        "POST",
        &format!("/v1/admin/privacy/requests/{request}/resolve"),
        Some(&op.bearer),
        Some(&op.grant),
        Some(body),
    )
    .await
}

/// Completing a restriction names what it stops; the resolution carries the restrictions, the
/// subject sees them, and a lift is announced with its reason and a future date while the
/// restriction stays in force.
#[tokio::test]
async fn an_operator_restricts_and_announces_a_lift_the_subject_can_see() {
    let app = app().await;
    let op = operator(&app).await;
    let subject = app.seed_user("subject", &[], AccountStatus::Active).await;
    let request = file(&app, subject, "restriction").await;

    let (status, body) = resolve(&app, &op, &request, json!({ "status": "completed" })).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "no purposes: {body}");

    let (status, view) = resolve(
        &app,
        &op,
        &request,
        json!({ "status": "completed", "purposes": ["notify.push", "recsys.profiling"] }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{view}");
    assert_eq!(view["request"]["status"], "completed");
    let restrictions = view["restrictions"].as_array().expect("restrictions");
    assert_eq!(restrictions.len(), 2);

    let (status, mine) = app
        .call(
            "GET",
            "/v1/me/privacy/restrictions",
            Some(&app.bearer(subject)),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(mine.as_array().map(Vec::len), Some(2));
    let push = mine
        .as_array()
        .and_then(|rows| rows.iter().find(|r| r["purpose"] == "notify.push"))
        .expect("the push restriction")
        .clone();
    assert_eq!(push["basis"], "restriction");
    assert!(push["lifted_at"].is_null());

    let lift = format!(
        "/v1/admin/privacy/restrictions/{}/lift",
        push["id"].as_str().expect("id")
    );
    let (status, _) = app
        .call_elevated(
            "POST",
            &lift,
            Some(&op.bearer),
            Some(&op.grant),
            Some(json!({ "note": " " })),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "a lift without a reason");
    let (status, lifted) = app
        .call_elevated(
            "POST",
            &lift,
            Some(&op.bearer),
            Some(&op.grant),
            Some(json!({ "note": "the dispute is resolved" })),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{lifted}");
    assert!(lifted["lift_due_at"].is_string());
    assert!(
        lifted["lifted_at"].is_null(),
        "still in force until it is due"
    );
    let (status, _) = app
        .call_elevated(
            "POST",
            &lift,
            Some(&op.bearer),
            Some(&op.grant),
            Some(json!({ "note": "again" })),
        )
        .await;
    assert_eq!(
        status,
        StatusCode::NOT_FOUND,
        "one announced lift at a time"
    );

    let told: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM notifications WHERE user_id = $1 AND kind = 'privacy_restriction_lift'",
    )
    .bind(subject.as_uuid())
    .fetch_one(&app.db.pool)
    .await
    .expect("count");
    assert_eq!(told, 1);
}

/// Purposes belong to restrictions and objections only: on any other request they would
/// record restrictions nobody asked for.
#[tokio::test]
async fn purposes_on_another_kind_of_request_are_refused() {
    let app = app().await;
    let op = operator(&app).await;
    let subject = app.seed_user("subject", &[], AccountStatus::Active).await;
    let request = file(&app, subject, "access").await;
    let (status, body) = resolve(
        &app,
        &op,
        &request,
        json!({ "status": "completed", "purposes": ["notify.push"] }),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    let (status, body) = resolve(&app, &op, &request, json!({ "status": "completed" })).await;
    assert_eq!(status, StatusCode::OK, "{body}");
}

/// Pins the restricted shelf: a reader who restricted profiling is served the popularity shelf
/// a reader with no history gets, and no profile is built from their reading.
#[tokio::test]
async fn a_restricted_reader_gets_the_non_personalised_shelf() {
    let app = app().await;
    let op = operator(&app).await;
    let provider = tankovault_test_support::seed::provider(&app.db, "alpha")
        .create()
        .await;
    let mut series = Vec::new();
    for (title, tag, author) in [
        ("One", "action", "a-one"),
        ("Two", "romance", "a-two"),
        ("Three", "drama", "a-three"),
    ] {
        series.push(
            tankovault_test_support::seed::series(&app.db, provider, title)
                .tags(&[tag, "school"])
                .authors(&[author])
                .chapters(&[1.0, 2.0, 3.0])
                .create()
                .await,
        );
    }
    let mut tuning = tankovault_control_plane::recsys::BuildTuning::defaults(4, 100);
    tuning.budget.dense_input_cap = 64;
    tankovault_control_plane::recsys::build(&app.db.pool, tuning, true)
        .await
        .expect("build the model");
    let reader = app.seed_user("reader", &[], AccountStatus::Active).await;
    let fresh = app.seed_user("fresh", &[], AccountStatus::Active).await;
    tankovault_db::repo::tracking::watchlist_upsert(
        &app.db.pool,
        reader,
        series[0],
        tankovault_domain::WatchStatus::Completed,
        true,
    )
    .await
    .expect("watchlist");
    let request = file(&app, reader, "objection").await;
    let (status, body) = resolve(
        &app,
        &op,
        &request,
        json!({ "status": "completed", "purposes": ["recsys.profiling"] }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let shelf = |user: UserId| {
        let app = &app;
        async move {
            let (status, body) = app
                .call(
                    "GET",
                    "/v1/me/recommendations",
                    Some(&app.bearer(user)),
                    None,
                )
                .await;
            assert_eq!(status, StatusCode::OK, "{body}");
            body
        }
    };
    let restricted = shelf(reader).await;
    assert!(
        restricted.as_array().is_some_and(|items| !items.is_empty()),
        "the popularity shelf is empty, so the comparison below proves nothing"
    );
    assert_eq!(restricted, shelf(fresh).await);
    let profiles: i64 =
        sqlx::query_scalar("SELECT count(*) FROM user_taste_profile WHERE user_id = $1")
            .bind(reader.as_uuid())
            .fetch_one(&app.db.pool)
            .await
            .expect("count");
    assert_eq!(
        profiles, 0,
        "a profile was built from a restricted reader's reading"
    );
}
