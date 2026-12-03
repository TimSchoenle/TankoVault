//! Tests the credential lifecycle that only runs when a mailer is configured: email confirmation,
//! resend, and password reset, driven end to end via [`RecordingMailer`]. Gated behind the
//! `integration` feature; requires Docker.
#![cfg(feature = "integration")]

use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, Response, StatusCode, header};
use serde_json::{Value, json};
use tankovault_api_test_support::{TestApp, TestConfig};
use tankovault_test_support::RecordingMailer;

/// The `__Host-` cookie a deployment marking cookies `Secure` issues, matching production.
const REFRESH_COOKIE: &str = "__Host-refresh_token";

/// The unprefixed name the local-HTTP development opt-out keeps, at the narrow path.
const DEV_REFRESH_COOKIE: &str = "refresh_token";

/// Stands up a router whose mailer is configured, and the recorder to read messages from.
///
/// Rate limiting is off: `/v1/auth`'s budget (10/min, burst 5) is smaller than one full
/// register/confirm/reset/sign-in lifecycle, and a throttle would otherwise read as an auth
/// failure.
async fn app_with_mail() -> (TestApp, Arc<RecordingMailer>) {
    let mailer = Arc::new(RecordingMailer::enabled());
    let app = TestApp::spawn_with(
        TestConfig::new()
            .with_mailer(mailer.clone())
            .without_rate_limiting(),
    )
    .await;
    (app, mailer)
}

/// Stands up a router with no mailer: the branch where registration activates immediately.
async fn app_without_mail() -> TestApp {
    TestApp::spawn_with(TestConfig::new().without_rate_limiting()).await
}

