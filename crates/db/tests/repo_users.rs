//! Identity and session plumbing (`crates/db/src/repo/users/`).
//!
//! Everything in this file decides whether somebody is let in, or stays let in. The queries are
//! compile-checked, so what can go wrong is never a type error but a *predicate*:
//!
//! - **Which column an identifier is routed to.** The lookup uses two branches chosen on `@`,
//!   not `WHERE email = $1 OR username = $1`. Losing a branch, or restoring the `OR`, compiles,
//!   and one account's password is checked against another account's row.
//! - **Whether a revocation is scoped to its owner.** `Sessions::end_session` matches the session
//!   id *and* its subject; dropping the subject would let any signed-in account terminate any other
//!   account's session, and every caller would keep working.
//! - **Whether "single-use" is actually single-use.** `consume_*` is single-use only because of
//!   `AND used_at IS NULL`. Without it the update still reports a row, the handler still
//!   succeeds, and a reset link becomes replayable for its whole TTL.
//! - **Whether a changed email drops its verification.** The `CASE` that clears
//!   `email_verified_at` is three lines nothing else depends on, the shape of thing a later
//!   "simplification" removes.
//!
//! Every one of these fails *open*: the request succeeds, the response looks right, and the only
//! evidence is in somebody else's account. So they are pinned here, not left to the handler
//! tests, which cannot see which row the database chose.
//!
//! Opt-in: gated behind the `integration` feature because it requires Docker.
#![cfg(feature = "integration")]

use tankovault_db::DbError;
use tankovault_db::repo::{user_admin, users};
use tankovault_domain::{AccountStatus, NotificationPrefs, StatusPrefs, UserId};
use tankovault_test_support::{TestDb, seed};
use tessera_core::{EndReason, HostReason, SessionInfo, Sessions, Store as _};
use tessera_pg::PgStore;
use tessera_testkit::sessions::{Reader, TestHost};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

// ---------------------------------------------------------------------------
// Fixture
// ---------------------------------------------------------------------------

/// The password hash is a placeholder: nothing in `crates/db` verifies one, and using a real
/// argon2 string here would only make the fixture slow.
fn a_hash(name: &str) -> String {
    format!("$argon2id$placeholder${name}")
}

/// Starts a session the way the session system does (a `tessera.sessions` row and one live
/// refresh token) and returns its id.
async fn a_session(db: &TestDb, user: UserId, token_hash: &str) -> Uuid {
    let session = Uuid::now_v7();
    sqlx::query(
        "WITH s AS ( \
             INSERT INTO tessera.sessions \
                 (id, subject, jkt, created_at, absolute_expires_at, last_refreshed_at) \
             VALUES ($1, $2::uuid::text, 'test-jkt', now(), now() + interval '90 days', now()) \
             RETURNING id \
         ) \
         INSERT INTO tessera.refresh_tokens (id, session_id, token_hash, expires_at) \
         SELECT gen_random_uuid(), id, $3, now() + interval '30 days' FROM s",
    )
    .bind(session)
    .bind(user.as_uuid())
    .bind(token_hash)
    .execute(&db.pool)
    .await
    .expect("insert session");
    session
}

/// When the session ended, if it has.
/// The session system over this database, as the API drives it: a subject is the user's id.
fn sessions(db: &TestDb) -> Sessions<TestHost, PgStore> {
    tessera_testkit::sessions::sessions(PgStore::new(db.pool.clone()))
}

fn subject(user: UserId) -> Reader {
    Reader(user.as_uuid().to_string())
}

/// Ends `session` as `user` would, committed, returning how many sessions ended.
async fn end_session(db: &TestDb, user: UserId, session: Uuid) -> usize {
    let sessions = sessions(db);
    let mut tx = sessions.store().begin().await.expect("begin");
    let ended = sessions
        .end_session(
            &mut tx,
            &subject(user),
            session,
            ended_by("user_revoked"),
            OffsetDateTime::now_utc(),
        )
        .await
        .expect("end session");
    sessions.store().commit(tx).await.expect("commit");
    let count = ended.count();
    sessions.finish(ended).await;
    count
}

/// Ends every session of `user`, committed, returning how many ended.
/// An end reason as the API names it.
fn ended_by(token: &'static str) -> EndReason {
    HostReason::from_static(token).into()
}

async fn end_all(db: &TestDb, user: UserId, reason: EndReason) -> usize {
    let sessions = sessions(db);
    let mut tx = sessions.store().begin().await.expect("begin");
    let ended = sessions
        .end_all(&mut tx, &subject(user), reason, OffsetDateTime::now_utc())
        .await
        .expect("end all");
    sessions.store().commit(tx).await.expect("commit");
    let count = ended.count();
    sessions.finish(ended).await;
    count
}

async fn listed(db: &TestDb, user: UserId) -> Vec<SessionInfo> {
    sessions(db)
        .list(&subject(user), OffsetDateTime::now_utc())
        .await
        .expect("sessions")
}

async fn ended_at(db: &TestDb, session: Uuid) -> Option<OffsetDateTime> {
    sqlx::query_scalar("SELECT revoked_at FROM tessera.sessions WHERE id = $1")
        .bind(session)
        .fetch_one(&db.pool)
        .await
        .expect("session present")
}

/// Reads `email_verified_at` directly: the repository only ever exposes it as a boolean, and
/// idempotence is a claim about the *instant*, not about the flag.
async fn email_verified_at(db: &TestDb, user: UserId) -> Option<OffsetDateTime> {
    sqlx::query_scalar("SELECT email_verified_at FROM users WHERE id = $1")
        .bind(user.as_uuid())
        .fetch_one(&db.pool)
        .await
        .expect("read email_verified_at")
}

async fn last_login_at(db: &TestDb, user: UserId) -> Option<OffsetDateTime> {
    sqlx::query_scalar("SELECT last_login_at FROM users WHERE id = $1")
        .bind(user.as_uuid())
        .fetch_one(&db.pool)
        .await
        .expect("read last_login_at")
}

async fn stored_email(db: &TestDb, user: UserId) -> String {
    sqlx::query_scalar("SELECT email::text FROM users WHERE id = $1")
        .bind(user.as_uuid())
        .fetch_one(&db.pool)
        .await
        .expect("read email")
}

// ---------------------------------------------------------------------------
// The split credential lookup
// ---------------------------------------------------------------------------

