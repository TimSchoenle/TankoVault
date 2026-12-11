//! GDPR portability (Art. 20) and erasure (Art. 17), verified from the live schema: tables
//! referencing `user_id`/`actor_id` are enumerated at runtime, so a migration that misses
//! export or erasure fails the build instead of silently leaking or retaining data.
//!
//! Gated behind the `integration` feature (requires Docker).
#![cfg(feature = "integration")]

use std::collections::BTreeSet;

use tankovault_db::repo::{privacy, users};
use tankovault_domain::{AccountStatus, Permission, ProcessingPurpose, UserId};
use tankovault_test_support::{SEED_PASSWORD_HASH, TestDb};

/// Tables whose rows are about the subject, keyed by their export-document key.
/// [`the_export_has_a_key_for_every_declared_table`] checks the SQL agrees.
const EXPORTED: &[(&str, &str)] = &[
    ("users", "profile"),
    ("refresh_tokens", "sessions"),
    // Passkeys and second-factor security keys share a table; the export keeps them in one key
    // with their `purpose`, so the document says what the schema says.
    ("user_webauthn_credentials", "webauthn_credentials"),
    // Metadata only: the shared secret is withheld. See the key's comment in `privacy.rs`.
    ("user_totp", "two_factor"),
    // Which codes remain and when they were spent; never the hashes.
    ("user_recovery_codes", "recovery_codes"),
    ("watchlist_entries", "watchlist"),
    ("read_progress", "read_progress"),
    // Imported watchlist entries whose series is not crawled yet: watchlist rows in waiting.
    ("watchlist_import_pending", "watchlist_import_pending"),
    ("notifications", "notifications"),
    ("external_accounts", "linked_accounts"),
    ("sync_remote_entries", "sync_remote_entries"),
    ("series_sync_overrides", "sync_overrides"),
    ("sync_conflicts", "sync_conflicts"),
    ("sync_history", "sync_history"),
    // The operator-facing journal of what the sync engine decided *about this subject*: their
    // reading progress before and after every write, the values it compared against, and the
    // remote entries it matched them to. `sync_history` is the same events as the subject sees
    // them; this is the same events with the reasoning attached, and Art. 15(1)(h) asks about
    // exactly the reasoning.
    ("sync_decisions", "sync_decisions"),
    ("audit_log", "audit_entries"),
    ("user_permissions", "permissions"),
    ("gdpr_requests", "privacy_requests"),
    // The recommendation profile. Derived from the watchlist, but disclosed on its own because
    // it is a *profile* in the GDPR sense, an inference about the subject instead of a copy of
    // what they entered, and Art. 15(1)(h) asks about exactly that.
    ("user_series_affinity", "recommendation_affinity"),
    ("user_taste_profile", "recommendation_profile"),
    ("recommendation_feedback", "recommendation_feedback"),
    // What the subject was shown, not merely what could be inferred about them. It is a
    // regenerating cache, which argues for leaving it out of an *export*, but not out of a
    // subject access request, where "which recommendations did this system put in front of me"
    // is the question being asked.
    ("user_recommendations", "recommendation_shelf"),
    // The reader's global source order: which providers they prefer a series to open on, in
    // what sequence. A preference they entered, not an inference; the export resolves each row
    // to its provider slug, so it names *sites*, not uuids. The per-series half is a column on
    // `watchlist_entries`, exported with those rows.
    ("user_provider_priority", "source_preferences"),
    // Which providers the subject said they pay for early access to. Exported because it is a
    // statement about their spending that they entered themselves, and the only thing that makes
    // paywalled chapters count towards their unread totals; a subject asking what we hold is
    // entitled to both facts.
    ("user_provider_early_access", "early_access_sources"),
];

