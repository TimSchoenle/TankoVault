//! The privacy service's database role, `tankovault_privacy`: its grants match what the section
//! registry needs, and an export, an erasure and a finalize run as it.
//!
//! Gated behind the `integration` feature (requires Docker).
#![cfg(feature = "integration")]

use std::collections::BTreeSet;
use std::num::NonZeroU64;
use std::time::Duration;

use dsr_core::{ExportPolicy, Partition, RowSink, SectionError, SubjectRef};
use sqlx::PgPool;
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use tankovault_db::repo::privacy::erasure::{self, EraseOptions, Origin};
use tankovault_db::repo::privacy::sections::{self, EraseSettings, SectionSettings};
use tankovault_test_support::{TestDb, privacy_fixture};
use time::OffsetDateTime;

const ROLE: &str = "tankovault_privacy";
const PASSWORD: &str = "role-test-password";

/// Creates the role (cluster-wide, so once for every test database) and grants it here.
async fn granted(db: &TestDb) {
    db.execute(
        "DO $$ BEGIN \
           IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'tankovault_privacy') THEN \
             CREATE ROLE tankovault_privacy LOGIN PASSWORD 'role-test-password'; \
           END IF; \
         EXCEPTION WHEN duplicate_object THEN NULL; END $$",
    )
    .await;
    let granted: bool = sqlx::query_scalar("SELECT tankovault_grant_privacy_role()")
        .fetch_one(&db.pool)
        .await
        .expect("grant");
    assert!(granted, "the function did not see the role");
}

/// A pool on the test database, signed in as the role.
async fn as_role(db: &TestDb) -> PgPool {
    let options: PgConnectOptions = (*db.pool.connect_options())
        .clone()
        .username(ROLE)
        .password(PASSWORD);
    PgPoolOptions::new()
        .max_connections(4)
        .connect_with(options)
        .await
        .expect("connect as the privacy role")
}

/// Pins the grants to the code: a section that reads or erases a table the role cannot reach
/// fails here instead of in production, and a grant no section needs is reported as surplus.
#[tokio::test]
async fn the_role_holds_exactly_the_grants_the_sections_need() {
    let db = TestDb::spawn().await;
    granted(&db).await;
    let held: BTreeSet<(String, String)> = sqlx::query_as(
        "SELECT table_name::text, privilege_type::text \
           FROM information_schema.role_table_grants \
          WHERE grantee = $1 AND table_schema = 'public'",
    )
    .bind(ROLE)
    .fetch_all(&db.pool)
    .await
    .expect("read grants")
    .into_iter()
    .collect();
    let wanted: BTreeSet<(String, String)> = sections::role_grants()
        .into_iter()
        .map(|(table, privilege)| (table.to_owned(), privilege.as_sql().to_owned()))
        .collect();
    let missing: Vec<_> = wanted.difference(&held).collect();
    let surplus: Vec<_> = held.difference(&wanted).collect();
    assert!(
        missing.is_empty(),
        "grants the sections need but the role lacks: {missing:?}"
    );
    assert!(
        surplus.is_empty(),
        "grants the role holds that no section needs: {surplus:?}"
    );

    // Everything in the engine's schema.
    let dsr_tables: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM information_schema.tables \
          WHERE table_schema = 'dsr' AND table_type = 'BASE TABLE'",
    )
    .fetch_one(&db.pool)
    .await
    .expect("count dsr tables");
    // By oid, so no table name is resolved outside `dsr`.
    let dsr_full: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace \
          WHERE n.nspname = 'dsr' AND c.relkind = 'r' \
            AND has_table_privilege($1, c.oid, 'SELECT, INSERT, UPDATE, DELETE')",
    )
    .bind(ROLE)
    .fetch_one(&db.pool)
    .await
    .expect("count dsr grants");
    assert!(dsr_tables > 0);
    assert_eq!(
        dsr_full, dsr_tables,
        "a dsr table the role cannot fully use"
    );
}

struct Discard(usize);

#[async_trait::async_trait]
impl RowSink for Discard {
    async fn push(&mut self, _row: serde_json::Value) -> Result<(), SectionError> {
        self.0 += 1;
        Ok(())
    }
}