/// An identifier containing `@` must resolve against `email` and nothing else.
///
/// The bug: `WHERE email = $1 OR username = $1` lets user B register `victim@example.test` as a
/// *username* and collide with user A's *address*. Both rows match, the planner picks one, and
/// that decides whose `password_hash` the login handler verifies, so A's correct password can
/// authenticate as B, or B's as A. The unique constraints are per column, so the schema allows
/// the collision.
///
/// The fixture drops the `username_not_an_email` CHECK (migration 0021) on purpose: 0021 stops
/// the state from being *created*, and this asserts the lookup is unambiguous for data that
/// already exists, which is why the routing exists alongside the constraint.
#[tokio::test]
async fn an_identifier_containing_an_at_sign_only_ever_resolves_as_an_email() {
    let db = TestDb::spawn().await;
    // Not `seed::user`: it writes one placeholder hash for every row, and the assertion below is
    // worth making only if the two rows carry *different* hashes, or it holds just as well when
    // the lookup returns the squatter's credentials.
    let victim = users::create(&db.pool, "victim@example.test", "victim", &a_hash("victim"))
        .await
        .expect("seed the victim")
        .id;
    users::create(
        &db.pool,
        "squatter@example.test",
        "squatter",
        &a_hash("squatter"),
    )
    .await
    .expect("seed the squatter");

    db.execute("ALTER TABLE users DROP CONSTRAINT username_not_an_email")
        .await;
    db.execute("UPDATE users SET username = 'victim@example.test' WHERE username = 'squatter'")
        .await;

    let found = users::find_credentials(&db.pool, "victim@example.test")
        .await
        .expect("credential lookup")
        .expect("the address is registered");
    assert_eq!(
        found.user.id, victim,
        "an address must resolve to the account that owns it, never to an account that took \
         it as a username"
    );
    assert_eq!(found.password_hash, a_hash("victim"));
}

/// A bare identifier must resolve against `username` and nothing else.
///
/// The mirror of the case above, and the one that keeps the routing honest in both directions:
/// nothing in the schema requires `email` to look like an address, so an operator-created row
/// can hold a bare string there. If the lookup fell back to matching `email` as well, that row
/// would answer to a name its owner never chose as a username.
#[tokio::test]
async fn a_bare_identifier_only_ever_resolves_as_a_username() {
    let db = TestDb::spawn().await;
    seed::user(&db, "other").email("bare").create().await;

    assert!(
        users::find_credentials(&db.pool, "bare")
            .await
            .expect("credential lookup")
            .is_none(),
        "a bare identifier must not be matched against the email column"
    );
    assert!(
        users::find_credentials(&db.pool, "other")
            .await
            .expect("credential lookup")
            .is_some(),
    );
}

/// Both identifier columns are `citext`, so lookup and uniqueness agree on case.
///
/// `email` and `username` are `citext` (migrations 0001 and 0004), so `Alice@Example.com` and
/// `alice@example.com` are one account to the unique index. The bug: `sqlx` binds a Rust `&str`
/// as `text`, and `citext = text` resolves, through citext's implicit cast, to `text = text`, so
/// every *lookup* is case-sensitive. The difference is only the OID on the wire, and the offline
/// `.sqlx` cache records the parameter as `citext`, so even the metadata looks fine.
///
/// The effect is a silent, total lockout. Registration refuses the second casing as a duplicate,
/// sign-in refuses the first, and password reset and resend-confirmation answer identically
/// whether or not an address is known (see `find_by_email`), so a user who capitalised their
/// address differently cannot sign in, recover or re-register, and is told nothing. Binding
/// through `repo::users::CiText` prevents it; see that type for why it is a binding, not SQL.
#[tokio::test]
async fn the_credential_lookup_is_case_insensitive_on_both_columns() {
    let db = TestDb::spawn().await;
    let user = seed::user(&db, "MixedCase")
        .email("mixed.case@example.test")
        .create()
        .await;

    for identifier in ["MIXED.CASE@EXAMPLE.TEST", "mixedcase", "MiXeDcAsE"] {
        let found = users::find_credentials(&db.pool, identifier)
            .await
            .expect("credential lookup")
            .unwrap_or_else(|| panic!("{identifier} must resolve"));
        assert_eq!(found.user.id, user, "identifier={identifier}");
    }
}

/// `email_verified` is derived, not stored: the lookup reports the flag the sign-in gate reads.
#[tokio::test]
async fn the_credential_lookup_reports_verification_and_status() {
    let db = TestDb::spawn().await;
    let user = seed::user(&db, "gate")
        .email("gate@example.test")
        .create()
        .await;

    let before = users::find_credentials(&db.pool, "gate")
        .await
        .expect("credential lookup")
        .expect("registered");
    assert!(
        !before.email_verified,
        "a freshly created account starts unverified"
    );
    assert_eq!(before.user.status, AccountStatus::Active);

    users::mark_email_verified(&db.pool, user)
        .await
        .expect("mark verified");
    user_admin::set_status(&db.pool, user, AccountStatus::Suspended, Some("test"))
        .await
        .expect("suspend");

    let after = users::find_credentials(&db.pool, "gate")
        .await
        .expect("credential lookup")
        .expect("registered");
    assert!(after.email_verified);
    assert_eq!(
        after.user.status,
        AccountStatus::Suspended,
        "suspension must reach the login path, which is the only place it is checked before a \
         session is issued"
    );
}

// ---------------------------------------------------------------------------
// Registration
// ---------------------------------------------------------------------------

/// Both identifiers are refused case-insensitively, and both report `Conflict`.
///
/// Case-insensitivity here is the schema's (`citext`), not the application's, so it is worth
/// pinning at this layer: a registration form that lowercases its input would hide a regression
/// in the column type until somebody registered through the admin console. The error mapping
/// matters too: a raw 23505 reaching the handler is a 500, which reads as an outage on a
/// registration form.
#[tokio::test]
async fn a_duplicate_email_or_username_is_refused_case_insensitively() {
    let db = TestDb::spawn().await;
    seed::user(&db, "taken")
        .email("taken@example.test")
        .create()
        .await;

    let cases = [
        ("taken@example.test", "fresh-a"),
        ("TAKEN@EXAMPLE.TEST", "fresh-b"),
        ("fresh-a@example.test", "taken"),
        ("fresh-b@example.test", "TAKEN"),
    ];
    for (email, username) in cases {
        let err = users::create(&db.pool, email, username, &a_hash(username))
            .await
            .expect_err(&format!("({email}, {username}) must be refused"));
        assert!(
            matches!(err, DbError::Conflict(_)),
            "({email}, {username}) produced {err:?}, not a Conflict"
        );
    }
}

