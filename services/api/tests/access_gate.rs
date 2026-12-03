//! Admitting access tokens: `DPoP` binding at sign-in and on every request, the nonce exchange,
//! the revocation feed, and the refusals a client retries. Gated behind the `integration`
//! feature; requires Docker.
#![cfg(feature = "integration")]

use axum::body::Body;
use axum::http::{Request, Response, StatusCode, header};
use serde_json::{Value, json};
use tankovault_api_test_support::{DPOP_ORIGIN, TestApp, TestConfig, proof_key};
use tankovault_domain::{AccountStatus, Feature, Permission};
use tessera_core::dpop::ProofKey;

/// A read every signed-in account may make.
const ME: &str = "/v1/me/capabilities";

/// A request to `path` presenting `authorization`, a proof when given, and a JSON body.
fn request(
    method: &str,
    path: &str,
    authorization: Option<&str>,
    proof: Option<&str>,
    body: Option<Value>,
) -> Request<Body> {
    let mut builder = Request::builder().method(method).uri(path);
    if let Some(value) = authorization {
        builder = builder.header(header::AUTHORIZATION, value);
    }
    if let Some(value) = proof {
        builder = builder.header("dpop", value);
    }
    match body {
        Some(json) => builder
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(serde_json::to_vec(&json).expect("serialize")))
            .expect("build request"),
        None => builder.body(Body::empty()).expect("build request"),
    }
}

async fn json_of(response: Response<Body>) -> Value {
    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("read body");
    serde_json::from_slice(&bytes).unwrap_or(Value::Null)
}

/// The status and problem `title` of a response.
async fn outcome(response: Response<Body>) -> (StatusCode, Option<String>) {
    let status = response.status();
    let body = json_of(response).await;
    (status, body["title"].as_str().map(str::to_owned))
}