/// Tables referencing a subject that are deliberately not exported, with the reason.
const NOT_EXPORTED: &[(&str, &str)] = &[
    (
        "password_reset_tokens",
        "live credential material — a valid reset token in an emailed export is an account \
         takeover, and the subject learns nothing from it",
    ),
    (
        "email_verification_tokens",
        "live credential material, same reasoning as password_reset_tokens",
    ),
    (
        "webauthn_ceremonies",
        "an in-flight challenge, deleted on use and expired within minutes — and the state it \
         holds is the value the authenticator's response is verified against, which is the one \
         thing that must never travel to the client (see 0022_passkeys.up.sql)",
    ),
    (
        "mfa_challenges",
        "a half-finished sign-in, deleted on use and expired within minutes. Its `token_hash` \
         is the digest of a live bearer handle, and the row exists only between the password \
         leg and the second-factor leg of one sign-in",
    ),
    (
        "oauth_link_states",
        "an in-flight OAuth link, deleted on use and expired within minutes. Its `token_hash` is \
         the digest of a live bearer handle that exists only between the consent redirect and \
         its callback",
    ),
    (
        "step_up_grants",
        "live credential material — a grant is what a sensitive action is authorised by, so one \
         reaching an emailed export is an elevation handed to whoever reads the mailbox. The \
         subject learns nothing from it that `audit_log` does not already say",
    ),
    (
        "auth_throttle",
        "a security counter, not a record about the person: how many recent guesses failed \
         against the account. Each failure already writes the subject's own `audit_log` row, \
         which is exported, and a success clears the counter",
    ),
    (
        "notification_dedup",
        "an idempotency guard, not a record about the person: every (series, chapter) in it is \
         already visible in `notifications`, which is exported",
    ),
    (
        "merge_decisions",
        "a record about the *catalogue* — which two series the sweep judged the same work, and \
         why. The subject appears only as the operator who triggered, reverted or flagged a \
         decision, and each of those is a privileged action that already writes the subject's \
         own `audit_log` row, which is exported",
    ),
    (
        "match_constraints",
        "a record about the *catalogue* — two sources an operator judged different works. The \
         subject appears only as the operator who made that judgement, which also resolves a \
         merge candidate and writes the subject's own `audit_log` row, which is exported",
    ),
    (
        "match_labels",
        "a record about the *catalogue* — whether two series are one work, kept to measure the \
         matcher. The subject appears only as the operator who judged it, an action that also \
         resolves a merge candidate and writes the subject's own `audit_log` row, which is exported",
    ),
    (
        "repair_runs",
        "a record about the *catalogue* repair campaign — which run split which series and how its \
         sample audit scored. The subject appears only as the operator who audited it",
    ),
    (
        "watchlist_unread",
        "derived figures, recomputed from `watchlist_entries`, `read_progress` and the catalogue, \
         all of which the export already carries; it holds nothing the subject gave or did",
    ),
];

/// Every `(table, column)` in the live schema that names a user: `user_id` or `actor_id`.
///
/// The column travels with the table instead of being re-derived from its name. A heuristic
/// assuming `user_id` for everything but `audit_log` fails on any *other* table naming its column
/// `actor_id`, and if that table also held a `user_id` it would silently check the wrong one.
async fn columns_referencing_a_user(db: &TestDb) -> BTreeSet<(String, String)> {
    let rows: Vec<(String, String)> = sqlx::query_as(
        "SELECT table_name::text, column_name::text FROM information_schema.columns \
         WHERE table_schema = 'public' AND column_name IN ('user_id', 'actor_id')",
    )
    .fetch_all(&db.pool)
    .await
    .expect("read the live schema");

    let mut columns: BTreeSet<(String, String)> = rows.into_iter().collect();
    // `users` itself holds no `user_id`; it is the subject.
    columns.insert(("users".to_owned(), "id".to_owned()));
    columns
}

/// The tables of [`columns_referencing_a_user`], for the checks that ask only "which tables".
async fn tables_referencing_a_user(db: &TestDb) -> BTreeSet<String> {
    columns_referencing_a_user(db)
        .await
        .into_iter()
        .map(|(table, _)| table)
        .collect()
}