/// The schema, not just the validator, refuses a username containing `@`.
///
/// The last of three layers against ambiguous identifiers. A username reaching the database
/// through any path that skips `validate_username` (a seed script, the admin console, an import)
/// must still be rejected, because the *stored* row makes a lookup ambiguous. This is a CHECK
/// violation, not a uniqueness one, so it does **not** map to `Conflict`: `create` only rewrites
/// 23505.
#[tokio::test]
async fn the_schema_refuses_a_username_containing_an_at_sign() {
    let db = TestDb::spawn().await;

    let err = users::create(
        &db.pool,
        "impostor@example.test",
        "victim@example.test",
        &a_hash("impostor"),
    )
    .await
    .expect_err("a username containing @ must not be storable");
    assert!(
        matches!(err, DbError::Sqlx(_)),
        "expected the CHECK constraint to reject it, got {err:?}"
    );
}

// ---------------------------------------------------------------------------
// Password reset
// ---------------------------------------------------------------------------

/// A reset token is single-use, and the second attempt loses instead of both winning.
///
/// `consume_password_reset` is the whole guard: `AND used_at IS NULL` makes the flip atomic, so
/// of two concurrent resets presenting the same token exactly one sees `1`. Without it both see
/// `1`, and a reset link mailed once is replayable for its entire TTL by anyone who reads the
/// mailbox later.
#[tokio::test]
async fn a_password_reset_token_can_be_consumed_exactly_once() {
    let db = TestDb::spawn().await;
    let user = seed::user(&db, "reset")
        .email("reset@example.test")
        .create()
        .await;
    users::insert_password_reset(
        &db.pool,
        user,
        "reset-hash",
        OffsetDateTime::now_utc() + Duration::hours(1),
    )
    .await
    .expect("insert reset token");

    let record = users::find_password_reset(&db.pool, "reset-hash")
        .await
        .expect("lookup")
        .expect("present");
    assert_eq!(record.user_id, user);
    assert!(record.used_at.is_none());

    assert_eq!(
        users::consume_password_reset(&db.pool, record.id)
            .await
            .expect("consume"),
        1
    );
    assert_eq!(
        users::consume_password_reset(&db.pool, record.id)
            .await
            .expect("consume again"),
        0,
        "a consumed reset token must not be consumable a second time"
    );
    assert!(
        users::find_password_reset(&db.pool, "reset-hash")
            .await
            .expect("lookup")
            .expect("present")
            .used_at
            .is_some()
    );
}

/// Expiry is reported by the lookup **and** enforced by `consume_password_reset`.
///
/// The repository answers "is this token known" separately, so the handler can respond
/// identically for unknown, expired and already-used tokens. The bug: a consume checking only
/// `used_at`, while the handler hashes the new password between lookup and consume, honours a
/// token that expired while that hash waited for a slot.
#[tokio::test]
async fn an_expired_reset_token_is_reported_expired_and_cannot_be_consumed() {
    let db = TestDb::spawn().await;
    let user = seed::user(&db, "stale-reset")
        .email("stale-reset@example.test")
        .create()
        .await;
    users::insert_password_reset(
        &db.pool,
        user,
        "stale-hash",
        OffsetDateTime::now_utc() + Duration::hours(1),
    )
    .await
    .expect("insert reset token");
    db.execute("UPDATE password_reset_tokens SET expires_at = now() - interval '1 second'")
        .await;

    let record = users::find_password_reset(&db.pool, "stale-hash")
        .await
        .expect("lookup")
        .expect("an expired token is still findable");
    assert!(
        record.expires_at <= OffsetDateTime::now_utc(),
        "the expiry the handler compares against must survive the round trip"
    );
    assert_eq!(
        users::consume_password_reset(&db.pool, record.id)
            .await
            .expect("consume"),
        0,
        "an expired reset token must not be consumable"
    );
}

/// A password reset replaces the hash and invalidates every live session for that user only.
///
/// Ending every session is the second half of a reset: the point is that a session stolen
/// before the reset dies with the credential it was minted from. Scoping is the risk: the
/// statement's only predicate on identity is the subject.
#[tokio::test]
async fn a_password_reset_invalidates_only_the_resetting_users_sessions() {
    let db = TestDb::spawn().await;
    let subject = seed::user(&db, "subject")
        .email("subject@example.test")
        .create()
        .await;
    let bystander = seed::user(&db, "bystander")
        .email("bystander@example.test")
        .create()
        .await;
    let subject_session = a_session(&db, subject, "subject-token").await;
    let bystander_session = a_session(&db, bystander, "bystander-token").await;

    users::update_password(&db.pool, subject, "$argon2id$rotated")
        .await
        .expect("update password");
    end_all(&db, subject, ended_by("password_reset")).await;

    assert_eq!(
        users::find_credentials(&db.pool, "subject")
            .await
            .expect("lookup")
            .expect("present")
            .password_hash,
        "$argon2id$rotated"
    );
    assert!(ended_at(&db, subject_session).await.is_some());
    assert!(
        ended_at(&db, bystander_session).await.is_none(),
        "one user's password reset must not sign another user out"
    );
    assert!(
        matches!(
            users::update_password(&db.pool, UserId::new(), "$argon2id$nobody").await,
            Err(DbError::NotFound)
        ),
        "writing a password for a user that does not exist must fail, not silently no-op"
    );
}

// ---------------------------------------------------------------------------
// Email verification
// ---------------------------------------------------------------------------

/// A reset token that expires after its transaction began cannot be consumed.
///
/// The bug: the consume compared against `now()`, the start of a transaction that then waits for
/// the session lock, so a link that expired during the wait was honoured.
#[tokio::test]
async fn a_reset_token_expiring_mid_transaction_cannot_be_consumed() {
    let db = TestDb::spawn().await;
    let user = seed::user(&db, "tx-reset")
        .email("tx-reset@example.test")
        .create()
        .await;
    users::insert_password_reset(
        &db.pool,
        user,
        "mid-tx-hash",
        OffsetDateTime::now_utc() + Duration::hours(1),
    )
    .await
    .expect("insert");
    let id = users::find_password_reset(&db.pool, "mid-tx-hash")
        .await
        .expect("find")
        .expect("the token exists")
        .id;

    let mut tx = tankovault_db::begin(&db.pool).await.expect("begin");
    // Later than the transaction's `now()`, already past when the consume runs.
    sqlx::query("UPDATE password_reset_tokens SET expires_at = clock_timestamp()")
        .execute(&mut *tx)
        .await
        .expect("expire");
    assert_eq!(
        users::consume_password_reset(&mut *tx, id)
            .await
            .expect("consume"),
        0
    );
}

