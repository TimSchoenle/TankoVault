//! The DSR export sections produce, per section, exactly the records of the former single-statement
//! export, read back from part files in a filesystem blob store.
//!
//! The former statement is kept verbatim in the shared fixture as the oracle: `export_user_data` now assembles
//! its document from the same sections, so comparing against it would prove nothing.
//!
//! Gated behind the `integration` feature (requires Docker).
#![cfg(feature = "integration")]

use std::collections::{BTreeMap, BTreeSet};
use std::num::NonZeroU64;

use async_trait::async_trait;
use bytes::Bytes;
use futures::{StreamExt as _, TryStreamExt as _};
use serde_json::Value;
use sqlx::PgPool;
use tabula_blob::FsBlobStore;
use tabula_core::{
    BlobKey, BlobStore as _, ExportPolicy, ExtractContext, JobId, PlanContext, RowSink,
    SectionError, SubjectRef,
};
use tankovault_db::repo::privacy::sections::{self, SectionSettings};
use tankovault_domain::UserId;
use tankovault_test_support::TestDb;
use tankovault_test_support::privacy_fixture::{FORMER_EXPORT, ROWS, normalise, seed};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

/// Column names whose values are credential material, as they would appear as a JSON key.
const CREDENTIAL_KEYS: &[&str] = &[
    "password_hash",
    "token_hash",
    "credential",
    "credential_id",
    "secret",
    "last_step",
    "code_hash",
    "access_token",
    "refresh_token",
];

/// Sections added after the former export, so the oracle has no key for them. Each is held to
/// the same part checks below (no other user's id, no credential column, no seeded secret), and
/// to having nothing for a subject the fixture gave none of; the oracle itself is never edited.
const SINCE_FORMER: &[&str] = &["processing_restrictions", "sign_in_sessions"];

/// Collects a partition's rows as NDJSON, the format the engine writes parts in.
#[derive(Default)]
struct Ndjson(Vec<u8>);

#[async_trait]
impl RowSink for Ndjson {
    async fn push(&mut self, row: Value) -> Result<(), SectionError> {
        serde_json::to_writer(&mut self.0, &row)
            .map_err(|e| SectionError::permanent(e.to_string()))?;
        self.0.push(b'\n');
        Ok(())
    }
}

/// Every exported section's parts, written to and read back from a filesystem blob store, as
/// `(section, part texts)`.
async fn export_parts(
    pool: &PgPool,
    subject: UserId,
    settings: SectionSettings,
) -> BTreeMap<String, Vec<String>> {
    let root = std::env::temp_dir().join(format!("tv-parity-{}", Uuid::now_v7()));
    let blobs = FsBlobStore::new(&root).expect("open the blob store");
    let registry = sections::registry(pool, settings).expect("registry builds");
    let subject_ref = SubjectRef::new(subject.as_uuid().to_string()).expect("subject ref");
    let as_of = time::OffsetDateTime::now_utc();

    let mut out = BTreeMap::new();
    for section in registry.iter() {
        if section.export_policy() != ExportPolicy::Exported {
            continue;
        }
        let mut parts = Vec::new();
        let (job, cancel) = (JobId::new(), CancellationToken::new());
        let partitions = section
            .plan(&PlanContext::new(&subject_ref, as_of, job, cancel.clone()))
            .await
            .expect("plan");
        for (seq, partition) in partitions.iter().enumerate() {
            let mut sink = Ndjson::default();
            section
                .extract(
                    &ExtractContext::new(&subject_ref, partition, as_of, job, 1, cancel.clone()),
                    &mut sink,
                )
                .await
                .expect("extract");
            let key = BlobKey::new(format!(
                "jobs/parity/sections/{}/part-{seq:05}.ndjson",
                section.name()
            ))
            .expect("blob key");
            let body = futures::stream::once(async move { Ok(Bytes::from(sink.0)) }).boxed();
            blobs.put_stream(&key, body).await.expect("write a part");
            let read: Vec<Bytes> = blobs
                .get_stream(&key)
                .await
                .expect("open a part")
                .try_collect()
                .await
                .expect("read a part");
            parts.push(String::from_utf8(read.concat()).expect("a part is UTF-8"));
        }
        out.insert(section.name().to_owned(), parts);
    }
    let _ = std::fs::remove_dir_all(&root);
    out
}

