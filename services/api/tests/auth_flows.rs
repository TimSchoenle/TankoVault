//! Tests refresh-token rotation and reuse-detection family revocation, run with
//! no mailer so registration activates immediately. Gated behind the `integration` feature;
//! requires Docker.
#![cfg(feature = "integration")]

use axum::body::Body;
use axum::http::{Request, Response, StatusCode, header};
use serde_json::json;
use tankovault_api_test_support::TestApp;

/// The `__Host-` prefix makes `Secure`, `Path=/` and no `Domain` browser-enforced, matching
/// production.
const REFRESH_COOKIE: &str = "__Host-refresh_token";

/// Ages every already-revoked token past `auth::session::ROTATION_GRACE` (60 s), so a replay
/// exercises reuse detection, not the grace-window recovery path. Skipping this silently
/// turns a reuse test into a grace test instead.
const AGE_REVOCATIONS_PAST_GRACE: &str = "UPDATE refresh_tokens \
     SET revoked_at = now() - interval '5 minutes' WHERE revoked_at IS NOT NULL";

/// Builds a POST request, optionally carrying a refresh cookie and/or a JSON body.
fn post(
    path: &str,
    refresh_cookie: Option<&str>,
    body: Option<serde_json::Value>,
) -> Request<Body> {
    let mut builder = Request::builder().method("POST").uri(path);
    if let Some(cookie) = refresh_cookie {
        builder = builder.header(header::COOKIE, format!("{REFRESH_COOKIE}={cookie}"));
    }
    match body {
        Some(json) => builder
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(serde_json::to_vec(&json).expect("serialize")))
            .expect("build request"),
        None => builder.body(Body::empty()).expect("build request"),
    }
}

/// The value of the refresh cookie a response set, if any.
fn refresh_cookie(resp: &Response<Body>) -> Option<String> {
    for value in resp.headers().get_all(header::SET_COOKIE) {
        let Ok(text) = value.to_str() else { continue };
        if let Some(rest) = text.strip_prefix(&format!("{REFRESH_COOKIE}=")) {
            let token = rest.split(';').next().unwrap_or_default();
            // A cleared cookie (logout / reuse) has an empty value; treat that as "none".
            if !token.is_empty() {
                return Some(token.to_owned());
            }
        }
    }
    None
}

#[tokio::test]
async fn refresh_rotates_the_token_and_reuse_revokes_the_family() {
    let app = TestApp::spawn().await;

    let registered = app
        .request(post(
            "/v1/auth/register",
            None,
            Some(json!({
                "email": "aster@example.test",
                "username": "aster",
                "password": "correct horse battery",
            })),
        ))
        .await;
    assert_eq!(
        registered.status(),
        StatusCode::OK,
        "registration should succeed"
    );
    let first = refresh_cookie(&registered).expect("registration issues a refresh cookie");

    let rotated = app
        .request(post("/v1/auth/refresh", Some(&first), None))
        .await;
    assert_eq!(
        rotated.status(),
        StatusCode::OK,
        "a live refresh token should rotate"
    );
    let second = refresh_cookie(&rotated).expect("rotation issues a fresh refresh cookie");
    assert_ne!(first, second, "rotation must issue a different token");

    // Put the rotation out of reach of the grace window; see `AGE_REVOCATIONS_PAST_GRACE`.
    app.db.execute(AGE_REVOCATIONS_PAST_GRACE).await;

    let replayed = app
        .request(post("/v1/auth/refresh", Some(&first), None))
        .await;
    assert_eq!(
        replayed.status(),
        StatusCode::UNAUTHORIZED,
        "replaying a rotated token must be rejected"
    );

    // The second (previously valid) token is dead too: reuse revokes the whole family.
    let after_reuse = app
        .request(post("/v1/auth/refresh", Some(&second), None))
        .await;
    assert_eq!(
        after_reuse.status(),
        StatusCode::UNAUTHORIZED,
        "the whole family must be revoked once reuse is detected"
    );

    let reuse_events: Vec<_> = app
        .audit
        .denials()
        .into_iter()
        .filter(|e| e.action == "auth.refresh")
        .collect();
    assert!(
        reuse_events
            .iter()
            .any(|e| e.detail["reason"] == "token_reuse_detected"),
        "reuse detection must emit an audited denial naming the cause"
    );
}