/// A verification token that expires after its transaction began cannot be consumed.
///
/// The bug: the consume compared against `now()`, the start of a transaction that then waits for
/// the session lock, so a link that expired during the wait was honoured.
#[tokio::test]
async fn a_verification_token_expiring_mid_transaction_cannot_be_consumed() {
    let db = TestDb::spawn().await;
    let user = seed::user(&db, "tx-verification")
        .email("tx-verification@example.test")
        .create()
        .await;
    users::insert_email_verification(
        &db.pool,
        user,
        "mid-tx-hash",
        OffsetDateTime::now_utc() + Duration::hours(1),
    )
    .await
    .expect("insert");
    let id = users::find_email_verification(&db.pool, "mid-tx-hash")
        .await
        .expect("find")
        .expect("the token exists")
        .id;

    let mut tx = tankovault_db::begin(&db.pool).await.expect("begin");
    // Later than the transaction's `now()`, already past when the consume runs.
    sqlx::query("UPDATE email_verification_tokens SET expires_at = clock_timestamp()")
        .execute(&mut *tx)
        .await
        .expect("expire");
    assert_eq!(
        users::consume_email_verification(&mut *tx, id)
            .await
            .expect("consume"),
        0
    );
}

/// An expired verification token cannot be consumed, mirroring the reset token.
///
/// The bug: `consume_email_verification` checked only `used_at`, so a token that expired
/// between the handler's lookup and the consume was still honoured.
#[tokio::test]
async fn an_expired_verification_token_cannot_be_consumed() {
    let db = TestDb::spawn().await;
    let user = seed::user(&db, "stale-confirm")
        .email("stale-confirm@example.test")
        .create()
        .await;
    users::insert_email_verification(
        &db.pool,
        user,
        "stale-verify-hash",
        OffsetDateTime::now_utc() + Duration::hours(1),
    )
    .await
    .expect("insert verification token");
    db.execute("UPDATE email_verification_tokens SET expires_at = now() - interval '1 second'")
        .await;

    let record = users::find_email_verification(&db.pool, "stale-verify-hash")
        .await
        .expect("lookup")
        .expect("an expired token is still findable");
    assert_eq!(
        users::consume_email_verification(&db.pool, record.id)
            .await
            .expect("consume"),
        0,
        "an expired verification token must not be consumable"
    );
}

/// Verification tokens are single-use, and confirming twice keeps the original instant.
///
/// `COALESCE(email_verified_at, now())` makes `mark_email_verified` idempotent. A plain
/// `SET email_verified_at = now()` would pass every functional test while resetting "verified
/// since" on every replay of the link, so the one timestamp that could date an account takeover
/// would always read "just now".
#[tokio::test]
async fn email_verification_is_single_use_and_confirming_twice_keeps_the_first_instant() {
    let db = TestDb::spawn().await;
    let user = seed::user(&db, "confirm")
        .email("confirm@example.test")
        .create()
        .await;
    users::insert_email_verification(
        &db.pool,
        user,
        "verify-hash",
        OffsetDateTime::now_utc() + Duration::hours(24),
    )
    .await
    .expect("insert verification token");

    let record = users::find_email_verification(&db.pool, "verify-hash")
        .await
        .expect("lookup")
        .expect("present");
    assert_eq!(record.user_id, user);
    assert_eq!(
        users::consume_email_verification(&db.pool, record.id)
            .await
            .expect("consume"),
        1
    );
    assert_eq!(
        users::consume_email_verification(&db.pool, record.id)
            .await
            .expect("consume again"),
        0,
        "a consumed verification token must not be consumable a second time"
    );

    users::mark_email_verified(&db.pool, user)
        .await
        .expect("mark verified");
    let first = email_verified_at(&db, user).await.expect("verified");
    users::mark_email_verified(&db.pool, user)
        .await
        .expect("mark verified again");
    assert_eq!(
        email_verified_at(&db, user).await,
        Some(first),
        "re-confirming must leave the original verification instant untouched"
    );
}

/// The resend-confirmation lookup reports the flag, matches case-insensitively, and answers
/// `None` for an unregistered address.
///
/// `None`, not an error, is the anti-enumeration contract: the handler responds identically
/// either way, which needs this call not to distinguish them by failing. That silence is also
/// what hides the `citext` binding bug
/// ([`the_credential_lookup_is_case_insensitive_on_both_columns`]) from the outside: a registered
/// address that fails to match looks exactly like an unregistered one.
#[tokio::test]
async fn the_resend_lookup_reports_verification_without_disclosing_registration() {
    let db = TestDb::spawn().await;
    let user = seed::user(&db, "resend")
        .email("resend@example.test")
        .create()
        .await;

    let (found, verified) = users::find_by_email_with_verification(&db.pool, "RESEND@EXAMPLE.TEST")
        .await
        .expect("lookup")
        .expect("registered");
    assert_eq!(found.id, user);
    assert!(!verified);

    users::mark_email_verified(&db.pool, user)
        .await
        .expect("mark verified");
    assert!(
        users::find_by_email_with_verification(&db.pool, "resend@example.test")
            .await
            .expect("lookup")
            .expect("registered")
            .1
    );

    assert!(
        users::find_by_email_with_verification(&db.pool, "nobody@example.test")
            .await
            .expect("lookup")
            .is_none()
    );
    assert!(
        users::find_by_email(&db.pool, "NOBODY@example.test")
            .await
            .expect("lookup")
            .is_none(),
        "the forgot-password entry point must answer None, not an error, for an unknown address"
    );
    assert_eq!(
        users::find_by_email(&db.pool, "RESEND@EXAMPLE.TEST")
            .await
            .expect("lookup")
            .expect("registered")
            .id,
        user
    );
}

// ---------------------------------------------------------------------------
// A changed email loses its verification
// ---------------------------------------------------------------------------

/// Changing the address clears `email_verified_at`; changing only the username does not.
///
/// The bug: an attacker holding a short-lived access token points the account at their own
/// address, which arrives already "verified" because nothing resets the column, then drives a
/// password reset to it and locks the owner out. The `CASE` clearing the column prevents it. The
/// username half is asserted too, because the cheap over-correction, clearing on every `PATCH`,
/// would force a re-verification email for a display-name edit and get reverted as a bug.
#[tokio::test]
async fn changing_the_email_clears_verification_and_changing_the_username_does_not() {
    let db = TestDb::spawn().await;
    let user = seed::user(&db, "owner")
        .email("owner@example.test")
        .create()
        .await;
    users::mark_email_verified(&db.pool, user)
        .await
        .expect("mark verified");

    let renamed = users::update_profile(&db.pool, user, Some("owner-renamed"), None)
        .await
        .expect("rename");
    assert_eq!(renamed.username, "owner-renamed");
    assert!(
        email_verified_at(&db, user).await.is_some(),
        "a username change must not force re-verification of an unchanged address"
    );

    let unchanged = users::update_profile(&db.pool, user, None, Some("owner@example.test"))
        .await
        .expect("no-op email write");
    assert_eq!(unchanged.email, "owner@example.test");
    assert!(
        email_verified_at(&db, user).await.is_some(),
        "writing the same address back must not force re-verification"
    );

    let moved = users::update_profile(&db.pool, user, None, Some("new-owner@example.test"))
        .await
        .expect("email change");
    assert_eq!(moved.email, "new-owner@example.test");
    assert!(
        email_verified_at(&db, user).await.is_none(),
        "a changed address must inherit nothing from the old one"
    );
}

