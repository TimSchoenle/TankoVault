//! The host's half of the session system's epoch contract (`migrations/0075`): every change a
//! token's claims depend on bumps the subject's epoch in the same transaction, and nothing else
//! does.
//!
//! A missing trigger fails *open*: tokens minted before the change keep their old claims (a
//! revoked permission, a suspension) until they expire. An over-eager one fails loud but costly:
//! every session of the account refreshes. Both are pinned here.
//!
//! Opt-in: gated behind the `integration` feature because it requires Docker.
#![cfg(feature = "integration")]

use sqlx::PgPool;
use tankovault_domain::{AccountStatus, Permission, UserId};
use tankovault_test_support::TestDb;

/// The subject's epoch; 1 when it has never been bumped (no row yet).
async fn epoch(pool: &PgPool, user: UserId) -> i64 {
    sqlx::query_scalar::<_, i64>("SELECT epoch FROM tessera.subject_epochs WHERE subject = $1")
        .bind(user.as_uuid().to_string())
        .fetch_optional(pool)
        .await
        .expect("read epoch")
        .unwrap_or(1)
}

async fn run(pool: &PgPool, sql: &'static str, user: UserId) {
    sqlx::query(sql)
        .bind(user.as_uuid())
        .execute(pool)
        .await
        .unwrap_or_else(|e| panic!("{sql}: {e}"));
}

/// Asserts `sql` (with the user id as `$1`) moves the epoch by `by`.
async fn bumps(pool: &PgPool, user: UserId, sql: &'static str, by: i64) {
    let before = epoch(pool, user).await;
    run(pool, sql, user).await;
    assert_eq!(epoch(pool, user).await - before, by, "{sql}");
}

/// The ref the triggers write must be the one `UserId` renders, byte for byte: a second spelling
/// would be a bump that never reaches the tokens it should make stale.
#[tokio::test]
async fn the_subject_ref_is_the_hyphenated_lower_case_user_id() {
    let db = TestDb::spawn().await;
    let user = db
        .seed_user("ref_spelling", &[], AccountStatus::Active)
        .await;
    run(
        &db.pool,
        "UPDATE users SET username = 'renamed_ref' WHERE id = $1",
        user,
    )
    .await;
    let subjects: Vec<String> = sqlx::query_scalar("SELECT subject FROM tessera.subject_epochs")
        .fetch_all(&db.pool)
        .await
        .expect("subjects");
    assert!(
        subjects.contains(&user.as_uuid().to_string()),
        "{subjects:?}"
    );
    assert!(
        subjects
            .iter()
            .all(|s| s == &s.to_lowercase() && s.len() == 36)
    );
}

#[tokio::test]
async fn every_claim_input_bumps_the_epoch() {
    let db = TestDb::spawn().await;
    let user = db.seed_user("claims", &[], AccountStatus::Active).await;
    let pool = &db.pool;
    bumps(
        pool,
        user,
        "UPDATE users SET status = 'suspended' WHERE id = $1",
        1,
    )
    .await;
    bumps(
        pool,
        user,
        "UPDATE users SET status = 'active' WHERE id = $1",
        1,
    )
    .await;
    bumps(
        pool,
        user,
        "UPDATE users SET username = 'claims_renamed' WHERE id = $1",
        1,
    )
    .await;
    bumps(
        pool,
        user,
        "UPDATE users SET age_attested_at = now() WHERE id = $1",
        1,
    )
    .await;
    bumps(
        pool,
        user,
        "UPDATE users SET adult_opt_in = true WHERE id = $1",
        1,
    )
    .await;
    bumps(
        pool,
        user,
        "INSERT INTO user_permissions (user_id, permission) VALUES ($1, 'providers.read')",
        1,
    )
    .await;
    bumps(
        pool,
        user,
        "DELETE FROM user_permissions WHERE user_id = $1",
        1,
    )
    .await;
    bumps(
        pool,
        user,
        "INSERT INTO user_totp (user_id, secret, label) VALUES ($1, decode('00', 'hex'), 'app')",
        0,
    )
    .await;
    bumps(
        pool,
        user,
        "UPDATE user_totp SET confirmed_at = now() WHERE user_id = $1",
        1,
    )
    .await;
    bumps(pool, user, "DELETE FROM user_totp WHERE user_id = $1", 1).await;
    bumps(
        pool,
        user,
        "INSERT INTO user_webauthn_credentials (user_id, credential_id, credential, label, purpose) \
         VALUES ($1, decode('01', 'hex'), '{}', 'key', 'security_key')",
        1,
    )
    .await;
    bumps(
        pool,
        user,
        "DELETE FROM user_webauthn_credentials WHERE user_id = $1",
        1,
    )
    .await;
}

/// What no claim reads must not bump: every sign-in would otherwise refresh every other
/// session of the account.
#[tokio::test]
async fn changes_no_claim_reads_leave_the_epoch_alone() {
    let db = TestDb::spawn().await;
    let user = db.seed_user("quiet", &[], AccountStatus::Active).await;
    let pool = &db.pool;
    bumps(
        pool,
        user,
        "UPDATE users SET last_login_at = now() WHERE id = $1",
        0,
    )
    .await;
    bumps(
        pool,
        user,
        "UPDATE users SET email_verified_at = now() WHERE id = $1",
        0,
    )
    .await;
    bumps(
        pool,
        user,
        "UPDATE users SET password_hash = 'other' WHERE id = $1",
        0,
    )
    .await;
    bumps(
        pool,
        user,
        "UPDATE users SET status = status WHERE id = $1",
        0,
    )
    .await;
    bumps(
        pool,
        user,
        "INSERT INTO user_webauthn_credentials (user_id, credential_id, credential, label, purpose) \
         VALUES ($1, decode('02', 'hex'), '{}', 'passkey', 'passkey')",
        0,
    )
    .await;
    bumps(
        pool,
        user,
        "UPDATE user_webauthn_credentials SET label = 'renamed', last_used_at = now() \
         WHERE user_id = $1",
        0,
    )
    .await;
    bumps(
        pool,
        user,
        "DELETE FROM user_webauthn_credentials WHERE user_id = $1",
        0,
    )
    .await;
}

/// The privacy service deletes in batches; a statement touching many rows of one account bumps
/// it once, not once per row.
#[tokio::test]
async fn a_batch_of_grants_bumps_once_per_account() {
    let db = TestDb::spawn().await;
    let user = db
        .seed_user(
            "batch",
            &[Permission::ProvidersRead, Permission::ProvidersWrite],
            AccountStatus::Active,
        )
        .await;
    bumps(
        &db.pool,
        user,
        "DELETE FROM user_permissions WHERE user_id = $1",
        1,
    )
    .await;
}

/// Deleting an account ends its sessions and makes every token it holds stale for good, even
/// though the cascade into its grants and factors bumps it on the way.
#[tokio::test]
async fn deleting_an_account_tombstones_its_epoch() {
    let db = TestDb::spawn().await;
    let user = db
        .seed_user("gone", &[Permission::ProvidersRead], AccountStatus::Active)
        .await;
    run(
        &db.pool,
        "INSERT INTO user_totp (user_id, secret, label, confirmed_at) VALUES ($1, decode('00', 'hex'), 'app', now())",
        user,
    )
    .await;
    run(&db.pool, "DELETE FROM users WHERE id = $1", user).await;
    assert_eq!(epoch(&db.pool, user).await, i64::MAX);
}