async fn assert_parity(part_rows: u64) {
    let db = TestDb::spawn().await;
    let fixture = seed(&db).await;
    let former: Value = sqlx::query_scalar(FORMER_EXPORT)
        .bind(fixture.subject.as_uuid())
        .fetch_one(&db.pool)
        .await
        .expect("run the former export");
    let former = former.as_object().expect("the former export is an object");

    let settings = SectionSettings {
        part_rows: NonZeroU64::new(part_rows).expect("non-zero"),
        part_bytes: NonZeroU64::MAX,
    };
    let parts = export_parts(&db.pool, fixture.subject, settings).await;

    let expected_sections: BTreeSet<&String> = former.keys().collect();
    let actual_sections: BTreeSet<&String> = parts
        .keys()
        .filter(|name| !SINCE_FORMER.contains(&name.as_str()))
        .collect();
    assert_eq!(
        actual_sections, expected_sections,
        "section names differ from the former keys"
    );
    for name in SINCE_FORMER {
        assert!(
            parts.contains_key(*name),
            "{name} is listed as added since the former export but is not a section"
        );
        assert!(
            !former.contains_key(*name),
            "{name} is in the former export, so it is not new"
        );
    }

    let other = fixture.other.as_uuid().to_string();
    for (name, texts) in &parts {
        let records: Vec<String> = texts
            .iter()
            .flat_map(|t| t.lines())
            .map(|line| normalise(&serde_json::from_str(line).expect("a part line is JSON")))
            .collect();
        // A section the oracle predates expects nothing: the fixture seeds none of its rows.
        let expected: Vec<String> = match former.get(name).unwrap_or(&Value::Null) {
            Value::Array(items) => items.iter().map(normalise).collect(),
            Value::Null => Vec::new(),
            single => vec![normalise(single)],
        };
        let (mut got, mut want) = (records.clone(), expected);
        got.sort();
        want.sort();
        assert_eq!(
            got, want,
            "section {name}: records differ from the former export"
        );
        assert_eq!(
            records.iter().collect::<BTreeSet<_>>().len(),
            records.len(),
            "section {name}: a record appears twice"
        );

        for text in texts {
            assert!(
                !text.contains(&other),
                "section {name}: the other user's id is in a part"
            );
            for column in CREDENTIAL_KEYS {
                assert!(
                    !text.contains(&format!("\"{column}\":")),
                    "section {name}: a part carries the credential column {column}"
                );
            }
            for secret in &fixture.secrets {
                assert!(
                    !text.contains(secret),
                    "section {name}: a part carries a seeded secret"
                );
            }
        }
    }
    assert!(
        parts.values().any(|p| !p.is_empty()),
        "the fixture produced no parts at all"
    );
}

/// Adds a read-progress row for `user` on a new series with the given id.
async fn add_read_progress(pool: &PgPool, user: UserId, series: Uuid) {
    sqlx::query("INSERT INTO series (id, canonical_title, normalized_title) VALUES ($1, $2, $2)")
        .bind(series)
        .bind(format!("late series {series}"))
        .execute(pool)
        .await
        .expect("add a series");
    sqlx::query(
        "INSERT INTO read_progress (user_id, series_id, last_read_whole_number) VALUES ($1, $2, 1)",
    )
    .bind(user.as_uuid())
    .bind(series)
    .execute(pool)
    .await
    .expect("add read progress");
}

/// Pins the read contract: planning fixes a part's key range, not its rows. A row added after
/// planning is read when its key falls inside the range and never when it falls past the last one;
/// the API's `as_of` used to claim a cutoff that excluded both.
#[tokio::test]
async fn a_row_added_after_planning_is_read_only_inside_the_planned_range() {
    let db = TestDb::spawn().await;
    let fixture = seed(&db).await;
    let settings = SectionSettings {
        part_rows: NonZeroU64::new(10_000).expect("non-zero"),
        part_bytes: NonZeroU64::MAX,
    };
    let registry = sections::registry(&db.pool, settings).expect("registry builds");
    let section = registry
        .iter()
        .find(|s| s.name() == "read_progress")
        .expect("the section exists");
    let subject = SubjectRef::new(fixture.subject.as_uuid().to_string()).expect("subject ref");
    let (as_of, job, cancel) = (
        time::OffsetDateTime::now_utc(),
        JobId::new(),
        CancellationToken::new(),
    );
    let partitions = section
        .plan(&PlanContext::new(&subject, as_of, job, cancel.clone()))
        .await
        .expect("plan");

    let (inside, past) = (Uuid::from_u128(1), Uuid::max());
    add_read_progress(&db.pool, fixture.subject, inside).await;
    add_read_progress(&db.pool, fixture.subject, past).await;

    let mut sink = Ndjson::default();
    for partition in &partitions {
        section
            .extract(
                &ExtractContext::new(&subject, partition, as_of, job, 1, cancel.clone()),
                &mut sink,
            )
            .await
            .expect("extract");
    }
    let text = String::from_utf8(sink.0).expect("a part is UTF-8");
    assert_eq!(text.lines().count(), ROWS + 1);
    assert!(text.contains(&inside.to_string()));
    assert!(!text.contains(&past.to_string()));
}

#[tokio::test]
async fn sections_match_the_former_export_record_for_record() {
    assert_parity(10_000).await;
}

/// Pins the partition boundary: with one row per part every paged section is split at each key,
/// and a row on a boundary must land in exactly one part, neither lost nor read twice. The seeded
/// rows share their timestamps, so the primary-key tie-breaker is what keeps them apart.
#[tokio::test]
async fn one_row_per_part_loses_and_duplicates_nothing_at_a_boundary() {
    assert_parity(1).await;
}