/// A case-only email edit is written through, but is not treated as a change of address.
///
/// The third face of the `citext`-versus-`text` binding bug (see
/// [`the_credential_lookup_is_case_insensitive_on_both_columns`]). `update_profile` decides
/// whether the address *changed* with `$3 <> email`; bound as `text`, that comparison honours
/// case, so correcting one's own capitalisation counts as a new address: the `CASE` clears
/// `email_verified_at`, the account drops into the unverified state that blocks sign-in, and a
/// confirmation link goes to the mailbox already in use.
///
/// Both halves are pinned: the new spelling is stored, so the user sees what they typed, and the
/// verification survives, since two spellings deliver to the same mailbox.
#[tokio::test]
async fn a_case_only_email_edit_is_stored_but_is_not_a_change_of_address() {
    let db = TestDb::spawn().await;
    let user = seed::user(&db, "casing")
        .email("casing@example.test")
        .create()
        .await;
    users::mark_email_verified(&db.pool, user)
        .await
        .expect("mark verified");

    users::update_profile(&db.pool, user, None, Some("Casing@Example.test"))
        .await
        .expect("case-only email edit");

    assert_eq!(stored_email(&db, user).await, "Casing@Example.test");
    assert!(
        email_verified_at(&db, user).await.is_some(),
        "two spellings of one address deliver to the same mailbox, so re-verification would be \
         a papercut with no security value"
    );
}

/// A profile update onto another account's identifier is a `Conflict`, not a 500.
///
/// `update_profile` repeats `create`'s 23505 rewrite; the two are separate `map_err` closures,
/// so the mapping can be present on one path and absent on the other. It is the *same* two
/// unique constraints either way.
#[tokio::test]
async fn a_profile_update_onto_a_taken_identifier_is_a_conflict() {
    let db = TestDb::spawn().await;
    seed::user(&db, "first")
        .email("first@example.test")
        .create()
        .await;
    let second = seed::user(&db, "second")
        .email("second@example.test")
        .create()
        .await;

    for (username, email) in [(None, Some("FIRST@example.test")), (Some("First"), None)] {
        let err = users::update_profile(&db.pool, second, username, email)
            .await
            .expect_err("must collide with the first account");
        assert!(
            matches!(err, DbError::Conflict(_)),
            "expected a Conflict, got {err:?}"
        );
    }
}

// ---------------------------------------------------------------------------
// Sessions
// ---------------------------------------------------------------------------

/// One user must not be able to revoke another user's session.
///
/// The ownership check is `Sessions::end_session` comparing the session's subject with the
/// caller's, easy to lose while "simplifying" the call to the session id alone. That version compiles, passes every single-user test,
/// and turns `DELETE /v1/me/sessions/{id}` into a way for any signed-in account to sign out any
/// other.
#[tokio::test]
async fn a_session_belonging_to_another_user_cannot_be_revoked() {
    let db = TestDb::spawn().await;
    let owner = seed::user(&db, "owner2")
        .email("owner2@example.test")
        .create()
        .await;
    let stranger = seed::user(&db, "stranger")
        .email("stranger@example.test")
        .create()
        .await;
    let owner_session = a_session(&db, owner, "owner-token").await;

    assert_eq!(
        end_session(&db, stranger, owner_session).await,
        0,
        "revoking a session that is not the caller's must affect no rows"
    );
    assert!(
        ended_at(&db, owner_session).await.is_none(),
        "the victim's session must still be live"
    );
    assert_eq!(
        end_session(&db, owner, owner_session).await,
        1,
        "the owner must still be able to revoke it"
    );
}

/// Revoking a session ends it with every refresh token it still holds, and it leaves the listing.
///
/// Rotation mints a new token on every refresh, so revoking the session row alone would leave a
/// live token the next refresh could present. The listing is asserted in the same test because
/// "did it work" is a question the user asks by reloading the sessions page.
#[tokio::test]
async fn revoking_a_session_revokes_its_tokens_and_it_drops_out_of_the_listing() {
    let db = TestDb::spawn().await;
    let user = seed::user(&db, "multi")
        .email("multi@example.test")
        .create()
        .await;
    let laptop = a_session(&db, user, "laptop-a").await;
    let phone = a_session(&db, user, "phone-a").await;
    sqlx::query(
        "INSERT INTO tessera.refresh_tokens (id, session_id, token_hash, expires_at) \
         VALUES (gen_random_uuid(), $1, 'laptop-b', now() + interval '30 days')",
    )
    .bind(laptop)
    .execute(&db.pool)
    .await
    .expect("second laptop token");

    assert_eq!(
        listed(&db, user).await.len(),
        2,
        "a session with two live tokens is listed once"
    );
    assert_eq!(end_session(&db, user, laptop).await, 1);
    let live_tokens: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM tessera.refresh_tokens WHERE session_id = $1 AND revoked_at IS NULL",
    )
    .bind(laptop)
    .fetch_one(&db.pool)
    .await
    .expect("count");
    assert_eq!(
        live_tokens, 0,
        "every token of the ended session is revoked"
    );

    let remaining = listed(&db, user).await;
    assert_eq!(
        remaining.iter().map(|s| s.id).collect::<Vec<_>>(),
        vec![phone],
        "only the untouched session may remain listed"
    );
}

/// The listing is scoped to its user, ordered newest first, and excludes ended, expired and
/// absolutely expired sessions.
#[tokio::test]
async fn the_session_listing_is_scoped_ordered_and_live_only() {
    let db = TestDb::spawn().await;
    let user = seed::user(&db, "listing")
        .email("listing@example.test")
        .create()
        .await;
    let other = seed::user(&db, "other-listing")
        .email("other-listing@example.test")
        .create()
        .await;

    let revoked = a_session(&db, user, "revoked").await;
    let middle = a_session(&db, user, "middle").await;
    let newest = a_session(&db, user, "newest").await;
    let idle = a_session(&db, user, "idle").await;
    let capped = a_session(&db, user, "capped").await;
    a_session(&db, other, "someone-else").await;

    // Several inserts inside one test can share a transaction timestamp, so "newest first" is
    // only well defined once it is pinned.
    sqlx::query(
        "UPDATE tessera.sessions SET created_at = timestamptz '2024-01-01 00:00:00Z' \
         + CASE id WHEN $1 THEN interval '1 hour' WHEN $2 THEN interval '2 hours' \
                   ELSE interval '3 hours' END",
    )
    .bind(middle)
    .bind(revoked)
    .execute(&db.pool)
    .await
    .expect("pin creation order");
    db.execute(
        "UPDATE tessera.refresh_tokens SET expires_at = now() - interval '1 day' \
         WHERE token_hash = 'idle'",
    )
    .await;
    db.execute(
        "UPDATE tessera.sessions SET absolute_expires_at = now() - interval '1 second' \
         WHERE id = (SELECT session_id FROM tessera.refresh_tokens WHERE token_hash = 'capped')",
    )
    .await;
    end_session(&db, user, revoked).await;

    let listed = listed(&db, user).await;
    assert_eq!(
        listed.iter().map(|s| s.id).collect::<Vec<_>>(),
        vec![newest, middle],
        "the revoked, the idle and the capped session must all be excluded, and the survivors \
         listed newest first"
    );
    assert!(listed.iter().all(|s| s.id != idle && s.id != capped));
    assert!(listed[0].renewable_until > OffsetDateTime::now_utc());
    assert!(
        !self::listed(&db, other).await.is_empty(),
        "the other user's session must be unaffected"
    );
}