/// A rotation raced by a second request must recover the session, not end it.
///
/// # The bug this pins
///
/// Reuse detection treated any revoked token as theft; two requests racing a rotation (or one
/// retrying a dropped response) both present the pre-rotation token, and `revoke_family` ended
/// the whole session instead of recovering.
#[tokio::test]
async fn a_raced_rotation_is_recovered_rather_than_ending_the_session() {
    let app = TestApp::spawn().await;

    let registered = app
        .request(post(
            "/v1/auth/register",
            None,
            Some(json!({
                "email": "juniper@example.test",
                "username": "juniper",
                "password": "correct horse battery",
            })),
        ))
        .await;
    assert_eq!(registered.status(), StatusCode::OK);
    let first = refresh_cookie(&registered).expect("registration issues a refresh cookie");

    let rotated = app
        .request(post("/v1/auth/refresh", Some(&first), None))
        .await;
    assert_eq!(rotated.status(), StatusCode::OK);
    let second = refresh_cookie(&rotated).expect("rotation issues a fresh refresh cookie");

    // No `AGE_REVOCATIONS` call: being inside the window is the whole point of this test.
    let raced = app
        .request(post("/v1/auth/refresh", Some(&first), None))
        .await;
    assert_eq!(
        raced.status(),
        StatusCode::OK,
        "a token replayed inside the rotation grace window is a raced rotation, not theft"
    );
    let third = refresh_cookie(&raced).expect("a recovered race still issues a fresh cookie");
    assert_ne!(third, first, "recovery must not hand back the spent token");
    assert_ne!(third, second, "recovery must issue its own token");

    // Before the reuse probe below, which would add a denial of its own.
    assert!(
        !app.audit
            .denials()
            .iter()
            .any(|e| e.detail["reason"] == "token_reuse_detected"),
        "a raced rotation must not be recorded as theft"
    );
    assert!(
        app.audit
            .events()
            .iter()
            .any(|e| e.action == "auth.refresh" && e.detail["reason"] == "rotation_race_recovered"),
        "the recovery must be audited under its own reason, so an operator can tell the two \
         apart in the log"
    );

    // Ageing the revocations first stops this replay being read as a second race.
    app.db.execute(AGE_REVOCATIONS_PAST_GRACE).await;
    let superseded = app
        .request(post("/v1/auth/refresh", Some(&second), None))
        .await;
    assert_eq!(
        superseded.status(),
        StatusCode::UNAUTHORIZED,
        "recovery must collapse the family, leaving only the token it just issued"
    );
}

/// Two refreshes racing on one token leave exactly one live token in the family.
///
/// # The bug this pins
///
/// Rotation was read-then-write: both requests found the token unrevoked, both revoked it (the
/// second as a no-op) and both inserted a successor, forking the family into two live
/// lineages, the second one invisible to reuse detection on the first.
#[tokio::test]
async fn concurrent_refreshes_of_one_token_do_not_fork_the_family() {
    let app = TestApp::spawn().await;

    let registered = app
        .request(post(
            "/v1/auth/register",
            None,
            Some(json!({
                "email": "rowan@example.test",
                "username": "rowan",
                "password": "correct horse battery",
            })),
        ))
        .await;
    assert_eq!(registered.status(), StatusCode::OK);
    let first = refresh_cookie(&registered).expect("registration issues a refresh cookie");

    let (a, b) = tokio::join!(
        app.request(post("/v1/auth/refresh", Some(&first), None)),
        app.request(post("/v1/auth/refresh", Some(&first), None)),
    );
    assert_eq!(a.status(), StatusCode::OK, "the winner rotates");
    assert_eq!(
        b.status(),
        StatusCode::OK,
        "the loser is a raced rotation inside the grace window, not theft"
    );

    let user = tankovault_db::repo::users::find_credentials(&app.db.pool, "rowan")
        .await
        .expect("query")
        .expect("registered")
        .user;
    let live = tankovault_db::repo::users::list_sessions(&app.db.pool, user.id)
        .await
        .expect("query");
    assert_eq!(
        live.len(),
        1,
        "a raced rotation must collapse to one live token, not fork the family"
    );
}

