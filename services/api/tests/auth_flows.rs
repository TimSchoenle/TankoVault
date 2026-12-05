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
const AGE_REVOCATIONS_PAST_GRACE: &str = "UPDATE tessera.refresh_tokens \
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
    let live = app
        .sessions()
        .list(
            &tankovault_api::session_host::SessionSubject(user.id),
            time::OffsetDateTime::now_utc(),
        )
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

/// Stores a live session for `user` whose refresh token is `token`, as a sign-in would.
async fn a_session(app: &TestApp, user: tankovault_domain::UserId, token: &str) -> uuid::Uuid {
    let pool = &app.db.pool;
    let session = uuid::Uuid::now_v7();
    let hash = tankovault_auth::hash_refresh_token(&token.to_owned().into());
    sqlx::query(
        "INSERT INTO tessera.sessions \
             (id, subject, jkt, created_at, absolute_expires_at, last_refreshed_at) \
         VALUES ($1, $2::uuid::text, $3, now(), now() + interval '90 days', now())",
    )
    .bind(session)
    .bind(user.as_uuid())
    // The harness proves its sign-ins and refreshes with this key.
    .bind(app.harness_jkt())
    .execute(pool)
    .await
    .expect("session");
    sqlx::query(
        "INSERT INTO tessera.refresh_tokens (id, session_id, token_hash, expires_at) \
         VALUES ($1, $2, $3, now() + interval '1 day')",
    )
    .bind(uuid::Uuid::now_v7())
    .bind(session)
    .bind(hash)
    .execute(pool)
    .await
    .expect("refresh token");
    session
}

/// What a refresh does, stopped just before its commit: the subject lock, the rotation, the
/// successor `successor`, and the session touched. Returns the open transaction and its backend.
async fn begin_rotation(
    pool: &sqlx::PgPool,
    user: tankovault_domain::UserId,
    session: uuid::Uuid,
    successor: &str,
) -> (sqlx::Transaction<'static, sqlx::Postgres>, i32) {
    let mut rotation = pool.begin().await.expect("begin");
    let holder = backend(&mut rotation).await;
    sqlx::query(
        "INSERT INTO tessera.subject_epochs (subject) VALUES ($1::uuid::text) \
         ON CONFLICT DO NOTHING",
    )
    .bind(user.as_uuid())
    .execute(&mut *rotation)
    .await
    .expect("epoch row");
    sqlx::query(
        "SELECT epoch FROM tessera.subject_epochs WHERE subject = $1::uuid::text \
         FOR NO KEY UPDATE",
    )
    .bind(user.as_uuid())
    .execute(&mut *rotation)
    .await
    .expect("lock");
    let successor_id = uuid::Uuid::now_v7();
    sqlx::query(
        "UPDATE tessera.refresh_tokens SET revoked_at = now(), replaced_by = $2 \
         WHERE session_id = $1 AND revoked_at IS NULL",
    )
    .bind(session)
    .bind(successor_id)
    .execute(&mut *rotation)
    .await
    .expect("rotate");
    sqlx::query(
        "INSERT INTO tessera.refresh_tokens (id, session_id, token_hash, expires_at) \
         VALUES ($1, $2, $3, now() + interval '1 day')",
    )
    .bind(successor_id)
    .bind(session)
    .bind(tankovault_auth::hash_refresh_token(
        &successor.to_owned().into(),
    ))
    .execute(&mut *rotation)
    .await
    .expect("successor");
    sqlx::query("UPDATE tessera.sessions SET last_refreshed_at = now() WHERE id = $1")
        .bind(session)
        .execute(&mut *rotation)
        .await
        .expect("touch");
    (rotation, holder)
}

/// A session must not outlive its end because a refresh was rotating it at that moment.
///
/// # The bug this pins
///
/// The revocation's snapshot predates the rotation's commit: it waits for the old token's row and
/// then misses the successor inserted beside it, which stays usable after the sign-out. The
/// session itself is what ends now, so the successor cannot refresh even if a revocation missed
/// its row.
#[tokio::test]
async fn ending_a_session_waits_for_a_rotation_in_flight() {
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
        let token = format!("{end}-token");
        let session = a_session(&app, user, &token).await;
        // Before the rotation opens: enrolling a factor bumps the epoch, which waits for the
        // subject lock the rotation is about to hold.
        let caller = if end == "operator" { operator } else { user };
        let step_up = app.enrolled_and_elevated(caller).await;
        let bearer = app.bearer(caller);

        let successor = format!("{end}-successor");
        let (rotation, holder) = begin_rotation(&app.db.pool, user, session, &successor).await;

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
                    "session" => ("DELETE", format!("/v1/me/sessions/{session}"), None),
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
        waits_for(&app.db.pool, holder, end).await;
        rotation.commit().await.expect("commit");
        let status = request.await.expect("join");
        assert!(status.is_success(), "{end}: {status}");
        let live = app
            .sessions()
            .list(
                &tankovault_api::session_host::SessionSubject(user),
                time::OffsetDateTime::now_utc(),
            )
            .await
            .expect("sessions");
        assert!(live.is_empty(), "{end} left the rotated session listed");
        let refreshed = app
            .request(post("/v1/auth/refresh", Some(&successor), None))
            .await;
        assert_eq!(
            refreshed.status(),
            StatusCode::UNAUTHORIZED,
            "{end} left the rotated session usable"
        );
    }
}