fn post(path: &str, cookie: Option<&str>, body: Option<Value>) -> Request<Body> {
    let mut builder = Request::builder().method("POST").uri(path);
    if let Some(cookie) = cookie {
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

/// The raw `Set-Cookie` line for the refresh cookie, whatever its value.
fn refresh_set_cookie(resp: &Response<Body>) -> Option<String> {
    set_cookie_named(resp, REFRESH_COOKIE)
}

/// The raw `Set-Cookie` line for `name`, whatever its value.
fn set_cookie_named(resp: &Response<Body>, name: &str) -> Option<String> {
    let prefix = format!("{name}=");
    resp.headers()
        .get_all(header::SET_COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .find(|t| t.starts_with(&prefix))
        .map(str::to_owned)
}

/// The refresh token a response issued, or `None` when it issued none (or cleared it).
fn refresh_token(resp: &Response<Body>) -> Option<String> {
    let line = refresh_set_cookie(resp)?;
    let value = line
        .strip_prefix(&format!("{REFRESH_COOKIE}="))?
        .split(';')
        .next()
        .unwrap_or_default();
    (!value.is_empty()).then(|| value.to_owned())
}

async fn json_body(resp: Response<Body>) -> Value {
    let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
        .await
        .expect("read body");
    if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    }
}

/// Waits for the next delivered message whose link points at `route`, and returns its
/// `?token=`.
///
/// Messages are pulled until one matches instead of assuming the next one does: confirming an
/// address also queues the deferred welcome email, so the reset link is not always the message
/// that arrives next.
async fn next_link_token(mailer: &RecordingMailer, route: &str) -> String {
    for _ in 0..8 {
        let message = mailer.next_message().await;
        let Some(link) = RecordingMailer::first_link(&message.text) else {
            continue;
        };
        if !link.contains(route) {
            continue;
        }
        return link
            .split("token=")
            .nth(1)
            .expect("the link carries a token")
            .to_owned();
    }
    panic!("no message carrying a {route} link was delivered");
}

/// Registers `username`, returning the response so the caller can assert on its shape.
async fn register(app: &TestApp, username: &str) -> Response<Body> {
    app.request(post(
        "/v1/auth/register",
        None,
        Some(json!({
            "email": format!("{username}@example.test"),
            "username": username,
            "password": "correct horse battery",
        })),
    ))
    .await
}

/// Registers `username` and confirms its email directly, as if its link had been clicked.
async fn register_confirmed(app: &TestApp, username: &str) {
    register(app, username).await;
    let holder = tankovault_db::repo::users::find_credentials(&app.db.pool, username)
        .await
        .expect("query")
        .expect("just registered");
    tankovault_db::repo::users::mark_email_verified(&app.db.pool, holder.user.id)
        .await
        .expect("confirm");
}

#[tokio::test]
async fn registering_with_a_mailer_configured_requires_confirmation_and_issues_no_session() {
    let (app, mailer) = app_with_mail().await;

    let resp = register(&app, "unconfirmed").await;
    assert_eq!(resp.status(), StatusCode::OK);
    assert!(
        refresh_token(&resp).is_none(),
        "an unconfirmed registration must not issue a refresh cookie"
    );

    let body = json_body(resp).await;
    assert_eq!(
        body["verification_required"], true,
        "the client is told to wait for the confirmation link"
    );
    assert!(
        body.get("access_token").is_none(),
        "an unconfirmed registration must not issue an access token, got {body}"
    );

    // A branch that sets `verification_required` without delivering anything strands the account.
    let message = mailer.next_message().await;
    assert_eq!(message.to, vec!["unconfirmed@example.test".to_owned()]);
    assert!(
        RecordingMailer::first_link(&message.text).is_some(),
        "the confirmation message must carry a link, got {:?}",
        message.text
    );
}

/// Registering with a taken email answers exactly like a fresh registration and tells the owner.
///
/// # The bug this pins
///
/// A taken email was refused with 409, so `/v1/auth/register` told anyone whether an address
/// had an account, undoing the enumeration protection of login, forgot-password and resend.
#[tokio::test]
async fn a_taken_email_registers_like_a_new_one_and_notifies_the_owner() {
    let (app, mailer) = app_with_mail().await;

    let fresh = register(&app, "owner").await;
    assert_eq!(fresh.status(), StatusCode::OK);
    let fresh_body = json_body(fresh).await;
    next_link_token(&mailer, "/verify-email").await;

    let taken = app
        .request(post(
            "/v1/auth/register",
            None,
            Some(json!({
                "email": "OWNER@example.test",
                "username": "intruder",
                "password": "another horse battery",
            })),
        ))
        .await;
    assert_eq!(
        taken.status(),
        StatusCode::OK,
        "a taken email must not be distinguishable by status"
    );
    assert!(
        refresh_token(&taken).is_none(),
        "a taken email must not issue a session"
    );
    assert_eq!(
        json_body(taken).await,
        fresh_body,
        "a taken email must get the same body as a fresh registration"
    );

    let notice = mailer.next_message().await;
    assert_eq!(notice.to, vec!["owner@example.test".to_owned()]);
    assert!(
        notice.subject.contains("tried to register"),
        "the owner must be told about the attempt, got {:?}",
        notice.subject
    );
    assert!(
        RecordingMailer::first_link(&notice.text).is_none(),
        "the notice carries no link, got {:?}",
        notice.text
    );

    let intruder = tankovault_db::repo::users::find_credentials(&app.db.pool, "intruder")
        .await
        .expect("query");
    assert!(intruder.is_none(), "no second account may be created");
}

/// A username held by a confirmed account is still refused, since the user must pick another, but
/// the refusal says nothing about whether the email is registered.
#[tokio::test]
async fn a_taken_username_is_refused_without_mentioning_the_email() {
    let (app, _mailer) = app_with_mail().await;
    register_confirmed(&app, "handle").await;

    let resp = app
        .request(post(
            "/v1/auth/register",
            None,
            Some(json!({
                "email": "someone-else@example.test",
                "username": "handle",
                "password": "correct horse battery",
            })),
        ))
        .await;
    assert_eq!(resp.status(), StatusCode::CONFLICT);
    let body = json_body(resp).await;
    assert_eq!(body["detail"], "username already taken", "got {body}");
}

/// A taken username is refused the same way whether the submitted email is registered or not.
///
/// # The bug this pins
///
/// The email was looked up before the username, so a known username with a registered email
/// answered 200 and with an unused email 409: an email probe that needs no new account.
#[tokio::test]
async fn a_taken_username_answers_the_same_for_a_registered_and_an_unused_email() {
    let (app, _mailer) = app_with_mail().await;
    register_confirmed(&app, "known").await;
    register(&app, "victim").await;

    let mut answers = Vec::new();
    for email in ["victim@example.test", "nobody@example.test"] {
        let resp = app
            .request(post(
                "/v1/auth/register",
                None,
                Some(json!({
                    "email": email,
                    "username": "known",
                    "password": "correct horse battery",
                })),
            ))
            .await;
        answers.push((resp.status(), json_body(resp).await));
    }
    assert_eq!(answers[0].0, StatusCode::CONFLICT, "got {:?}", answers[0].1);
    assert_eq!(
        answers[0], answers[1],
        "a registered email must not change the answer to a taken username"
    );
}

/// A name registered with a target email and then with a throwaway email answers the same whether
/// the target email had an account or not.
///
/// # The bug this pins
///
/// An unconfirmed sign-up reserved its username, so the second registration answered 409 only
/// when the first had created an account, that is, only when the target email had been new.
#[tokio::test]
async fn a_username_probe_cannot_tell_whether_an_email_is_registered() {
    let (app, _mailer) = app_with_mail().await;
    register(&app, "owner").await;

    let mut answers = Vec::new();
    for (target, probe) in [
        ("owner@example.test", "probe-one"),
        ("fresh@example.test", "probe-two"),
    ] {
        let mut statuses = Vec::new();
        for email in [target, "throwaway@example.test"] {
            let resp = app
                .request(post(
                    "/v1/auth/register",
                    None,
                    Some(json!({
                        "email": email,
                        "username": probe,
                        "password": "correct horse battery",
                    })),
                ))
                .await;
            statuses.push(resp.status());
        }
        // The throwaway email is now registered; free it for the next probe.
        tankovault_db::repo::users::release_unconfirmed_username(&app.db.pool, probe)
            .await
            .expect("release");
        answers.push(statuses);
    }
    assert_eq!(answers[0], vec![StatusCode::OK, StatusCode::OK]);
    assert_eq!(
        answers[0], answers[1],
        "whether the target email had an account must not change the second answer"
    );
}

/// A registration takes a name an unconfirmed sign-up was holding, and that sign-up is gone.
#[tokio::test]
async fn an_unconfirmed_sign_up_does_not_keep_its_username() {
    let (app, _mailer) = app_with_mail().await;
    register(&app, "pending").await;

    let resp = app
        .request(post(
            "/v1/auth/register",
            None,
            Some(json!({
                "email": "second@example.test",
                "username": "pending",
                "password": "correct horse battery",
            })),
        ))
        .await;
    assert_eq!(resp.status(), StatusCode::OK);
    let holder = tankovault_db::repo::users::find_credentials(&app.db.pool, "pending")
        .await
        .expect("query")
        .expect("the name is held");
    assert_eq!(holder.user.email, "second@example.test");
}

/// An unconfirmed account holding a permission keeps its username, and the refusal is the same
/// whether the submitted email is registered or not.
///
/// # The bug this pins
///
/// Such an account was neither refused up front nor released, so a registered email answered 200
/// and an unused one reached the username conflict and answered 409.
#[tokio::test]
async fn a_privileged_unconfirmed_account_keeps_its_name_whatever_the_email() {
    let (app, _mailer) = app_with_mail().await;
    register(&app, "warden").await;
    register(&app, "victim").await;
    let warden = tankovault_db::repo::users::find_credentials(&app.db.pool, "warden")
        .await
        .expect("query")
        .expect("just registered");
    tankovault_db::repo::permissions::grant(
        &app.db.pool,
        warden.user.id,
        tankovault_domain::Permission::grantable()[0],
        None,
    )
    .await
    .expect("grant");

    let mut answers = Vec::new();
    for email in ["victim@example.test", "nobody@example.test"] {
        let resp = app
            .request(post(
                "/v1/auth/register",
                None,
                Some(json!({
                    "email": email,
                    "username": "warden",
                    "password": "correct horse battery",
                })),
            ))
            .await;
        answers.push((resp.status(), json_body(resp).await));
    }
    assert_eq!(answers[0].0, StatusCode::CONFLICT, "got {:?}", answers[0].1);
    assert_eq!(
        answers[0], answers[1],
        "the email must not change the answer"
    );
    let holder = tankovault_db::repo::users::find_credentials(&app.db.pool, "warden")
        .await
        .expect("query")
        .expect("the privileged account must survive");
    assert_eq!(holder.user.id, warden.user.id);
}

/// Changing the address of a confirmed account must not put its name up for grabs.
///
/// # The bug this pins
///
/// A change clears `email_verified_at`, and registration took that for a sign-up nobody confirmed:
/// anyone registering the username deleted the account and everything it owned. The refusal must
/// also not depend on whether the submitted email is registered.
#[tokio::test]
async fn an_account_between_addresses_keeps_its_name_and_its_data() {
    let (app, _mailer) = app_with_mail().await;
    register_confirmed(&app, "mover").await;
    register(&app, "victim").await;
    let mover = tankovault_db::repo::users::find_credentials(&app.db.pool, "mover")
        .await
        .expect("query")
        .expect("just registered")
        .user
        .id;
    // Twice: the second change starts from an unconfirmed address and must not forget the first.
    for email in ["moved@example.test", "moved-again@example.test"] {
        tankovault_db::repo::users::update_profile(&app.db.pool, mover, None, Some(email))
            .await
            .expect("change the address");
    }

    for email in ["victim@example.test", "nobody@example.test"] {
        let resp = app
            .request(post(
                "/v1/auth/register",
                None,
                Some(json!({
                    "email": email,
                    "username": "mover",
                    "password": "correct horse battery",
                })),
            ))
            .await;
        assert_eq!(resp.status(), StatusCode::CONFLICT, "{email}");
    }
    assert!(
        tankovault_db::repo::users::release_unconfirmed_username(&app.db.pool, "mover")
            .await
            .expect("release")
            .is_none(),
        "the statement that deletes must refuse too, not only the check before it"
    );
    tankovault_db::repo::users::get(&app.db.pool, mover)
        .await
        .expect("the account must survive");
}

/// Pins a confirmation link for the old address confirming the new one, which nobody has proved
/// they can read.
#[tokio::test]
async fn a_change_of_address_voids_the_links_sent_before_it() {
    let (app, _mailer) = app_with_mail().await;
    let user = app
        .seed_user("linked", &[], tankovault_domain::AccountStatus::Active)
        .await;
    let token = "an-old-link";
    tankovault_db::repo::users::insert_email_verification(
        &app.db.pool,
        user,
        &tankovault_auth::hash_refresh_token(&token.to_owned().into()),
        time::OffsetDateTime::now_utc() + time::Duration::hours(1),
    )
    .await
    .expect("link");
    let step_up = app.enrolled_and_elevated(user).await;
    let (status, body) = app
        .call_elevated(
            "PATCH",
            "/v1/me/profile",
            Some(&app.bearer(user)),
            Some(&step_up),
            Some(json!({ "email": "unproven@example.test" })),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let resp = app
        .request(post(
            "/v1/auth/verify-email",
            None,
            Some(json!({ "token": token })),
        ))
        .await;
    assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
}

/// Pins an address change committed with its sessions alive because the confirmation link could not
/// be stored afterwards: whoever held a stolen session kept it. Now neither happens.
#[tokio::test]
async fn an_address_change_whose_link_cannot_be_stored_does_not_happen() {
    let (app, _mailer) = app_with_mail().await;
    let user = app
        .seed_user("stuck", &[], tankovault_domain::AccountStatus::Active)
        .await;
    app.sign_in(user).await;
    let step_up = app.enrolled_and_elevated(user).await;
    app.db
        .execute(
            "ALTER TABLE email_verification_tokens              ADD CONSTRAINT refuse CHECK (false) NOT VALID",
        )
        .await;

    let (status, _) = app
        .call_elevated(
            "PATCH",
            "/v1/me/profile",
            Some(&app.bearer(user)),
            Some(&step_up),
            Some(json!({ "email": "elsewhere@example.test" })),
        )
        .await;
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
    let account = tankovault_db::repo::users::get(&app.db.pool, user)
        .await
        .expect("account");
    assert_ne!(account.email, "elsewhere@example.test");
    let live = tankovault_db::repo::users::list_sessions(&app.db.pool, user)
        .await
        .expect("sessions");
    assert_eq!(live.len(), 1, "nothing changed, so the session stays");
}

#[tokio::test]
async fn an_unconfirmed_account_cannot_log_in_and_is_told_why() {
    let (app, _mailer) = app_with_mail().await;
    register(&app, "waiting").await;

    let resp = app
        .request(post(
            "/v1/auth/login",
            None,
            Some(json!({ "login": "waiting", "password": "correct horse battery" })),
        ))
        .await;

    // 403 and named, not a generic 401: the client offers "resend the link" off this.
    assert_eq!(resp.status(), StatusCode::FORBIDDEN);
    assert_eq!(json_body(resp).await["title"], "email_not_verified");
}

/// Confirming a link must only confirm the address. Issuing a session here would let whoever
/// reads the confirmation mail bypass the password and second factor.
#[tokio::test]
async fn confirming_the_emailed_link_verifies_the_address_without_issuing_a_session() {
    let (app, mailer) = app_with_mail().await;
    register(&app, "confirmer").await;
    let token = next_link_token(&mailer, "/verify-email").await;

    let resp = app
        .request(post(
            "/v1/auth/verify-email",
            None,
            Some(json!({ "token": token })),
        ))
        .await;
    assert_eq!(resp.status(), StatusCode::NO_CONTENT);
    assert!(
        refresh_token(&resp).is_none(),
        "confirming the link must not set a refresh cookie"
    );

    let resp = app
        .request(post(
            "/v1/auth/login",
            None,
            Some(json!({ "login": "confirmer", "password": "correct horse battery" })),
        ))
        .await;
    assert_eq!(
        resp.status(),
        StatusCode::OK,
        "a confirmed account signs in"
    );
}

#[tokio::test]
async fn a_confirmation_token_is_single_use() {
    // The `used_at` flip closes the race between concurrent confirmations and stops a leaked
    // link staying usable forever.
    let (app, mailer) = app_with_mail().await;
    register(&app, "replayer").await;
    let token = next_link_token(&mailer, "/verify-email").await;

    let first = app
        .request(post(
            "/v1/auth/verify-email",
            None,
            Some(json!({ "token": token.clone() })),
        ))
        .await;
    assert_eq!(first.status(), StatusCode::NO_CONTENT);

    let replay = app
        .request(post(
            "/v1/auth/verify-email",
            None,
            Some(json!({ "token": token })),
        ))
        .await;
    assert_eq!(replay.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn a_confirmation_token_past_its_ttl_is_refused() {
    // VERIFY_TOKEN_TTL is 24h; the row is aged instead of the clock, exercising the same
    // `expires_at <= now()` comparison the handler makes.
    let (app, mailer) = app_with_mail().await;
    register(&app, "latecomer").await;
    let token = next_link_token(&mailer, "/verify-email").await;

    app.db
        .execute("UPDATE email_verification_tokens SET expires_at = now() - interval '1 hour'")
        .await;

    let resp = app
        .request(post(
            "/v1/auth/verify-email",
            None,
            Some(json!({ "token": token })),
        ))
        .await;
    assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn resending_the_confirmation_issues_a_second_working_link() {
    let (app, mailer) = app_with_mail().await;
    register(&app, "resender").await;
    let first = next_link_token(&mailer, "/verify-email").await;

    let resp = app
        .request(post(
            "/v1/auth/verify-email/resend",
            None,
            Some(json!({ "email": "resender@example.test" })),
        ))
        .await;
    assert_eq!(resp.status(), StatusCode::ACCEPTED);

    let second = next_link_token(&mailer, "/verify-email").await;
    assert_ne!(first, second, "a resend must mint a fresh token");

    // A resend that invalidated nothing but also confirmed nothing would be a dead end.
    let resp = app
        .request(post(
            "/v1/auth/verify-email",
            None,
            Some(json!({ "token": second })),
        ))
        .await;
    assert_eq!(resp.status(), StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn resending_for_an_unknown_address_reveals_nothing() {
    // Must be indistinguishable, or the endpoint becomes a credential-free existence oracle.
    let (app, _mailer) = app_with_mail().await;
    let resp = app
        .request(post(
            "/v1/auth/verify-email/resend",
            None,
            Some(json!({ "email": "nobody@example.test" })),
        ))
        .await;
    assert_eq!(resp.status(), StatusCode::ACCEPTED);
}

#[tokio::test]
async fn a_reset_link_changes_the_password_and_kills_every_live_session() {
    let (app, mailer) = app_with_mail().await;
    register(&app, "forgetful").await;
    let confirmation = next_link_token(&mailer, "/verify-email").await;
    let confirmed = app
        .request(post(
            "/v1/auth/verify-email",
            None,
            Some(json!({ "token": confirmation })),
        ))
        .await;
    assert_eq!(confirmed.status(), StatusCode::NO_CONTENT);
    let signed_in = app
        .request(post(
            "/v1/auth/login",
            None,
            Some(json!({ "login": "forgetful", "password": "correct horse battery" })),
        ))
        .await;
    let live_session = refresh_token(&signed_in).expect("a confirmed account signs in");

    let resp = app
        .request(post(
            "/v1/auth/password/forgot",
            None,
            Some(json!({ "email": "forgetful@example.test" })),
        ))
        .await;
    assert_eq!(resp.status(), StatusCode::ACCEPTED);
    let reset = next_link_token(&mailer, "/reset-password").await;

    let resp = app
        .request(post(
            "/v1/auth/password/reset",
            None,
            Some(json!({ "token": reset, "new_password": "a whole new passphrase" })),
        ))
        .await;
    assert_eq!(resp.status(), StatusCode::OK);

    // A refresh cookie minted under the old password must die with it.
    let resp = app
        .request(post("/v1/auth/refresh", Some(&live_session), None))
        .await;
    assert_eq!(
        resp.status(),
        StatusCode::UNAUTHORIZED,
        "a reset must revoke sessions held under the old password"
    );

    let resp = app
        .request(post(
            "/v1/auth/login",
            None,
            Some(json!({ "login": "forgetful", "password": "a whole new passphrase" })),
        ))
        .await;
    assert_eq!(resp.status(), StatusCode::OK, "the new password works");

    let resp = app
        .request(post(
            "/v1/auth/login",
            None,
            Some(json!({ "login": "forgetful", "password": "correct horse battery" })),
        ))
        .await;
    assert_eq!(
        resp.status(),
        StatusCode::UNAUTHORIZED,
        "the old password must not still work"
    );
}

/// Registers, confirms and signs in `username`, returning its access token and refresh cookie.
async fn signed_in(app: &TestApp, mailer: &RecordingMailer, username: &str) -> (String, String) {
    register(app, username).await;
    let confirmation = next_link_token(mailer, "/verify-email").await;
    app.request(post(
        "/v1/auth/verify-email",
        None,
        Some(json!({ "token": confirmation })),
    ))
    .await;
    let resp = app
        .request(post(
            "/v1/auth/login",
            None,
            Some(json!({ "login": username, "password": "correct horse battery" })),
        ))
        .await;
    assert_eq!(resp.status(), StatusCode::OK);
    let cookie = refresh_token(&resp).expect("a confirmed account signs in");
    let access = json_body(resp).await["session"]["access_token"]
        .as_str()
        .expect("sign-in returns an access token")
        .to_owned();
    (access, cookie)
}

async fn me_status(app: &TestApp, access: &str) -> StatusCode {
    app.request(
        Request::builder()
            .uri("/v1/me/capabilities")
            .header(header::AUTHORIZATION, format!("Bearer {access}"))
            .body(Body::empty())
            .expect("build request"),
    )
    .await
    .status()
}

/// An access token must end with its session.
///
/// The bug: the access token was bound to nothing, so logout, a password reset or a revoked
/// session left an already-stolen access token working until its expiry.
#[tokio::test]
async fn an_access_token_dies_with_its_session_on_logout() {
    let (app, mailer) = app_with_mail().await;
    let (access, cookie) = signed_in(&app, &mailer, "leaver").await;
    assert_eq!(me_status(&app, &access).await, StatusCode::OK);

    app.request(post("/v1/auth/logout", Some(&cookie), None))
        .await;

    assert_eq!(
        me_status(&app, &access).await,
        StatusCode::UNAUTHORIZED,
        "logout must end the access token minted for that session"
    );
}

/// As [`an_access_token_dies_with_its_session_on_logout`], for a password reset.
#[tokio::test]
async fn an_access_token_dies_with_a_password_reset() {
    let (app, mailer) = app_with_mail().await;
    let (access, _cookie) = signed_in(&app, &mailer, "resetter").await;

    app.request(post(
        "/v1/auth/password/forgot",
        None,
        Some(json!({ "email": "resetter@example.test" })),
    ))
    .await;
    let reset = next_link_token(&mailer, "/reset-password").await;
    let resp = app
        .request(post(
            "/v1/auth/password/reset",
            None,
            Some(json!({ "token": reset, "new_password": "a whole new passphrase" })),
        ))
        .await;
    assert_eq!(resp.status(), StatusCode::OK);

    assert_eq!(
        me_status(&app, &access).await,
        StatusCode::UNAUTHORIZED,
        "a reset must end access tokens minted under the old password"
    );
}

/// A refresh rotates the token but keeps the session, so the access token it replaced still works.
#[tokio::test]
async fn an_access_token_survives_its_sessions_rotation() {
    let (app, mailer) = app_with_mail().await;
    let (access, cookie) = signed_in(&app, &mailer, "rotator").await;
    let resp = app
        .request(post("/v1/auth/refresh", Some(&cookie), None))
        .await;
    assert_eq!(resp.status(), StatusCode::OK);
    assert_eq!(
        me_status(&app, &access).await,
        StatusCode::OK,
        "rotation keeps the family live, so the earlier token stays valid"
    );
}

#[tokio::test]
async fn a_reset_token_is_single_use() {
    let (app, mailer) = app_with_mail().await;
    register(&app, "doubledipper").await;

    app.request(post(
        "/v1/auth/password/forgot",
        None,
        Some(json!({ "email": "doubledipper@example.test" })),
    ))
    .await;
    let token = next_link_token(&mailer, "/reset-password").await;

    let first = app
        .request(post(
            "/v1/auth/password/reset",
            None,
            Some(json!({ "token": token.clone(), "new_password": "first replacement" })),
        ))
        .await;
    assert_eq!(first.status(), StatusCode::OK);

    let replay = app
        .request(post(
            "/v1/auth/password/reset",
            None,
            Some(json!({ "token": token, "new_password": "second replacement" })),
        ))
        .await;
    assert_eq!(
        replay.status(),
        StatusCode::BAD_REQUEST,
        "a consumed reset token must not set the password a second time"
    );
}

#[tokio::test]
async fn a_reset_token_past_its_ttl_is_refused() {
    // RESET_TOKEN_TTL is one hour, bounding the blast radius of a leaked inbox. Age the row
    // instead of the clock; see the confirmation TTL test for why.
    let (app, mailer) = app_with_mail().await;
    register(&app, "sluggish").await;

    app.request(post(
        "/v1/auth/password/forgot",
        None,
        Some(json!({ "email": "sluggish@example.test" })),
    ))
    .await;
    let token = next_link_token(&mailer, "/reset-password").await;

    app.db
        .execute("UPDATE password_reset_tokens SET expires_at = now() - interval '1 minute'")
        .await;

    let resp = app
        .request(post(
            "/v1/auth/password/reset",
            None,
            Some(json!({ "token": token, "new_password": "too late for this" })),
        ))
        .await;
    assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn a_reset_request_for_an_unknown_address_reveals_nothing_and_sends_nothing() {
    let (app, mailer) = app_with_mail().await;
    let resp = app
        .request(post(
            "/v1/auth/password/forgot",
            None,
            Some(json!({ "email": "stranger@example.test" })),
        ))
        .await;
    assert_eq!(resp.status(), StatusCode::ACCEPTED);
    assert!(
        mailer.sent().is_empty(),
        "nothing may be sent for an address with no account"
    );
}

#[tokio::test]
async fn the_refresh_cookie_carries_every_attribute_the_host_prefix_requires() {
    // The `__Host-` prefix's own contract: the browser silently refuses a cookie lacking
    // `Secure`, carrying a `Domain`, or set at any path but `/`. Drop any one and every
    // server-side test still passes while no real browser keeps the cookie.
    let app = app_without_mail().await;
    let resp = register(&app, "cookiewatcher").await;
    let line = refresh_set_cookie(&resp).expect("registration sets the refresh cookie");

    assert!(line.contains("HttpOnly"), "not HttpOnly: {line}");
    assert!(
        line.contains("SameSite=Strict"),
        "not SameSite=Strict: {line}"
    );
    assert!(line.contains("Secure"), "__Host- requires Secure: {line}");
    assert!(
        line.contains("Path=/;") || line.ends_with("Path=/"),
        "__Host- requires exactly Path=/, got {line}"
    );
    assert!(
        !line.contains("Domain="),
        "__Host- forbids Domain, and a Domain-scoped cookie is writable by every sibling \
         subdomain: {line}"
    );
}

#[tokio::test]
async fn the_local_http_opt_out_keeps_the_unprefixed_cookie_at_the_narrow_path() {
    // A `__Host-` name without `Secure` is refused, not downgraded, so dev keeps the unprefixed
    // name; the read side must accept only the name this deployment issues, never both.
    let app = TestApp::spawn_with(
        TestConfig::new()
            .without_rate_limiting()
            .with_insecure_cookies(),
    )
    .await;
    let resp = register(&app, "localdev").await;

    assert!(
        set_cookie_named(&resp, REFRESH_COOKIE).is_none(),
        "the insecure configuration must not issue a `__Host-` cookie the browser would drop"
    );
    let line = set_cookie_named(&resp, DEV_REFRESH_COOKIE).expect("the development cookie");
    assert!(
        line.contains("Path=/v1/auth"),
        "the unprefixed cookie keeps the narrow path, got {line}"
    );
    assert!(!line.contains("Secure"), "opted out of Secure, got {line}");
}

#[tokio::test]
async fn logging_out_clears_the_cookie_and_revokes_the_whole_family() {
    let app = app_without_mail().await;
    let session = refresh_token(&register(&app, "departing").await).expect("a session");

    let resp = app
        .request(post("/v1/auth/logout", Some(&session), None))
        .await;
    assert_eq!(resp.status(), StatusCode::OK);
    let cleared = refresh_set_cookie(&resp).expect("logout sets a clearing cookie");
    assert!(
        cleared.starts_with(&format!("{REFRESH_COOKIE}=;")),
        "logout must clear the cookie value, got {cleared}"
    );
    // Must match the path the cookie was set at, or the browser keeps its copy.
    assert!(
        cleared.contains("Path=/;") || cleared.ends_with("Path=/"),
        "the clearing cookie must name the same path, got {cleared}"
    );

    let resp = app
        .request(post("/v1/auth/refresh", Some(&session), None))
        .await;
    assert_eq!(
        resp.status(),
        StatusCode::UNAUTHORIZED,
        "a token presented after logout must be dead server-side"
    );
}

#[tokio::test]
async fn a_suspended_account_is_refused_at_the_door_and_told_so() {
    let app = app_without_mail().await;
    register(&app, "banished").await;
    app.db
        .execute("UPDATE users SET status = 'suspended' WHERE username = 'banished'")
        .await;

    // Must be reported as suspension, not a bad password, or the user retries forever.
    let resp = app
        .request(post(
            "/v1/auth/login",
            None,
            Some(json!({ "login": "banished", "password": "correct horse battery" })),
        ))
        .await;
    assert_eq!(resp.status(), StatusCode::FORBIDDEN);
    assert_eq!(json_body(resp).await["title"], "account_suspended");
}

#[tokio::test]
async fn an_unknown_identifier_is_indistinguishable_from_a_wrong_password() {
    // Pins the observable half (same status, same body); the timing half is pinned in `auth.rs`.
    let app = app_without_mail().await;
    register(&app, "genuine").await;

    let unknown = app
        .request(post(
            "/v1/auth/login",
            None,
            Some(json!({ "login": "ghost", "password": "correct horse battery" })),
        ))
        .await;
    let wrong = app
        .request(post(
            "/v1/auth/login",
            None,
            Some(json!({ "login": "genuine", "password": "not the password" })),
        ))
        .await;

    assert_eq!(unknown.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(wrong.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(json_body(unknown).await, json_body(wrong).await);
}

/// A reset request answers before doing any of the work only a known address triggers.
///
/// # The bug this pins
///
/// `forgot_password` returned a uniform `202`, but the known-address branch did a DB insert
/// before answering while the unknown branch returned right after the lookup; response time
/// was the oracle the uniform status was meant to hide.
#[tokio::test]
async fn a_reset_request_answers_without_waiting_for_the_known_branch_work() {
    let mailer =
        Arc::new(RecordingMailer::enabled().with_send_delay(std::time::Duration::from_secs(2)));
    let app = TestApp::spawn_with(
        TestConfig::new()
            .with_mailer(mailer.clone())
            .without_rate_limiting(),
    )
    .await;
    let registered = register(&app, "timedout").await;
    assert_eq!(registered.status(), StatusCode::OK);
    // Drain the registration confirmation so the reset mail is the next message.
    mailer.next_message().await;

    let known = timed_forgot(&app, "timedout@example.test").await;
    // Drained here, between requests, not at the end: two detached tasks at once can exhaust
    // the shared test Postgres's connection limit.
    let message = mailer.next_message().await;
    let unknown = timed_forgot(&app, "nobody-at-all@example.test").await;

    assert_eq!(known.0, StatusCode::ACCEPTED);
    assert_eq!(unknown.0, StatusCode::ACCEPTED);
    assert!(
        known.1 < std::time::Duration::from_secs(1),
        "the known-address branch must not do its work on the request path; took {:?}",
        known.1
    );
    assert!(
        unknown.1 < std::time::Duration::from_secs(1),
        "the unknown-address branch took {:?}",
        unknown.1
    );

    // The detached task must still deliver, or "fast" would only mean "broken".
    assert!(
        RecordingMailer::first_link(&message.text).is_some_and(|l| l.contains("/reset-password")),
        "the spawned task must still send the reset link"
    );
}

/// The confirmation resend had the same timing-oracle channel, worse: `resend_verification`
/// inserted a token only for an address that exists *and is still unconfirmed*, so its timing
/// separated three states, not two. Both handlers spawn their work in full.
#[tokio::test]
async fn a_confirmation_resend_answers_without_waiting_for_the_known_branch_work() {
    let mailer =
        Arc::new(RecordingMailer::enabled().with_send_delay(std::time::Duration::from_secs(2)));
    let app = TestApp::spawn_with(
        TestConfig::new()
            .with_mailer(mailer.clone())
            .without_rate_limiting(),
    )
    .await;
    register(&app, "unconfirmed").await;
    mailer.next_message().await;

    let started = std::time::Instant::now();
    let resp = app
        .request(post(
            "/v1/auth/verify-email/resend",
            None,
            Some(json!({ "email": "unconfirmed@example.test" })),
        ))
        .await;
    let elapsed = started.elapsed();
    assert_eq!(resp.status(), StatusCode::ACCEPTED);
    assert!(
        elapsed < std::time::Duration::from_secs(1),
        "the resend must not do its work on the request path; took {elapsed:?}"
    );

    let message = mailer.next_message().await;
    assert!(
        RecordingMailer::first_link(&message.text).is_some_and(|l| l.contains("/verify-email")),
        "the spawned task must still send a fresh confirmation link"
    );
}

/// Issues one reset request and reports its status and how long the caller waited.
async fn timed_forgot(app: &TestApp, email: &str) -> (StatusCode, std::time::Duration) {
    let started = std::time::Instant::now();
    let resp = app
        .request(post(
            "/v1/auth/password/forgot",
            None,
            Some(json!({ "email": email })),
        ))
        .await;
    (resp.status(), started.elapsed())
}

/// Pins a link issued or redeemed beside an address change confirming the new address: the change
/// holds the lock, so a redemption that waited for it finds the link voided, however early its
/// own transaction began, and a resend that waited issues nothing.
#[tokio::test]
async fn a_link_redeemed_or_resent_during_an_address_change_is_worthless() {
    use tankovault_db::repo::users;

    let (app, _mailer) = app_with_mail().await;
    let app = Arc::new(app);
    register(&app, "racer").await;
    let user = users::find_credentials(&app.db.pool, "racer")
        .await
        .expect("query")
        .expect("registered")
        .user
        .id;
    let token = "an-early-link";
    users::insert_email_verification(
        &app.db.pool,
        user,
        &tankovault_auth::hash_refresh_token(&token.to_owned().into()),
        time::OffsetDateTime::now_utc() + time::Duration::hours(1),
    )
    .await
    .expect("link");

    let mut change = app.db.pool.begin().await.expect("begin");
    users::lock_sessions(&mut change, user).await.expect("lock");
    let links: i64 = sqlx::query_scalar("SELECT count(*) FROM email_verification_tokens")
        .fetch_one(&app.db.pool)
        .await
        .expect("count");
    let redeemed = {
        let app = Arc::clone(&app);
        tokio::spawn(async move {
            let body = Some(json!({ "token": token }));
            let resp = app.request(post("/v1/auth/verify-email", None, body)).await;
            resp.status()
        })
    };
    let body = Some(json!({ "email": "racer@example.test" }));
    app.request(post("/v1/auth/verify-email/resend", None, body))
        .await;
    // Both must be inside their transactions, waiting, before the change goes on.
    waiting_for_the_lock(&app, 2).await;
    users::update_profile(&mut *change, user, None, Some("racer-new@example.test"))
        .await
        .expect("change");
    users::void_email_verifications(&mut *change, user)
        .await
        .expect("void");
    change.commit().await.expect("commit");

    assert_eq!(redeemed.await.expect("join"), StatusCode::BAD_REQUEST);
    assert!(
        !users::is_email_verified(&app.db.pool, user)
            .await
            .expect("read")
    );
    transactions_are_over(&app).await;
    let after: i64 = sqlx::query_scalar("SELECT count(*) FROM email_verification_tokens")
        .fetch_one(&app.db.pool)
        .await
        .expect("count");
    assert_eq!(
        after, links,
        "a resend for a replaced address issues nothing"
    );
}

/// Waits until `expected` requests are blocked on the session lock.
async fn waiting_for_the_lock(app: &TestApp, expected: i64) {
    backends(
        app,
        "wait_event_type = 'Lock' AND query LIKE '%FOR NO KEY UPDATE%'",
        expected,
    )
    .await;
}

/// Waits until no request is left inside a transaction, so detached work has finished.
async fn transactions_are_over(app: &TestApp) {
    backends(app, "xact_start IS NOT NULL", 0).await;
}

async fn backends(app: &TestApp, condition: &'static str, expected: i64) {
    let sql = format!(
        "SELECT count(*) FROM pg_stat_activity WHERE datname = current_database() \
         AND pid <> pg_backend_pid() AND {condition}"
    );
    let mut count = -1;
    for _ in 0..200 {
        count = sqlx::query_scalar::<_, i64>(sqlx::AssertSqlSafe(sql.as_str()))
            .fetch_one(&app.db.pool)
            .await
            .expect("read the backends");
        if count == expected {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    panic!("{count} backends, not {expected}, where {condition}");
}

async fn elevated_session(
    app: &TestApp,
    mailer: &RecordingMailer,
    name: &str,
) -> (tankovault_domain::UserId, String, String) {
    let (_, cookie) = signed_in(app, mailer, name).await;
    let user = tankovault_db::repo::users::find_credentials(&app.db.pool, name)
        .await
        .expect("query")
        .expect("registered")
        .user
        .id;
    let step_up = app.enrolled_and_elevated(user).await;
    // Enrolling a factor makes the sign-in's token stale; the refresh is what a client does next.
    let resp = app
        .request(post("/v1/auth/refresh", Some(&cookie), None))
        .await;
    assert_eq!(resp.status(), StatusCode::OK);
    let access = json_body(resp).await["access_token"]
        .as_str()
        .expect("a refreshed access token")
        .to_owned();
    (user, format!("Bearer {access}"), step_up)
}

/// The bug: authorization was decided before the request waited for the session lock, so a stolen
/// session that the owner's password reset ended meanwhile still changed the password, moved the
/// address, ended sessions or erased the account.
#[tokio::test]
async fn a_session_or_elevation_ended_during_the_wait_can_no_longer_act() {
    use tankovault_db::repo::users;

    let (app, mailer) = app_with_mail().await;
    let app = Arc::new(app);
    let unknown_session = format!("/v1/me/sessions/{}", uuid::Uuid::now_v7());
    let requests = [
        (
            "POST",
            "/v1/me/password",
            json!({ "new_password": "the thief's own passphrase" }),
        ),
        (
            "PATCH",
            "/v1/me/profile",
            json!({ "email": "thief@example.test" }),
        ),
        ("DELETE", unknown_session.as_str(), Value::Null),
        ("DELETE", "/v1/me", Value::Null),
    ];
    for (n, (method, path, body)) in requests.into_iter().enumerate() {
        for (ended, expected) in [
            ("session", StatusCode::UNAUTHORIZED),
            ("elevation", StatusCode::FORBIDDEN),
        ] {
            let name = format!("victim_{ended}_{n}");
            let (user, bearer, step_up) = elevated_session(&app, &mailer, &name).await;
            let before = users::find_credentials(&app.db.pool, &name)
                .await
                .expect("query")
                .expect("registered");
            let body = if path == "/v1/me" {
                json!({ "confirm_username": name })
            } else {
                body.clone()
            };
            let mut owner = app.db.pool.begin().await.expect("begin");
            users::lock_sessions(&mut owner, user).await.expect("lock");
            let request = {
                let (app, path) = (Arc::clone(&app), path.to_owned());
                tokio::spawn(async move {
                    app.call_elevated(method, &path, Some(&bearer), Some(&step_up), Some(body))
                        .await
                        .0
                })
            };
            waiting_for_the_lock(&app, 1).await;
            if ended == "session" {
                users::revoke_all_sessions(&mut *owner, user, users::reason::PASSWORD_RESET)
                    .await
                    .expect("revoke");
            } else {
                users::mfa::revoke_step_ups(&mut *owner, user)
                    .await
                    .expect("revoke");
            }
            owner.commit().await.expect("commit");

            assert_eq!(
                request.await.expect("join"),
                expected,
                "{method} {path} {ended}"
            );
            let after = users::find_credentials(&app.db.pool, &name)
                .await
                .expect("query")
                .expect("the account survives");
            assert_eq!(after.user.email, before.user.email, "{path}");
            assert!(after.password_hash == before.password_hash, "{path}");
        }
    }
}

/// The bug: an address change left reset links alive, so whoever reads the old mailbox could set
/// the password of the account that had left it. Grants outlived it too.
#[tokio::test]
async fn an_address_change_ends_reset_links_and_elevations() {
    use tankovault_db::repo::users;

    let (app, mailer) = app_with_mail().await;
    let (_, bearer, step_up) = elevated_session(&app, &mailer, "leaver").await;
    let forgot = Some(json!({ "email": "leaver@example.test" }));
    app.request(post("/v1/auth/password/forgot", None, forgot))
        .await;
    let token = next_link_token(&mailer, "/reset-password").await;
    let (status, _) = app
        .call_elevated(
            "PATCH",
            "/v1/me/profile",
            Some(&bearer),
            Some(&step_up),
            Some(json!({ "email": "moved@example.test" })),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    let body = Some(json!({ "token": token, "new_password": "the old mailbox's passphrase" }));
    let resp = app
        .request(post("/v1/auth/password/reset", None, body))
        .await;
    assert_eq!(resp.status(), StatusCode::BAD_REQUEST);
    let user = users::find_credentials(&app.db.pool, "leaver")
        .await
        .expect("query")
        .expect("registered")
        .user
        .id;
    let fresh = app.bearer(user);
    let (status, _) = app
        .call_elevated(
            "POST",
            "/v1/me/password",
            Some(&fresh),
            Some(&step_up),
            Some(json!({ "new_password": "another passphrase here" })),
        )
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "the elevation ended");
}

/// As the resend race above, for a reset link requested while the address is being replaced.
#[tokio::test]
async fn a_reset_link_requested_during_an_address_change_is_not_issued() {
    use tankovault_db::repo::users;

    let (app, mailer) = app_with_mail().await;
    let (user, _, _) = elevated_session(&app, &mailer, "shifter").await;
    let mut change = app.db.pool.begin().await.expect("begin");
    users::lock_sessions(&mut change, user).await.expect("lock");
    let forgot = Some(json!({ "email": "shifter@example.test" }));
    app.request(post("/v1/auth/password/forgot", None, forgot))
        .await;
    waiting_for_the_lock(&app, 1).await;
    users::update_profile(&mut *change, user, None, Some("shifted@example.test"))
        .await
        .expect("change");
    change.commit().await.expect("commit");
    transactions_are_over(&app).await;
    let issued: i64 = sqlx::query_scalar("SELECT count(*) FROM password_reset_tokens")
        .fetch_one(&app.db.pool)
        .await
        .expect("count");
    assert_eq!(issued, 0);
}

/// Pins a second reset link outliving the password change that should have closed the first one's
/// door: whoever holds it could undo the change.
#[tokio::test]
async fn a_new_password_voids_the_other_reset_links() {
    let (app, mailer) = app_with_mail().await;
    for by_reset in [true, false] {
        let name = format!("twolinks_{by_reset}");
        let (_, bearer, step_up) = elevated_session(&app, &mailer, &name).await;
        let mut tokens = Vec::new();
        for _ in 0..2 {
            let body = Some(json!({ "email": format!("{name}@example.test") }));
            app.request(post("/v1/auth/password/forgot", None, body))
                .await;
            tokens.push(next_link_token(&mailer, "/reset-password").await);
        }
        let new = "a whole new passphrase";
        if by_reset {
            let body = Some(json!({ "token": tokens[0], "new_password": new }));
            let resp = app
                .request(post("/v1/auth/password/reset", None, body))
                .await;
            assert_eq!(resp.status(), StatusCode::OK);
        } else {
            let body = Some(json!({ "new_password": new }));
            let (status, _) = app
                .call_elevated(
                    "POST",
                    "/v1/me/password",
                    Some(&bearer),
                    Some(&step_up),
                    body,
                )
                .await;
            assert_eq!(status, StatusCode::NO_CONTENT);
        }
        let body = Some(json!({ "token": tokens[1], "new_password": new }));
        let resp = app
            .request(post("/v1/auth/password/reset", None, body))
            .await;
        assert_eq!(
            resp.status(),
            StatusCode::BAD_REQUEST,
            "by_reset: {by_reset}"
        );
    }
}

/// The bug: registration committed the account before storing its link, so a resend could confirm
/// it and the address change before the link arrived, behind the voiding, to confirm the new one.
#[tokio::test]
async fn a_registration_is_invisible_until_its_link_is_stored() {
    use tankovault_db::repo::users;

    let (app, _mailer) = app_with_mail().await;
    let app = Arc::new(app);
    let mut stall = app.db.pool.begin().await.expect("begin");
    sqlx::query("LOCK TABLE email_verification_tokens IN SHARE MODE")
        .execute(&mut *stall)
        .await
        .expect("lock");
    let registration = {
        let app = Arc::clone(&app);
        tokio::spawn(async move { register(&app, "early").await.status() })
    };
    backends(
        &app,
        "wait_event_type = 'Lock' AND query LIKE 'INSERT INTO email_verification_tokens%'",
        1,
    )
    .await;
    let early = users::find_credentials(&app.db.pool, "early")
        .await
        .expect("query");
    assert!(
        early.is_none(),
        "the account must not exist without its link"
    );
    stall.commit().await.expect("release");
    assert_eq!(registration.await.expect("join"), StatusCode::OK);
    let late = users::find_credentials(&app.db.pool, "early")
        .await
        .expect("query");
    assert!(late.is_some());
}