/// Pins sufficiency, not just equality: every section's export and erasure, and the finalize's
/// statements, run as the role over the shared privacy fixture without a permission error.
#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "one subject's export, erasure and finalize, in the order the service runs them"
)]
async fn an_export_an_erasure_and_a_finalize_run_as_the_role() {
    let db = TestDb::spawn().await;
    granted(&db).await;
    let fixture = privacy_fixture::seed(&db).await;
    // Frozen, as the API's freeze leaves it: the profile scrub touches only an account in
    // erasure.
    sqlx::query("UPDATE users SET status = 'erasing' WHERE id = $1")
        .bind(fixture.subject.as_uuid())
        .execute(&db.pool)
        .await
        .expect("freeze");
    let role = as_role(&db).await;
    let subject = SubjectRef::new(fixture.subject.as_uuid().to_string()).expect("subject");

    let registry = sections::registry(
        &role,
        SectionSettings {
            part_rows: NonZeroU64::new(2).expect("non-zero"),
            part_bytes: NonZeroU64::MAX,
        },
    )
    .expect("registry");
    let mut rows = 0;
    for section in registry.iter() {
        if section.export_policy() != ExportPolicy::Exported {
            continue;
        }
        for partition in section
            .plan(&subject, OffsetDateTime::now_utc())
            .await
            .unwrap_or_else(|e| panic!("plan {}: {e}", section.name()))
        {
            let mut sink = Discard(0);
            section
                .extract(&subject, &partition, &mut sink)
                .await
                .unwrap_or_else(|e| panic!("extract {}: {e}", section.name()));
            rows += sink.0;
        }
    }
    assert!(rows > 0, "the fixture exported nothing");

    let settings = EraseSettings {
        batch_rows: NonZeroU64::new(50).expect("non-zero"),
        lock_timeout: Duration::from_secs(2),
    };
    let mut erasers = sections::erasers(&role, settings);
    erasers.push(
        sections::table_eraser(&role, settings, sections::LINKED_ACCOUNTS)
            .expect("the linked accounts eraser"),
    );
    let batch = Partition {
        bounds: serde_json::Value::Null,
        cost: 1,
    };
    for eraser in &erasers {
        while eraser
            .erase(&subject, &batch)
            .await
            .unwrap_or_else(|e| panic!("erase {}: {e}", eraser.name()))
            > 0
        {}
        assert!(
            eraser
                .verify_erased(&subject)
                .await
                .unwrap_or_else(|e| panic!("verify {}: {e}", eraser.name())),
            "{} left rows",
            eraser.name()
        );
    }

    let mut tx = role.begin().await.expect("begin as the role");
    let options = EraseOptions {
        origin: Origin::Administrator,
        actor: None,
        request: None,
        administrator: false,
    };
    assert_eq!(
        erasure::lock_for_finalize(&mut tx, fixture.subject, &options)
            .await
            .expect("lock"),
        None
    );
    erasure::resolve_requests(&mut tx, fixture.subject, None, None)
        .await
        .expect("close requests");
    erasure::insert_ledger(&mut *tx, &"a".repeat(64), OffsetDateTime::now_utc())
        .await
        .expect("ledger");
    tankovault_db::repo::audit::record(
        &mut *tx,
        &tankovault_db::repo::audit::AuditRecord {
            actor_id: None,
            action: "privacy.erasure.finalized",
            target: None,
            detail: &serde_json::json!({}),
            outcome: "success",
            client_ip: None,
            user_agent: None,
        },
    )
    .await
    .expect("audit");
    tankovault_db::repo::tracking::notification_insert_once(
        &mut *tx,
        fixture.other,
        "privacy_export_ready",
        "role-test",
        &serde_json::json!({}),
    )
    .await
    .expect("notification");
    assert!(
        erasure::delete_account(&mut tx, fixture.subject)
            .await
            .expect("delete the account")
    );
    tx.commit().await.expect("commit as the role");

    erasure::ledger(&role).await.expect("read the ledger");
    erasure::sweep_ledger(&role, OffsetDateTime::now_utc() - time::Duration::days(1))
        .await
        .expect("sweep the ledger");
}