/// A session in each store: the legacy `refresh_tokens` row the migration left behind, and one
/// in the session system's tables holding a refresh token whose digest is `token_hash`.
async fn seed_sessions(db: &TestDb, subject: UserId, token_hash: &str) {
    sqlx::query(
        "INSERT INTO refresh_tokens (id, user_id, family_id, token_hash, expires_at) \
         VALUES (gen_random_uuid(), $1, gen_random_uuid(), $2 || '-legacy', now() + interval '1 day')",
    )
    .bind(subject.as_uuid())
    .bind(token_hash)
    .execute(&db.pool)
    .await
    .expect("seed a legacy session");
    sqlx::query(
        "WITH s AS ( \
             INSERT INTO tessera.sessions \
                 (id, subject, jkt, created_at, absolute_expires_at, last_refreshed_at) \
             VALUES (gen_random_uuid(), $1::uuid::text, 'test-jkt', now(), now() + interval '90 days', now()) \
             RETURNING id \
         ) \
         INSERT INTO tessera.refresh_tokens (id, session_id, token_hash, expires_at) \
         SELECT gen_random_uuid(), id, $2, now() + interval '1 day' FROM s",
    )
    .bind(subject.as_uuid())
    .bind(token_hash)
    .execute(&db.pool)
    .await
    .expect("seed a session");
}

async fn seed_subject(db: &TestDb, name: &str) -> UserId {
    db.seed_user(name, &[Permission::AuditRead], AccountStatus::Active)
        .await
}

#[tokio::test]
async fn every_table_that_references_a_subject_is_either_exported_or_documented_as_excluded() {
    // Fails until a new table is exported or listed in NOT_EXPORTED with a reason.
    let db = TestDb::spawn().await;
    let in_schema = tables_referencing_a_user(&db).await;

    let accounted: BTreeSet<String> = EXPORTED
        .iter()
        .map(|(table, _)| (*table).to_owned())
        .chain(NOT_EXPORTED.iter().map(|(table, _)| (*table).to_owned()))
        .collect();

    let unaccounted: Vec<&String> = in_schema.difference(&accounted).collect();
    assert!(
        unaccounted.is_empty(),
        "these tables reference a subject but are neither exported nor listed as deliberately \
         excluded: {unaccounted:?}"
    );

    let stale: Vec<&String> = accounted.difference(&in_schema).collect();
    assert!(
        stale.is_empty(),
        "these tables are declared here but no longer exist in the schema: {stale:?}"
    );
}

#[tokio::test]
async fn the_export_has_a_key_for_every_declared_table() {
    // The declaration is only meaningful if the SQL actually produces these keys.
    let db = TestDb::spawn().await;
    let subject = seed_subject(&db, "portability").await;

    let export = privacy::export_user_data(&db.pool, subject)
        .await
        .expect("export the subject");
    let document = export.as_object().expect("the export is a JSON object");

    for (table, key) in EXPORTED {
        assert!(
            document.contains_key(*key),
            "the export has no {key:?} key, so nothing from {table:?} can reach the subject"
        );
    }
    assert!(
        document.contains_key("exported_at"),
        "the export must say when it was taken"
    );
}

#[tokio::test]
async fn a_subject_with_no_activity_exports_empty_arrays_not_nulls() {
    // A `null` where an array was promised breaks a consumer, for the least-active accounts.
    let db = TestDb::spawn().await;
    let subject = seed_subject(&db, "quiet").await;

    let export = privacy::export_user_data(&db.pool, subject)
        .await
        .expect("export the subject");

    for (table, key) in EXPORTED {
        if *key == "profile" {
            continue; // a single object, not a collection
        }
        let value = &export[*key];
        assert!(
            value.is_array(),
            "{key:?} (from {table:?}) must be an array even when empty, got {value}"
        );
    }
    assert!(
        export["profile"].is_object(),
        "the profile must be present for an existing subject"
    );
}