/// The refresh cookie a response set, as a `Cookie` header value.
fn cookie_of(response: &Response<Body>) -> String {
    response
        .headers()
        .get_all(header::SET_COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .find(|value| value.starts_with("__Host-refresh_token="))
        .and_then(|value| value.split(';').next())
        .expect("a refresh cookie")
        .to_owned()
}

/// `GET /v1/me/capabilities` as the holder of a bound `token` and `key`.
async fn me_with_proof(app: &TestApp, key: &ProofKey, token: &str) -> StatusCode {
    let proof = app.proof(key, "GET", ME, Some(token));
    app.request(request(
        "GET",
        ME,
        Some(&format!("DPoP {token}")),
        Some(&proof),
        None,
    ))
    .await
    .status()
}

/// Registers `name` with a proof by `key`, on a deployment that activates accounts at once.
async fn register_bound(app: &TestApp, key: &ProofKey, name: &str) -> Response<Body> {
    let proof = app.proof(key, "POST", "/v1/auth/register", None);
    app.request(request(
        "POST",
        "/v1/auth/register",
        None,
        Some(&proof),
        Some(json!({
            "email": format!("{name}@example.test"),
            "username": name,
            "password": "correct horse battery",
        })),
    ))
    .await
}

/// A sign-in that proves a key starts a session bound to it.
///
/// The bug this pins: sessions were minted unbound whatever the sign-in proved, so a token or
/// cookie copied off the device worked anywhere.
#[tokio::test]
async fn a_sign_in_with_a_proof_mints_tokens_bound_to_its_key() {
    let app = TestApp::spawn_with(TestConfig::new().without_rate_limiting()).await;
    let key = proof_key(0);
    let response = register_bound(&app, &key, "bound").await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = json_of(response).await;
    let token = body["access_token"].as_str().expect("an access token");

    assert_eq!(me_with_proof(&app, &key, token).await, StatusCode::OK);
    let bearer = app
        .request(request(
            "GET",
            ME,
            Some(&format!("Bearer {token}")),
            None,
            None,
        ))
        .await;
    assert_eq!(
        outcome(bearer).await,
        (StatusCode::UNAUTHORIZED, Some("unauthorized".to_owned())),
        "a bound token presented as a bearer token is what a thief without the key sends"
    );
}

/// A bound session's cookie alone does not refresh it, and the attempt ends the session.
///
/// The bug this pins: a stolen refresh cookie renewed a bound session without its key.
#[tokio::test]
async fn a_bound_session_does_not_refresh_on_its_cookie_alone() {
    let app = TestApp::spawn_with(TestConfig::new().without_rate_limiting()).await;
    let key = proof_key(0);
    let response = register_bound(&app, &key, "cookie").await;
    let cookie = cookie_of(&response);

    let stolen = app
        .request(
            Request::post("/v1/auth/refresh")
                .header(header::COOKIE, &cookie)
                .body(Body::empty())
                .expect("request"),
        )
        .await;
    assert_eq!(stolen.status(), StatusCode::UNAUTHORIZED);

    let proof = app.proof(&key, "POST", "/v1/auth/refresh", None);
    let owner = app
        .request(
            Request::post("/v1/auth/refresh")
                .header(header::COOKIE, &cookie)
                .header("dpop", proof)
                .body(Body::empty())
                .expect("request"),
        )
        .await;
    assert_eq!(
        owner.status(),
        StatusCode::UNAUTHORIZED,
        "the session ends when its cookie is presented without the key"
    );
}

/// A bound session refreshes with its key's proof, and the new token is announced as `DPoP`.
///
/// The bug this pins: a bound token announced as `Bearer` is presented under the wrong scheme,
/// and every request with it is refused.
#[tokio::test]
async fn a_bound_session_refreshes_with_its_key_into_a_dpop_token() {
    let app = TestApp::spawn().await;
    let user = app.seed_user("renewer", &[], AccountStatus::Active).await;
    let key = proof_key(0);
    let session = app.sign_in_bound(user, &key).await;
    let proof = app.proof(&key, "POST", "/v1/auth/refresh", None);
    let response = app
        .request(
            Request::post("/v1/auth/refresh")
                .header(header::COOKIE, &session.cookie)
                .header("dpop", proof)
                .body(Body::empty())
                .expect("request"),
        )
        .await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = json_of(response).await;
    assert_eq!(body["token_type"], "DPoP", "{body}");
    let token = body["access_token"].as_str().expect("an access token");
    assert_eq!(me_with_proof(&app, &key, token).await, StatusCode::OK);
}

/// A proof without the current nonce is answered with one, and the retry with it succeeds.
///
/// The bug this pins: the refusal carried no nonce, so a client could not repair its proof.
#[tokio::test]
async fn a_proof_without_the_nonce_is_answered_with_one_and_the_retry_succeeds() {
    let app = TestApp::spawn().await;
    let user = app.seed_user("noncer", &[], AccountStatus::Active).await;
    let key = proof_key(0);
    let session = app.sign_in_bound(user, &key).await;
    let authorization = format!("DPoP {}", session.token);
    let htu = format!("{DPOP_ORIGIN}{ME}");
    let now = time::OffsetDateTime::now_utc();

    let unsigned = key
        .sign("GET", &htu, Some(&session.token), None, now)
        .expect("sign");
    let refused = app
        .request(request(
            "GET",
            ME,
            Some(&authorization),
            Some(&unsigned),
            None,
        ))
        .await;
    let nonce = refused
        .headers()
        .get("dpop-nonce")
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned)
        .expect("the refusal carries a nonce");
    assert_eq!(
        outcome(refused).await,
        (StatusCode::UNAUTHORIZED, Some("use_dpop_nonce".to_owned()))
    );

    let retried = key
        .sign("GET", &htu, Some(&session.token), Some(&nonce), now)
        .expect("sign");
    let response = app
        .request(request(
            "GET",
            ME,
            Some(&authorization),
            Some(&retried),
            None,
        ))
        .await;
    assert_eq!(response.status(), StatusCode::OK);
}

/// A replayed proof is refused, though it is otherwise valid.
#[tokio::test]
async fn a_replayed_proof_is_refused() {
    let app = TestApp::spawn().await;
    let user = app.seed_user("replayer", &[], AccountStatus::Active).await;
    let key = proof_key(0);
    let session = app.sign_in_bound(user, &key).await;
    let authorization = format!("DPoP {}", session.token);
    let proof = app.proof(&key, "GET", ME, Some(&session.token));
    let send = || request("GET", ME, Some(&authorization), Some(&proof), None);
    assert_eq!(app.request(send()).await.status(), StatusCode::OK);
    assert_eq!(
        outcome(app.request(send()).await).await,
        (
            StatusCode::UNAUTHORIZED,
            Some("invalid_dpop_proof".to_owned())
        )
    );
}