/// A session's listed expiry is its idle limit cut short by its absolute one.
///
/// The bug this pins: listing only the refresh token's expiry shows a session that ends in
/// thirty days although its ninety-day cap ends it tomorrow.
#[tokio::test]
async fn a_listed_expiry_is_never_past_the_absolute_limit() {
    let db = TestDb::spawn().await;
    let user = seed::user(&db, "capped")
        .email("capped@example.test")
        .create()
        .await;
    let session = a_session(&db, user, "capped-token").await;
    let cap: OffsetDateTime = sqlx::query_scalar(
        "UPDATE tessera.sessions SET absolute_expires_at = now() + interval '1 day' WHERE id = $1 \
         RETURNING absolute_expires_at",
    )
    .bind(session)
    .fetch_one(&db.pool)
    .await
    .expect("cap");

    let listed = listed(&db, user).await;
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].renewable_until, cap);
}

/// Rolling back the session system's adoption of legacy sessions does not revive the ones it
/// ended.
///
/// The bug this pins: the down migration left every adopted legacy token live, so after a
/// rollback the previous release honoured a session that a sign-out or password reset under the
/// session system had ended, and a stolen cookie for it worked again.
#[tokio::test]
async fn rolling_back_the_adoption_does_not_revive_an_ended_session() {
    let db = TestDb::spawn().await;
    let user = seed::user(&db, "rollback")
        .email("rollback@example.test")
        .create()
        .await;
    let (ended, kept) = (Uuid::now_v7(), Uuid::now_v7());
    for (family, hash) in [(ended, "ended-legacy"), (kept, "kept-legacy")] {
        sqlx::query(
            "INSERT INTO refresh_tokens (id, user_id, family_id, token_hash, expires_at) \
             VALUES (gen_random_uuid(), $1, $2, $3, now() + interval '1 day')",
        )
        .bind(user.as_uuid())
        .bind(family)
        .bind(hash)
        .execute(&db.pool)
        .await
        .expect("legacy token");
    }
    // The adoption ran before sessions had to be bound, so it writes none.
    db.execute("ALTER TABLE tessera.sessions DROP CONSTRAINT tankovault_sessions_bound_to_a_key")
        .await;
    sqlx::raw_sql(include_str!(
        "../../../migrations/0076_tessera_adopt_sessions.up.sql"
    ))
    .execute(&db.pool)
    .await
    .expect("adopt");
    assert_eq!(
        end_session(&db, user, ended).await,
        1,
        "end one adopted session"
    );
    sqlx::raw_sql(include_str!(
        "../../../migrations/0076_tessera_adopt_sessions.down.sql"
    ))
    .execute(&db.pool)
    .await
    .expect("roll back");

    let live: Vec<String> = sqlx::query_scalar(
        "SELECT token_hash FROM refresh_tokens WHERE revoked_at IS NULL ORDER BY token_hash",
    )
    .fetch_all(&db.pool)
    .await
    .expect("read");
    assert_eq!(live, ["kept-legacy"]);
}

/// The operator console's session count agrees with the reader's own session list.
///
/// The bug this pins: the two read the same tables with separately written predicates, so a
/// session one counted as live and the other did not (all its tokens revoked, or past its
/// absolute limit) showed the operator a session the reader could not see or revoke.
#[tokio::test]
async fn the_admin_session_count_agrees_with_the_session_list() {
    let db = TestDb::spawn().await;
    let user = seed::user(&db, "counted")
        .email("counted@example.test")
        .create()
        .await;
    let other = seed::user(&db, "uncounted")
        .email("uncounted@example.test")
        .create()
        .await;
    a_session(&db, user, "live").await;
    a_session(&db, user, "tokens-revoked").await;
    a_session(&db, user, "tokens-expired").await;
    let revoked = a_session(&db, user, "session-revoked").await;
    a_session(&db, user, "session-capped").await;
    a_session(&db, other, "someone-else").await;
    db.execute(
        "UPDATE tessera.refresh_tokens SET revoked_at = now() WHERE token_hash = 'tokens-revoked'",
    )
    .await;
    db.execute(
        "UPDATE tessera.refresh_tokens SET expires_at = now() - interval '1 second' \
         WHERE token_hash = 'tokens-expired'",
    )
    .await;
    db.execute(
        "UPDATE tessera.sessions SET absolute_expires_at = now() - interval '1 second' \
         WHERE id = (SELECT session_id FROM tessera.refresh_tokens WHERE token_hash = 'session-capped')",
    )
    .await;
    end_session(&db, user, revoked).await;

    let listed = listed(&db, user).await.len();
    let counted = user_admin::detail(&db.pool, user)
        .await
        .expect("detail")
        .active_sessions;
    assert_eq!(listed, 1);
    assert_eq!(counted, i64::try_from(listed).expect("small"));
}

/// A forced sign-out reports how many sessions it ended, and ends nobody else's.
///
/// An operator forcing a sign-out needs to be told whether there was anything to sign out of.
/// The second call returning `0` makes that number meaningful, not a constant.
#[tokio::test]
async fn revoking_all_sessions_reports_the_count_and_is_scoped_to_one_user() {
    let db = TestDb::spawn().await;
    let user = seed::user(&db, "sweep")
        .email("sweep@example.test")
        .create()
        .await;
    let bystander = seed::user(&db, "sweep-other")
        .email("sweep-other@example.test")
        .create()
        .await;
    a_session(&db, user, "sweep-1").await;
    a_session(&db, user, "sweep-2").await;
    let other = a_session(&db, bystander, "sweep-other-1").await;

    assert_eq!(end_all(&db, user, ended_by("admin_revoked")).await, 2);
    assert_eq!(
        end_all(&db, user, ended_by("admin_revoked")).await,
        0,
        "a second forced sign-out has nothing left to revoke"
    );
    assert!(
        ended_at(&db, other).await.is_none(),
        "another account's session must survive"
    );
}