#[tokio::test]
async fn the_export_carries_no_credential_material() {
    // Redaction is asserted on the rendered document, not the SQL: a forgotten
    // `- 'password_hash'` would leak an Argon2 cracking target in an emailed export.
    let db = TestDb::spawn().await;
    let subject = seed_subject(&db, "credentialed").await;

    // A live session in each store, so `sessions` and `sign_in_sessions` are non-empty and their
    // redaction is actually exercised.
    seed_sessions(&db, subject, "a-recognisable-session-token-hash").await;

    // A second factor, so its redaction is exercised too. The TOTP secret is the worst thing in
    // this schema to leak: it is symmetric, so a reader of the export can mint the subject's
    // codes, unlike `password_hash`, which is only a cracking target.
    users::mfa::begin_totp_enrolment(
        &db.pool,
        subject,
        b"a-recognisable-sealed-totp-secret",
        "credentialed",
    )
    .await
    .expect("seed a TOTP enrolment");
    let mut conn = db.pool.acquire().await.expect("a connection");
    users::mfa::replace_recovery_codes(
        &mut conn,
        subject,
        &["a-recognisable-recovery-code-hash".to_owned()],
    )
    .await
    .expect("seed a recovery code");
    drop(conn);

    let export = privacy::export_user_data(&db.pool, subject)
        .await
        .expect("export the subject");
    assert!(
        !export["sessions"]
            .as_array()
            .expect("sessions is an array")
            .is_empty(),
        "the session fixture did not land, so this test would pass vacuously"
    );
    assert!(
        !export["sign_in_sessions"]
            .as_array()
            .expect("sign_in_sessions is an array")
            .is_empty(),
        "a session started since the switch to the session system must be exported"
    );
    assert_eq!(
        export["sign_in_sessions"][0]["renewals"]
            .as_array()
            .map(Vec::len),
        Some(1),
        "a session's refresh history is exported with it, without the digests"
    );
    assert!(
        !export["two_factor"]
            .as_array()
            .expect("two_factor is an array")
            .is_empty(),
        "the TOTP fixture did not land, so its redaction would pass vacuously"
    );
    assert!(
        !export["recovery_codes"]
            .as_array()
            .expect("recovery_codes is an array")
            .is_empty(),
        "the recovery-code fixture did not land, so its redaction would pass vacuously"
    );

    let rendered = export.to_string();
    for secret in [
        "password_hash",
        "token_hash",
        "a-recognisable-session-token-hash",
        "access_token",
        "refresh_token",
        SEED_PASSWORD_HASH,
        "secret",
        "code_hash",
        "a-recognisable-recovery-code-hash",
    ] {
        assert!(
            !rendered.contains(secret),
            "the export leaked {secret:?}: {rendered}"
        );
    }
}

#[tokio::test]
async fn the_export_names_no_third_party_from_the_subjects_own_audit_trail() {
    // Whole `audit_log` rows would name other subjects (an edited account's username and email
    // in `detail`), which Art. 15(4) forbids.
    let db = TestDb::spawn().await;
    let operator = seed_subject(&db, "operator").await;
    let bystander = db.seed_user("bystander", &[], AccountStatus::Active).await;

    tankovault_db::repo::audit::record(
        &db.pool,
        &tankovault_db::repo::audit::AuditRecord {
            actor_id: Some(operator),
            action: "admin.user.update",
            target: Some(&bystander.as_uuid().to_string()),
            detail: &serde_json::json!({
                "username": "bystander",
                "email": "bystander@example.test"
            }),
            outcome: "success",
            client_ip: None,
            user_agent: None,
        },
    )
    .await
    .expect("record an administrative action taken on someone else");

    let export = privacy::export_user_data(&db.pool, operator)
        .await
        .expect("export the operator");
    let entries = export["audit_entries"]
        .as_array()
        .expect("audit_entries is an array");
    assert_eq!(
        entries.len(),
        1,
        "the operator's own action must still appear — the fix is a projection, not a removal"
    );
    assert_eq!(entries[0]["action"], "admin.user.update");

    let rendered = export.to_string();
    for third_party in [
        "bystander@example.test",
        &bystander.as_uuid().to_string(),
        "\"detail\"",
    ] {
        assert!(
            !rendered.contains(third_party),
            "the export named a third party ({third_party:?}): {rendered}"
        );
    }
}