/// The other half of [`ending_a_session_waits_for_a_rotation_in_flight`]: a refresh that arrives
/// while a session is being ended waits for it, and then refuses.
#[tokio::test]
async fn a_rotation_waits_for_a_session_being_ended() {
    let app = std::sync::Arc::new(TestApp::spawn().await);
    let user = app
        .seed_user("aster", &[], tankovault_domain::AccountStatus::Active)
        .await;
    a_session(&app, user, "a-token").await;

    let mut ending = app.db.pool.begin().await.expect("begin");
    let holder = backend(&mut ending).await;
    sqlx::query("SELECT tessera.end_subject_sessions($1::uuid::text, 'password_reset')")
        .bind(user.as_uuid())
        .execute(&mut *ending)
        .await
        .expect("end");
    let refresh = {
        let app = std::sync::Arc::clone(&app);
        tokio::spawn(async move {
            app.request(post("/v1/auth/refresh", Some("a-token"), None))
                .await
                .status()
        })
    };
    waits_for(&app.db.pool, holder, "refresh").await;
    ending.commit().await.expect("commit");
    assert_eq!(
        refresh.await.expect("join"),
        StatusCode::UNAUTHORIZED,
        "an ended session must not rotate"
    );
}

/// Revoking a session while a refresh of it is half done waits for the refresh, then ends it.
///
/// # The bug this pins
///
/// The revocation locked the `users` row, which a refresh never takes, then the session and its
/// tokens; the refresh holds the old token and then touches the session. Each waited for the
/// other, Postgres aborted one with a deadlock, and the reader saw a 500.
#[tokio::test]
async fn revoking_a_session_mid_refresh_waits_instead_of_deadlocking() {
    let app = std::sync::Arc::new(TestApp::spawn().await);
    let user = app
        .seed_user("juniper", &[], tankovault_domain::AccountStatus::Active)
        .await;
    let session = a_session(&app, user, "juniper-token").await;
    let step_up = app.enrolled_and_elevated(user).await;
    let bearer = app.bearer(user);

    // A refresh's first half: the subject lock, then the presented token rotated away.
    let mut refresh = app.db.pool.begin().await.expect("begin");
    let holder = backend(&mut refresh).await;
    sqlx::query("SELECT tessera.lock_subject($1::uuid::text)")
        .bind(user.as_uuid())
        .execute(&mut *refresh)
        .await
        .expect("lock");
    sqlx::query(
        "UPDATE tessera.refresh_tokens SET revoked_at = now(), replaced_by = gen_random_uuid() \
         WHERE session_id = $1",
    )
    .bind(session)
    .execute(&mut *refresh)
    .await
    .expect("rotate");

    let revoke = {
        let app = std::sync::Arc::clone(&app);
        tokio::spawn(async move {
            app.call_elevated(
                "DELETE",
                &format!("/v1/me/sessions/{session}"),
                Some(&bearer),
                Some(&step_up),
                None,
            )
            .await
            .0
        })
    };
    waits_for(&app.db.pool, holder, "the revocation").await;
    // Its second half: the session touched. Without the subject lock in the revocation this is
    // where the two deadlock.
    sqlx::query("UPDATE tessera.sessions SET last_refreshed_at = now() WHERE id = $1")
        .bind(session)
        .execute(&mut *refresh)
        .await
        .expect("touch");
    refresh.commit().await.expect("commit");

    assert!(revoke.await.expect("join").is_success());
    let ended: Option<time::OffsetDateTime> =
        sqlx::query_scalar("SELECT revoked_at FROM tessera.sessions WHERE id = $1")
            .bind(session)
            .fetch_one(&app.db.pool)
            .await
            .expect("session");
    assert!(ended.is_some(), "the revocation must still end the session");
}

/// The server process behind a connection, as `pg_blocking_pids` names it.
async fn backend(conn: &mut sqlx::PgConnection) -> i32 {
    sqlx::query_scalar("SELECT pg_backend_pid()")
        .fetch_one(conn)
        .await
        .expect("pid")
}

/// Waits until a statement is blocked by `holder`, and fails if none ever is.
///
/// An unfinished request alone proves nothing: it may not have started, or may wait for another
/// row.
async fn waits_for(pool: &sqlx::PgPool, holder: i32, who: &str) {
    for _ in 0..200 {
        let waiting: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM pg_stat_activity \
             WHERE $1 = ANY(pg_blocking_pids(pid)))",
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
    panic!("{who} never waited for the session being changed");
}