/// Two requests carrying one proof at once: exactly one is served.
///
/// The bug this pins: a lookup-then-record replay check lets both requests pass the lookup
/// before either records the proof, which a sequential replay never exercises.
#[tokio::test]
async fn a_proof_sent_twice_at_once_is_served_once() {
    let app = TestApp::spawn().await;
    let user = app
        .seed_user("concurrent", &[], AccountStatus::Active)
        .await;
    let key = proof_key(0);
    let session = app.sign_in_bound(user, &key).await;
    let authorization = format!("DPoP {}", session.token);
    let proof = app.proof(&key, "GET", ME, Some(&session.token));
    let send = || request("GET", ME, Some(&authorization), Some(&proof), None);
    let (first, second) = tokio::join!(app.request(send()), app.request(send()));
    let mut outcomes = vec![outcome(first).await, outcome(second).await];
    outcomes.sort();
    assert_eq!(
        outcomes,
        vec![
            (StatusCode::OK, None),
            (
                StatusCode::UNAUTHORIZED,
                Some("invalid_dpop_proof".to_owned())
            ),
        ]
    );
}

/// Waits up to five seconds for `GET /v1/me/capabilities` with `bearer` to answer `expected`
/// from the revocation cache: an answer counts only while the cache is healthy on both sides of
/// the request, so the database fallback cannot stand in for a change the feed never delivered.
async fn eventually_cached(app: &TestApp, bearer: &str, expected: (StatusCode, Option<&str>)) {
    for _ in 0..100 {
        let healthy_before = app.revocation_cache_healthy();
        let got = outcome(
            app.request(request("GET", ME, Some(bearer), None, None))
                .await,
        )
        .await;
        if healthy_before && app.revocation_cache_healthy() && (got.0, got.1.as_deref()) == expected
        {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    panic!("GET /v1/me never answered {expected:?} from a healthy cache");
}

/// Waits up to five seconds for the revocation cache to load.
async fn feed_loaded(app: &TestApp) {
    for _ in 0..100 {
        if app.revocation_cache_healthy() {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    panic!("the revocation cache never loaded");
}

/// With the feed loaded, an ended session and a changed account reach the cache, which refuses
/// the tokens they made obsolete.
///
/// The bug this pins: a token was refused only by the database check; once requests are
/// admitted from the cache, a revocation the feed did not deliver would have been honoured until
/// the token expired.
#[tokio::test]
async fn the_feed_carries_revocations_and_account_changes_to_the_cache() {
    let app = TestApp::spawn_with(TestConfig::new().with_revocation_feed()).await;
    feed_loaded(&app).await;

    let reader = app
        .seed_user("feed-reader", &[], AccountStatus::Active)
        .await;
    let ended = app.sign_in(reader).await;
    eventually_cached(&app, &ended.bearer, (StatusCode::OK, None)).await;
    tankovault_db::repo::users::revoke_session(&app.db.pool, reader, ended.session)
        .await
        .expect("revoke");
    eventually_cached(
        &app,
        &ended.bearer,
        (StatusCode::UNAUTHORIZED, Some("unauthorized")),
    )
    .await;

    let changed = app.sign_in(reader).await;
    eventually_cached(&app, &changed.bearer, (StatusCode::OK, None)).await;
    tankovault_db::repo::permissions::grant(&app.db.pool, reader, Permission::AuditRead, None)
        .await
        .expect("grant");
    eventually_cached(
        &app,
        &changed.bearer,
        (StatusCode::UNAUTHORIZED, Some("token_stale")),
    )
    .await;
}

/// Once `DPoP` is required, an unbound token is refused, old format or new.
#[tokio::test]
async fn once_dpop_is_required_an_unbound_token_is_refused() {
    let app = TestApp::spawn_with(TestConfig::new().with_dpop_required()).await;
    let user = app.seed_user("strict", &[], AccountStatus::Active).await;
    let unbound = app.sign_in(user).await;
    for bearer in [unbound.bearer.clone(), app.bearer(user)] {
        let response = app
            .request(request("GET", ME, Some(&bearer), None, None))
            .await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }
    let key = proof_key(0);
    let bound = app.sign_in_bound(user, &key).await;
    assert_eq!(
        me_with_proof(&app, &key, &bound.token).await,
        StatusCode::OK
    );
}

/// A stale token on a public route is refused, not served the signed-out view.
///
/// The bug this pins: the catalogue swallowed every credential failure as "anonymous", so a
/// signed-in reader holding a stale token saw the catalogue without their adult opt-in until
/// something else made the client refresh.
#[tokio::test]
async fn a_stale_token_on_the_catalogue_is_refused_not_served_anonymously() {
    let app = TestApp::spawn_with(
        TestConfig::new().with_features_enabled(&[Feature::CatalogueAdultContent]),
    )
    .await;
    let user = app.seed_user("browser", &[], AccountStatus::Active).await;
    let session = app.sign_in(user).await;
    sqlx::query("SELECT tessera.bump_epoch($1::uuid::text, 'test')")
        .bind(user.as_uuid())
        .execute(&app.db.pool)
        .await
        .expect("bump");
    let stale = app
        .request(request(
            "GET",
            "/v1/series",
            Some(&session.bearer),
            None,
            None,
        ))
        .await;
    assert_eq!(
        outcome(stale).await,
        (StatusCode::UNAUTHORIZED, Some("token_stale".to_owned()))
    );
    let anonymous = app
        .request(request("GET", "/v1/series", None, None, None))
        .await;
    assert_eq!(anonymous.status(), StatusCode::OK);
}

/// A route that asks for the account twice (the principal, and the adult-content gate) admits a
/// bound token's single proof once.
///
/// The bug this pins: each extractor verified the proof, the second saw its own request's proof
/// as a replay, and a bound client was refused on every such route.
#[tokio::test]
async fn a_route_asking_for_the_account_twice_spends_the_proof_once() {
    let app = TestApp::spawn_with(TestConfig::new().with_features_enabled(&[
        Feature::CatalogueAdultContent,
        Feature::CatalogueRecommendations,
    ]))
    .await;
    let user = app.seed_user("twice", &[], AccountStatus::Active).await;
    let key = proof_key(0);
    let session = app.sign_in_bound(user, &key).await;
    let path = "/v1/me/recommendations";
    let proof = app.proof(&key, "GET", path, Some(&session.token));
    let response = app
        .request(request(
            "GET",
            path,
            Some(&format!("DPoP {}", session.token)),
            Some(&proof),
            None,
        ))
        .await;
    assert_eq!(response.status(), StatusCode::OK);
}

/// A public route that reads the caller's own data admits a bound token only with its proof.
///
/// The bug this pins: the catalogue's optional sign-in checked only the token's signature, so a
/// copied bound token read its owner's watchlist filter without the key.
#[tokio::test]
async fn a_public_route_reading_the_callers_data_needs_the_bound_tokens_proof() {
    let app = TestApp::spawn().await;
    let user = app.seed_user("tracker", &[], AccountStatus::Active).await;
    let key = proof_key(0);
    let session = app.sign_in_bound(user, &key).await;
    let path = "/v1/series?tracking=tracked";
    let copied = app
        .request(request("GET", path, Some(&session.bearer), None, None))
        .await;
    assert_eq!(copied.status(), StatusCode::UNAUTHORIZED);
    let proof = app.proof(&key, "GET", path, Some(&session.token));
    let owner = app
        .request(request(
            "GET",
            path,
            Some(&format!("DPoP {}", session.token)),
            Some(&proof),
            None,
        ))
        .await;
    assert_eq!(owner.status(), StatusCode::OK);
}

/// Once `DPoP` is required, a sign-in without a proof is refused at once.
///
/// The bug this pins: it minted an unbound session whose every token was then refused, so the
/// client looped between signing in and being signed out.
#[tokio::test]
async fn once_dpop_is_required_a_sign_in_without_a_proof_is_refused() {
    let app = TestApp::spawn_with(
        TestConfig::new()
            .without_rate_limiting()
            .with_dpop_required(),
    )
    .await;
    let response = app
        .request(request(
            "POST",
            "/v1/auth/register",
            None,
            None,
            Some(json!({
                "email": "proofless@example.test",
                "username": "proofless",
                "password": "correct horse battery",
            })),
        ))
        .await;
    assert_eq!(
        outcome(response).await,
        (
            StatusCode::UNAUTHORIZED,
            Some("invalid_dpop_proof".to_owned())
        )
    );
}

/// A state-changing request's proof is recorded where every instance checks it; a read's is not.
///
/// The bug this pins: a write's proof was remembered only by the instance that served it, so the
/// same signed request could be replayed against another instance.
#[tokio::test]
async fn a_write_proof_is_claimed_in_the_shared_replay_store() {
    let app = TestApp::spawn().await;
    let user = app.seed_user("writer", &[], AccountStatus::Active).await;
    let key = proof_key(0);
    let session = app.sign_in_bound(user, &key).await;
    let authorization = format!("DPoP {}", session.token);
    let claimed = || async {
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM tessera.dpop_jti")
            .fetch_one(&app.db.pool)
            .await
            .expect("count")
    };

    let read = app.proof(&key, "GET", ME, Some(&session.token));
    app.request(request("GET", ME, Some(&authorization), Some(&read), None))
        .await;
    assert_eq!(claimed().await, 0, "a read stays off the database");

    let path = "/v1/me/notifications/read";
    let write = app.proof(&key, "POST", path, Some(&session.token));
    let response = app
        .request(request(
            "POST",
            path,
            Some(&authorization),
            Some(&write),
            Some(json!({ "all": true })),
        ))
        .await;
    assert!(response.status().is_success(), "{}", response.status());
    assert_eq!(claimed().await, 1);
}

/// A token that goes stale while its request waits for the session lock is refused there.
///
/// The bug this pins: the epoch was checked only before the wait, so a password change or a
/// revoked grant committed meanwhile let the request act on the old claims.
#[tokio::test]
async fn a_token_gone_stale_during_the_wait_can_no_longer_act() {
    let app =
        std::sync::Arc::new(TestApp::spawn_with(TestConfig::new().without_rate_limiting()).await);
    let user = app.seed_user("waiter", &[], AccountStatus::Active).await;
    let session = app.sign_in(user).await;
    let step_up = app
        .step_up(
            user,
            tankovault_db::repo::users::mfa::StepUpMethod::Password,
        )
        .await;

    let mut owner = app.db.pool.begin().await.expect("begin");
    tankovault_db::repo::users::lock_sessions(&mut owner, user)
        .await
        .expect("lock");
    let request = {
        let app = std::sync::Arc::clone(&app);
        tokio::spawn(async move {
            app.call_elevated(
                "POST",
                "/v1/me/password",
                Some(&session.bearer),
                Some(&step_up),
                Some(json!({ "new_password": "the thief's own passphrase" })),
            )
            .await
        })
    };
    // The request must be parked on this account's session lock before the epoch moves, or it
    // would be refused at admission and never reach the revalidation under test.
    let mut parked = false;
    for _ in 0..200 {
        let waiting: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM pg_stat_activity              WHERE datname = current_database() AND pid <> pg_backend_pid()              AND wait_event_type = 'Lock' AND query LIKE '%FOR NO KEY UPDATE%'",
        )
        .fetch_one(&app.db.pool)
        .await
        .expect("waiters");
        if waiting > 0 {
            parked = true;
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert!(parked, "the request never waited on the session lock");
    sqlx::query("SELECT tessera.bump_epoch($1::uuid::text, 'test')")
        .bind(user.as_uuid())
        .execute(&mut *owner)
        .await
        .expect("bump");
    owner.commit().await.expect("commit");

    let (status, body) = request.await.expect("join");
    assert_eq!(
        (status, body["title"].as_str()),
        (StatusCode::UNAUTHORIZED, Some("token_stale"))
    );
}

/// A stream ticket minted by a session that has since ended opens no stream.
///
/// The bug this pins: redemption checked only the ticket's account, so a ticket minted just
/// before a sign-out or a revoked session still opened the stream.
#[tokio::test]
async fn a_ticket_from_an_ended_session_opens_no_stream() {
    let app = TestApp::spawn().await;
    let user = app.seed_user("streamer", &[], AccountStatus::Active).await;
    let mint = |bearer: String| {
        let app = &app;
        async move {
            let response = app
                .request(request(
                    "POST",
                    "/v1/me/stream-ticket",
                    Some(&bearer),
                    None,
                    None,
                ))
                .await;
            assert_eq!(response.status(), StatusCode::OK);
            json_of(response).await["ticket"]
                .as_str()
                .expect("a ticket")
                .to_owned()
        }
    };
    let open = |ticket: String| {
        let app = &app;
        async move {
            outcome(
                app.request(request(
                    "GET",
                    &format!("/v1/me/stream?ticket={ticket}"),
                    None,
                    None,
                    None,
                ))
                .await,
            )
            .await
        }
    };

    let live = app.sign_in(user).await;
    let ticket = mint(live.bearer.clone()).await;
    // The harness has no message bus: a ticket that redeems reaches the `503` behind it.
    assert_eq!(open(ticket).await.0, StatusCode::SERVICE_UNAVAILABLE);

    let ended = app.sign_in(user).await;
    let ticket = mint(ended.bearer.clone()).await;
    tankovault_db::repo::users::revoke_session(&app.db.pool, user, ended.session)
        .await
        .expect("revoke");
    assert_eq!(
        open(ticket).await,
        (StatusCode::UNAUTHORIZED, Some("unauthorized".to_owned()))
    );
}