#[tokio::test]
async fn erasing_a_subject_leaves_no_row_referencing_them_anywhere() {
    // Schema-driven: a later table with a `user_id` not `ON DELETE CASCADE` would otherwise
    // survive erasure silently.
    let db = TestDb::spawn().await;
    let subject = seed_subject(&db, "erasable").await;

    seed_sessions(&db, subject, "session-to-be-erased").await;
    users::insert_password_reset(
        &db.pool,
        subject,
        "reset-to-be-erased",
        time::OffsetDateTime::now_utc() + time::Duration::hours(1),
    )
    .await
    .expect("seed a reset token");
    tankovault_db::repo::gdpr::create(
        &db.pool,
        subject,
        tankovault_db::repo::gdpr::RequestKind::Erasure,
        Some("please erase me"),
    )
    .await
    .expect("seed a privacy request");
    tankovault_db::repo::audit::record(
        &db.pool,
        &tankovault_db::repo::audit::AuditRecord {
            actor_id: Some(subject),
            action: "auth.login",
            target: None,
            detail: &serde_json::json!({}),
            outcome: "success",
            client_ip: None,
            user_agent: None,
        },
    )
    .await
    .expect("seed an audit row");

    assert!(
        privacy::erase_user(&db.pool, subject)
            .await
            .expect("erase the subject"),
        "erasing an existing subject reports that it happened"
    );

    // The session system names the subject by text, so the scan below cannot see its rows.
    let sessions: i64 = sqlx::query_scalar(
        "SELECT (SELECT count(*) FROM tessera.sessions WHERE subject = $1::uuid::text) \
              + (SELECT count(*) FROM tessera.refresh_tokens WHERE token_hash = 'session-to-be-erased')",
    )
    .bind(subject.as_uuid())
    .fetch_one(&db.pool)
    .await
    .expect("count sessions");
    assert_eq!(sessions, 0, "the subject's sessions survived the erasure");

    // `ON DELETE SET NULL` by design: the accountability record survives, the identity link
    // does not.
    let pseudonymised = ["audit_log", "gdpr_requests"];

    for (table, column) in columns_referencing_a_user(&db).await {
        let sql = format!("SELECT count(*) FROM {table} WHERE {column} = $1");
        let remaining: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
            .bind(subject.as_uuid())
            .fetch_one(&db.pool)
            .await
            .unwrap_or_else(|e| panic!("count surviving rows in {table}: {e}"));
        assert_eq!(
            remaining, 0,
            "{table} still holds {remaining} row(s) referencing the erased subject"
        );
    }

    for table in pseudonymised {
        let sql = format!("SELECT count(*) FROM {table}");
        let total: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
            .fetch_one(&db.pool)
            .await
            .unwrap_or_else(|e| panic!("count rows in {table}: {e}"));
        assert!(
            total > 0,
            "{table} was deleted rather than pseudonymised; the accountability record is gone"
        );
    }
}

#[tokio::test]
async fn erasing_a_subject_that_is_already_gone_reports_that_it_was_not_there() {
    // Distinguishes "erased" from "already gone" without a racy prior existence check.
    let db = TestDb::spawn().await;
    let subject = seed_subject(&db, "twiceerased").await;

    assert!(privacy::erase_user(&db.pool, subject).await.expect("erase"));
    assert!(
        !privacy::erase_user(&db.pool, subject)
            .await
            .expect("erase again"),
        "a second erasure must report that there was nothing to erase"
    );
}

/// Pins an erasure blocked by its own bookkeeping: failing to read the requests to close must not
/// stop Art. 17, nor leave the transaction aborted.
#[tokio::test]
async fn an_unreadable_request_list_does_not_block_the_erasure() {
    let db = TestDb::spawn().await;
    let subject = db
        .seed_user("subject", &[], tankovault_domain::AccountStatus::Active)
        .await;
    let request = tankovault_db::repo::gdpr::create(
        &db.pool,
        subject,
        tankovault_db::repo::gdpr::RequestKind::Erasure,
        None,
    )
    .await
    .expect("file")
    .id;
    db.execute("ALTER TABLE gdpr_requests RENAME COLUMN due_at TO due_at_gone")
        .await;
    let mut tx = db.pool.begin().await.expect("begin");
    tankovault_db::repo::gdpr::close_open_for_self_erasure(&mut tx, subject)
        .await
        .expect("best effort");
    assert!(
        privacy::erase_user(&mut *tx, subject)
            .await
            .expect("the transaction is still usable")
    );
    tx.commit().await.expect("commit");
    let status: String = sqlx::query_scalar("SELECT status::text FROM gdpr_requests WHERE id = $1")
        .bind(request)
        .fetch_one(&db.pool)
        .await
        .expect("read");
    assert_eq!(status, "completed", "unlinked, it could never be closed");
}