/// Ending every session also makes the access tokens already handed out stale.
///
/// Without the epoch bump an access token minted before a password change keeps working until
/// it expires, though its session is gone.
#[tokio::test]
async fn revoking_all_sessions_bumps_the_subjects_epoch() {
    let db = TestDb::spawn().await;
    let user = seed::user(&db, "epoch")
        .email("epoch@example.test")
        .create()
        .await;
    a_session(&db, user, "epoch-1").await;
    let epoch = || async {
        sqlx::query_scalar::<_, Option<i64>>(
            "SELECT (SELECT epoch FROM tessera.subject_epochs WHERE subject = $1::uuid::text)",
        )
        .bind(user.as_uuid())
        .fetch_one(&db.pool)
        .await
        .expect("epoch")
        .unwrap_or(0)
    };
    let before = epoch().await;
    end_all(&db, user, ended_by("password_changed")).await;
    assert!(epoch().await > before);
}

// ---------------------------------------------------------------------------
// Notification preferences, account state, last login
// ---------------------------------------------------------------------------

/// Preferences default to `{}` and round-trip unchanged.
///
/// An empty document means "use the product defaults", and the read is deliberately total: an
/// unknown id also answers the defaults, because the column is `NOT NULL DEFAULT '{}'` and the
/// caller is always an authenticated principal. The write is *not* total, reporting `NotFound`;
/// the asymmetry is pinned so nobody makes the write silent, which would turn a settings save
/// against a deleted account into a success.
///
/// A document this build cannot parse reads as the defaults, since failing here would cost the
/// reader the notification the preferences only shape.
#[tokio::test]
async fn notification_prefs_default_and_round_trip() {
    let db = TestDb::spawn().await;
    let user = seed::user(&db, "prefs")
        .email("prefs@example.test")
        .create()
        .await;

    assert_eq!(
        users::get_notification_prefs(&db.pool, user)
            .await
            .expect("read prefs"),
        NotificationPrefs::default(),
        "an account that has never saved preferences reads as defaults"
    );

    let prefs = NotificationPrefs {
        watch_status: StatusPrefs {
            dropped: true,
            ..StatusPrefs::default()
        },
        ..NotificationPrefs::default()
    };
    users::set_notification_prefs(&db.pool, user, &prefs)
        .await
        .expect("write prefs");
    assert_eq!(
        users::get_notification_prefs(&db.pool, user)
            .await
            .expect("read prefs"),
        prefs
    );

    sqlx::query("UPDATE users SET notification_prefs = '[\"not a document\"]' WHERE id = $1")
        .bind(user.as_uuid())
        .execute(&db.pool)
        .await
        .expect("store an unparseable document");
    assert_eq!(
        users::get_notification_prefs(&db.pool, user)
            .await
            .expect("read prefs"),
        NotificationPrefs::default(),
        "an unparseable document reads as the defaults, not as an error"
    );

    let ghost = UserId::new();
    assert_eq!(
        users::get_notification_prefs(&db.pool, ghost)
            .await
            .expect("read prefs for an unknown id"),
        NotificationPrefs::default(),
        "the read is total"
    );
    assert!(
        matches!(
            users::set_notification_prefs(&db.pool, ghost, &prefs).await,
            Err(DbError::NotFound)
        ),
        "the write is not: saving settings for an account that does not exist must fail"
    );
}

/// `account_state` is the suspension check the authorization layer makes on every request.
///
/// `None` for an unknown id is the meaningful case: it is how a request bearing a still-valid
/// access token for a *deleted* account is refused. Returning a default `Active` state instead
/// would keep a deleted user signed in until their token expired.
#[tokio::test]
async fn account_state_reflects_suspension_and_is_absent_for_an_unknown_id() {
    let db = TestDb::spawn().await;
    let user = seed::user(&db, "state")
        .email("state@example.test")
        .create()
        .await;

    assert_eq!(
        users::account_state(&db.pool, user)
            .await
            .expect("read state")
            .expect("present")
            .status,
        AccountStatus::Active
    );

    user_admin::set_status(&db.pool, user, AccountStatus::Suspended, Some("test"))
        .await
        .expect("suspend");
    assert_eq!(
        users::account_state(&db.pool, user)
            .await
            .expect("read state")
            .expect("present")
            .status,
        AccountStatus::Suspended
    );

    assert!(
        users::account_state(&db.pool, UserId::new())
            .await
            .expect("read state")
            .is_none(),
        "an unknown id must be absent, not a default Active state"
    );

    // `get` answers the same question with the whole record and reports the missing row as an
    // error, not `None`. The two serve different layers and must not be merged into one shape
    // without deciding which caller changes.
    assert_eq!(
        users::get(&db.pool, user).await.expect("get").username,
        "state"
    );
    assert!(matches!(
        users::get(&db.pool, UserId::new()).await,
        Err(DbError::NotFound)
    ));
}

/// Only a completed sign-in advances `last_login_at`; looking the account up does not.
///
/// A separate statement writes the timestamp so a *failed* attempt cannot move it. Folding it
/// into `find_credentials` as an `UPDATE … RETURNING` would save a round trip and advance "last
/// login" on every password guess, telling the operator and the user that the attacker's guess
/// was a successful sign-in.
#[tokio::test]
async fn only_a_completed_sign_in_advances_last_login() {
    let db = TestDb::spawn().await;
    let user = seed::user(&db, "login")
        .email("login@example.test")
        .create()
        .await;

    assert!(
        last_login_at(&db, user).await.is_none(),
        "a new account has never signed in"
    );
    users::find_credentials(&db.pool, "login@example.test")
        .await
        .expect("credential lookup");
    assert!(
        last_login_at(&db, user).await.is_none(),
        "looking credentials up is not signing in"
    );

    users::touch_last_login(&db.pool, user)
        .await
        .expect("touch last login");
    let first = last_login_at(&db, user).await.expect("recorded");

    users::touch_last_login(&db.pool, user)
        .await
        .expect("touch last login again");
    assert!(
        last_login_at(&db, user).await.expect("recorded") >= first,
        "a later sign-in must not move the timestamp backwards"
    );

    // Total, like the other write-by-id helpers that have no caller-visible failure: a sign-in
    // for an id that no longer exists is already impossible upstream.
    users::touch_last_login(&db.pool, UserId::new())
        .await
        .expect("touching an unknown id is a no-op, not an error");
}

// ---------------------------------------------------------------------------
// Source preferences
// ---------------------------------------------------------------------------