/// The grace window requires a *live* family, not just a recent revocation.
///
/// A time bound alone would let a deliberately shut-down lineage be re-opened by a token
/// captured just before the shutdown: logout, then replay an older cookie, hands the session
/// back. This is the liveness half of the test, which a timeout-only "simplification" would drop.
#[tokio::test]
async fn a_replay_into_a_dead_family_is_reuse_even_inside_the_grace_window() {
    let app = TestApp::spawn().await;

    let registered = app
        .request(post(
            "/v1/auth/register",
            None,
            Some(json!({
                "email": "wren@example.test",
                "username": "wren",
                "password": "correct horse battery",
            })),
        ))
        .await;
    assert_eq!(registered.status(), StatusCode::OK);
    let first = refresh_cookie(&registered).expect("registration issues a refresh cookie");

    let rotated = app
        .request(post("/v1/auth/refresh", Some(&first), None))
        .await;
    assert_eq!(rotated.status(), StatusCode::OK);
    let second = refresh_cookie(&rotated).expect("rotation issues a fresh refresh cookie");

    let logged_out = app
        .request(post("/v1/auth/logout", Some(&second), None))
        .await;
    assert_eq!(logged_out.status(), StatusCode::OK);

    // Well inside the grace window: only the liveness check can refuse this.
    let replayed = app
        .request(post("/v1/auth/refresh", Some(&first), None))
        .await;
    assert_eq!(
        replayed.status(),
        StatusCode::UNAUTHORIZED,
        "a shut-down lineage must never re-open, however recent the revocation"
    );
    assert!(
        app.audit
            .denials()
            .iter()
            .any(|e| e.action == "auth.refresh" && e.detail["reason"] == "token_reuse_detected"),
        "a replay into a dead family is reuse and must be audited as such"
    );
}

#[tokio::test]
async fn refresh_without_a_cookie_is_unauthorized() {
    let app = TestApp::spawn().await;
    let resp = app.request(post("/v1/auth/refresh", None, None)).await;
    assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
}

/// A session must not outlive its end because a refresh was rotating it at that moment.
///
/// # The bug this pins
///
/// The revocation's snapshot predates the rotation's commit: it waits for the old token's row and
/// then misses the successor inserted beside it, which stays usable after the sign-out.
#[tokio::test]
async fn ending_a_session_waits_for_a_rotation_in_flight() {
    use tankovault_db::repo::users;
    use tankovault_domain::{AccountStatus, Permission};

    let app = std::sync::Arc::new(
        TestApp::spawn_with(tankovault_api_test_support::TestConfig::new().without_rate_limiting())
            .await,
    );
    let operator = app
        .seed_user(
            "the-operator",
            &[Permission::UsersSessions, Permission::UsersRead],
            AccountStatus::Active,
        )
        .await;

    for end in ["logout", "session", "password", "profile", "operator"] {
        let user = app.seed_user(end, &[], AccountStatus::Active).await;
        let family = uuid::Uuid::now_v7();
        let expires = time::OffsetDateTime::now_utc() + time::Duration::days(1);
        let token = format!("{end}-token");
        let hash = tankovault_auth::hash_refresh_token(&token.clone().into());
        users::insert_refresh(&app.db.pool, user, family, &hash, expires)
            .await
            .expect("session");
        let record = users::find_refresh(&app.db.pool, &hash)
            .await
            .expect("query")
            .expect("stored");

        // What `refresh` does, stopped just before its commit.
        let mut rotation = app.db.pool.begin().await.expect("begin");
        let holder = backend(&mut rotation).await;
        users::lock_sessions(&mut rotation, user)
            .await
            .expect("lock");
        assert!(
            users::revoke_token(&mut *rotation, record.id)
                .await
                .expect("rotate")
        );
        let successor = format!("{end}-successor");
        users::insert_refresh(&mut *rotation, user, family, &successor, expires)
            .await
            .expect("successor");

        let caller = if end == "operator" { operator } else { user };
        let step_up = app.enrolled_and_elevated(caller).await;
        let bearer = app.bearer(caller);
        let request = {
            let app = std::sync::Arc::clone(&app);
            tokio::spawn(async move {
                let (method, path, body) = match end {
                    "logout" => {
                        let resp = app
                            .request(post("/v1/auth/logout", Some(&token), None))
                            .await;
                        return resp.status();
                    }
                    "session" => ("DELETE", format!("/v1/me/sessions/{}", record.id), None),
                    "password" => (
                        "POST",
                        "/v1/me/password".to_owned(),
                        Some(json!({ "new_password": "another correct horse" })),
                    ),
                    "profile" => (
                        "PATCH",
                        "/v1/me/profile".to_owned(),
                        Some(json!({ "email": "moved@example.test" })),
                    ),
                    _ => (
                        "POST",
                        format!("/v1/admin/users/{}/revoke-sessions", user.as_uuid()),
                        None,
                    ),
                };
                app.call_elevated(method, &path, Some(&bearer), Some(&step_up), body)
                    .await
                    .0
            })
        };
        waits_for_session_lock(&app.db.pool, holder, end).await;
        rotation.commit().await.expect("commit");
        let status = request.await.expect("join");
        assert!(status.is_success(), "{end}: {status}");
        let live = users::list_sessions(&app.db.pool, user)
            .await
            .expect("sessions");
        assert!(live.is_empty(), "{end} left the rotated session usable");
    }
}