/// The bug this pins: the tabula cut-over dropped the engine's jobs while an account was frozen
/// mid-erasure, leaving it frozen for good with no job to finish or retry.
#[tokio::test]
async fn the_tabula_cut_over_waits_for_outstanding_erasures() {
    let db = TestDb::spawn().await;
    let subject = seed_subject(&db, "frozen").await;
    tankovault_db::MIGRATOR
        .undo(&db.pool, 84)
        .await
        .expect("revert the cut-over");
    sqlx::query("UPDATE users SET status = 'erasing' WHERE id = $1")
        .bind(subject.as_uuid())
        .execute(&db.pool)
        .await
        .expect("freeze the account");

    let refused = tankovault_db::MIGRATOR
        .run_to(85, &db.pool)
        .await
        .expect_err("the cut-over must refuse while an erasure is outstanding");
    assert!(refused.to_string().contains("mid-erasure"), "{refused}");

    sqlx::query("UPDATE users SET status = 'active' WHERE id = $1")
        .bind(subject.as_uuid())
        .execute(&db.pool)
        .await
        .expect("thaw the account");
    tankovault_db::MIGRATOR
        .run_to(85, &db.pool)
        .await
        .expect("the cut-over runs once no erasure is outstanding");
}

/// The bug this pins: restrictions crossed the cut-over only through a file an operator had to
/// export before migrating and import before starting the services; a missed step let processing
/// resume that the subject had stopped. 0085 now carries them over itself, and a carried-over row
/// counts as in force until it is imported.
#[tokio::test]
async fn the_tabula_cut_over_carries_restrictions_in_force() {
    let db = TestDb::spawn().await;
    let subject = seed_subject(&db, "restricted").await;
    tankovault_db::MIGRATOR
        .undo(&db.pool, 84)
        .await
        .expect("revert the cut-over");
    sqlx::raw_sql(
        "CREATE SCHEMA dsr; \
         CREATE TABLE dsr.processing_restrictions ( \
           id BIGSERIAL PRIMARY KEY, subject_ref TEXT NOT NULL, purpose TEXT NOT NULL, \
           basis TEXT NOT NULL, since TIMESTAMPTZ NOT NULL, lift_due_at TIMESTAMPTZ, \
           lift_note TEXT, external_ref TEXT, lifted_at TIMESTAMPTZ)",
    )
    .execute(&db.pool)
    .await
    .expect("the old engine's table");
    sqlx::query(
        "INSERT INTO dsr.processing_restrictions (subject_ref, purpose, basis, since, lifted_at) \
         VALUES ($1, 'notify.push', 'objection', now(), NULL), \
                ($1, 'notify.in_app', 'restriction', now(), now())",
    )
    .bind(subject.as_uuid().to_string())
    .execute(&db.pool)
    .await
    .expect("one restriction in force, one lifted");

    tankovault_db::MIGRATOR
        .run_to(85, &db.pool)
        .await
        .expect("the cut-over");
    let carried: Vec<String> =
        sqlx::query_scalar("SELECT purpose FROM privacy_restriction_carryover")
            .fetch_all(&db.pool)
            .await
            .expect("carried over");
    assert_eq!(carried, ["notify.push"], "only the one in force crosses");
    assert!(
        privacy::restrictions::is_restricted(&db.pool, subject, ProcessingPurpose::NotifyPush)
            .await
            .expect("is restricted"),
        "a carried-over restriction is in force before it is imported"
    );
    assert!(
        !privacy::restrictions::is_restricted(&db.pool, subject, ProcessingPurpose::NotifyInApp)
            .await
            .expect("is restricted"),
    );
}