/// The order is the whole preference, so a write has to *replace* it.
///
/// A differential against a naive upsert: merging instead of replacing would leave the demoted
/// provider ranked and the positions non-contiguous, which the unique index on
/// `(user_id, position)` rejects on the *next* write, one edit later, against a list the reader
/// has moved on from.
#[tokio::test]
async fn saving_a_provider_order_replaces_the_previous_one() {
    let db = TestDb::spawn().await;
    let user = seed::user(&db, "ranker")
        .email("ranker@example.test")
        .create()
        .await;
    let first = seed::provider(&db, "alpha").create().await;
    let second = seed::provider(&db, "beta").create().await;

    users::set_provider_priority(&db.pool, user, &[first, second])
        .await
        .expect("save the order");
    let ranked = users::get_provider_priority(&db.pool, user)
        .await
        .expect("read the order");
    assert_eq!(
        ranked.iter().map(|p| p.slug.as_str()).collect::<Vec<_>>(),
        ["alpha", "beta"],
        "the stored order is the order given, not the insertion order"
    );

    users::set_provider_priority(&db.pool, user, &[second])
        .await
        .expect("replace the order");
    let ranked = users::get_provider_priority(&db.pool, user)
        .await
        .expect("read the replaced order");
    assert_eq!(
        ranked.iter().map(|p| p.slug.as_str()).collect::<Vec<_>>(),
        ["beta"],
        "a provider left out of the new order is unranked, not kept"
    );

    users::set_provider_priority(&db.pool, user, &[])
        .await
        .expect("clear the order");
    assert!(
        users::get_provider_priority(&db.pool, user)
            .await
            .expect("read the cleared order")
            .is_empty(),
        "an empty list clears the preference"
    );
}

/// A disabled provider carries nothing a reader can open, so it must not come back from a read,
/// or the account panel offers a rank that can never apply and the Series screen ranks against a
/// provider in no source list.
#[tokio::test]
async fn a_disabled_provider_drops_out_of_the_order() {
    let db = TestDb::spawn().await;
    let user = seed::user(&db, "disabled-rank")
        .email("disabled-rank@example.test")
        .create()
        .await;
    let provider = seed::provider(&db, "retired").create().await;
    users::set_provider_priority(&db.pool, user, &[provider])
        .await
        .expect("save the order");

    sqlx::query("UPDATE providers SET state = 'disabled' WHERE id = $1")
        .bind(provider.as_uuid())
        .execute(&db.pool)
        .await
        .expect("disable the provider");

    assert!(
        users::get_provider_priority(&db.pool, user)
            .await
            .expect("read the order")
            .is_empty(),
        "a disabled provider is not offered as a ranked source"
    );
}

/// Registration answers from `is_username_protected` and deletes with
/// `release_unconfirmed_username`: a gap between them reveals whether an email is registered, and
/// one that errs the other way deletes an account in use.
#[tokio::test]
async fn the_username_check_is_the_complement_of_the_release() {
    let db = TestDb::spawn().await;
    let states = [
        ("pending", "SELECT 1", false),
        (
            "confirmed",
            "UPDATE users SET email_verified_at = now() WHERE username = 'confirmed'",
            true,
        ),
        (
            "signedin",
            "UPDATE users SET last_login_at = now() WHERE username = 'signedin'",
            true,
        ),
        (
            "session",
            "INSERT INTO refresh_tokens (id, user_id, family_id, token_hash, expires_at) \
             SELECT gen_random_uuid(), id, gen_random_uuid(), 'h', now() FROM users \
             WHERE username = 'session'",
            true,
        ),
        (
            "tessera",
            "INSERT INTO tessera.sessions \
                 (id, subject, jkt, created_at, absolute_expires_at, last_refreshed_at) \
             SELECT gen_random_uuid(), id::text, 'test-jkt', now(), now(), now() FROM users \
             WHERE username = 'tessera'",
            true,
        ),
        (
            "privileged",
            "INSERT INTO user_permissions (user_id, permission) \
             SELECT id, 'users.read' FROM users WHERE username = 'privileged'",
            true,
        ),
    ];
    for (name, arrange, protected) in states {
        unconfirmed(&db, name).await;
        db.execute(arrange).await;
        assert_eq!(
            users::is_username_protected(&db.pool, name)
                .await
                .expect("check"),
            protected,
            "{name}"
        );
        assert_eq!(
            users::release_unconfirmed_username(&db.pool, name)
                .await
                .expect("release")
                .is_some(),
            !protected,
            "{name}"
        );
    }
}

/// Clearing a confirmation in plain SQL leaves the mark: a replica on the previous release does
/// exactly that, and its accounts would be deletable for good.
#[tokio::test]
async fn clearing_a_confirmation_by_hand_keeps_the_account_protected() {
    let db = TestDb::spawn().await;
    unconfirmed(&db, "old").await;
    db.execute("UPDATE users SET email_verified_at = now()")
        .await;
    db.execute("UPDATE users SET email_verified_at = NULL")
        .await;
    assert!(
        users::is_username_protected(&db.pool, "old")
            .await
            .expect("check")
    );
}

/// The backfill of migration 0071 marks accounts that were in use, and not a pending sign-up.
#[tokio::test]
async fn the_backfill_marks_every_account_in_use_and_no_pending_one() {
    let sql = include_str!("../../../migrations/0071_email_previously_verified.up.sql");
    let backfill = &sql[sql.find("UPDATE users u SET").expect("the backfill")..];
    let db = TestDb::spawn().await;
    for name in ["pending", "signedin", "session", "link"] {
        unconfirmed(&db, name).await;
    }
    for arrange in [
        "UPDATE users SET last_login_at = now() WHERE username = 'signedin'",
        "INSERT INTO refresh_tokens (id, user_id, family_id, token_hash, expires_at) \
         SELECT gen_random_uuid(), id, gen_random_uuid(), 'h', now() FROM users \
         WHERE username = 'session'",
        "INSERT INTO email_verification_tokens (id, user_id, token_hash, expires_at, used_at) \
         SELECT gen_random_uuid(), id, 'h', now(), now() FROM users WHERE username = 'link'",
        backfill,
    ] {
        db.execute(arrange).await;
    }
    let marked: Vec<String> = sqlx::query_scalar(
        "SELECT username::text FROM users WHERE email_previously_verified_at IS NOT NULL \
         ORDER BY username",
    )
    .fetch_all(&db.pool)
    .await
    .expect("read");
    assert_eq!(marked, ["link", "session", "signedin"]);
}

async fn unconfirmed(db: &TestDb, name: &str) {
    users::create(&db.pool, &format!("{name}@example.test"), name, "hash")
        .await
        .expect("create");
}