/// The other half of [`ending_a_session_waits_for_a_rotation_in_flight`]: it holds only while a
/// refresh takes the same lock.
#[tokio::test]
async fn a_rotation_waits_for_a_session_being_ended() {
    use tankovault_db::repo::users;

    let app = std::sync::Arc::new(TestApp::spawn().await);
    let user = app
        .seed_user("aster", &[], tankovault_domain::AccountStatus::Active)
        .await;
    let hash = tankovault_auth::hash_refresh_token(&"a-token".to_owned().into());
    let expires = time::OffsetDateTime::now_utc() + time::Duration::days(1);
    users::insert_refresh(&app.db.pool, user, uuid::Uuid::now_v7(), &hash, expires)
        .await
        .expect("session");

    let mut ending = app.db.pool.begin().await.expect("begin");
    let holder = backend(&mut ending).await;
    users::lock_sessions(&mut ending, user).await.expect("lock");
    let refresh = {
        let app = std::sync::Arc::clone(&app);
        tokio::spawn(async move {
            app.request(post("/v1/auth/refresh", Some("a-token"), None))
                .await
                .status()
        })
    };
    waits_for_session_lock(&app.db.pool, holder, "refresh").await;
    users::revoke_all_for_user(&mut *ending, user)
        .await
        .expect("revoke");
    ending.commit().await.expect("commit");
    assert_eq!(
        refresh.await.expect("join"),
        StatusCode::UNAUTHORIZED,
        "an ended session must not rotate"
    );
}

/// The server process behind a connection, as `pg_blocking_pids` names it.
async fn backend(conn: &mut sqlx::PgConnection) -> i32 {
    sqlx::query_scalar("SELECT pg_backend_pid()")
        .fetch_one(conn)
        .await
        .expect("pid")
}

/// Waits until a `lock_sessions` statement is blocked by `holder`, and fails if none ever is.
///
/// An unfinished request alone proves nothing: it may not have started, or may wait for another
/// row.
async fn waits_for_session_lock(pool: &sqlx::PgPool, holder: i32, who: &str) {
    for _ in 0..200 {
        let waiting: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM pg_stat_activity \
             WHERE $1 = ANY(pg_blocking_pids(pid)) AND query LIKE '%FOR NO KEY UPDATE%')",
        )
        .bind(holder)
        .fetch_one(pool)
        .await
        .expect("read the waiters");
        if waiting {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    panic!("{who} never waited for the session lock");
}
