//! Every column that points at a user is claimed by an export section, or allowlisted with a
//! reason.
//!
//! Exists so that a new user-owned table cannot be left out of the export silently: the columns
//! are read from the live schema, so a migration adding one fails here, naming the table and
//! column, until a section in `repo::privacy::sections` claims it with both an export and an
//! erase policy.
//!
//! Gated behind the `integration` feature (requires Docker).
#![cfg(feature = "integration")]

use std::collections::BTreeSet;
use std::num::NonZeroU64;

use tankovault_db::repo::privacy::sections::{self, SectionSettings};
use tankovault_test_support::TestDb;

/// Columns that reference a user but record which *operator* acted on a shared record. They are
/// not personal data of the subject the row is about; the operator's own actions are in their
/// `audit_entries`.
const ALLOWLIST: &[(&str, &str, &str)] = &[
    (
        "catalogue_purge_state",
        "started_by",
        "operator who started a catalogue purge",
    ),
    (
        "feature_flag_overrides",
        "updated_by",
        "operator who last changed a feature flag",
    ),
    (
        "gdpr_requests",
        "claimed_by",
        "operator working another subject's request",
    ),
    (
        "gdpr_requests",
        "resolved_by",
        "operator who resolved another subject's request",
    ),
    (
        "match_labels",
        "actor_id",
        "operator whose queue decision labelled a catalogue pair",
    ),
    (
        "match_constraints",
        "actor_id",
        "operator whose judgement created a catalogue cannot-link",
    ),
    (
        "merge_candidates",
        "resolved_by",
        "operator who resolved a catalogue merge candidate",
    ),
    (
        "merge_decisions",
        "actor_id",
        "operator who decided a catalogue merge",
    ),
    (
        "merge_decisions",
        "flagged_by",
        "operator who flagged a catalogue merge",
    ),
    (
        "merge_decisions",
        "reverted_by",
        "operator who reverted a catalogue merge",
    ),
    (
        "repair_runs",
        "actor_id",
        "operator who started a catalogue repair run",
    ),
    (
        "series_merges",
        "merged_by",
        "operator who merged two series",
    ),
    (
        "sync_decisions",
        "flagged_by",
        "operator who flagged another subject's sync decision",
    ),
    (
        "sync_decisions",
        "reverted_by",
        "operator who reverted another subject's sync decision",
    ),
    (
        "sync_match_blocks",
        "created_by",
        "operator who blocked a sync match",
    ),
    (
        "tunable_overrides",
        "updated_by",
        "operator who last changed a tunable",
    ),
    (
        "user_permissions",
        "granted_by",
        "operator who granted another user a permission",
    ),
];

fn settings() -> SectionSettings {
    SectionSettings {
        part_rows: NonZeroU64::MIN,
        part_bytes: NonZeroU64::MAX,
    }
}

#[tokio::test]
async fn every_user_reference_is_claimed_by_a_section_or_allowlisted() {
    let db = TestDb::spawn().await;
    let referencing: BTreeSet<(String, String)> = sqlx::query_as(
        "SELECT kcu.table_name::text, kcu.column_name::text \
           FROM information_schema.referential_constraints rc \
           JOIN information_schema.key_column_usage kcu \
             ON kcu.constraint_name = rc.constraint_name \
            AND kcu.constraint_schema = rc.constraint_schema \
           JOIN information_schema.constraint_column_usage ccu \
             ON ccu.constraint_name = rc.unique_constraint_name \
            AND ccu.constraint_schema = rc.unique_constraint_schema \
          WHERE ccu.table_name = 'users' AND kcu.table_schema = 'public' \
         UNION \
         SELECT c.table_name::text, c.column_name::text \
           FROM information_schema.columns c \
           JOIN information_schema.tables t \
             ON t.table_schema = c.table_schema AND t.table_name = c.table_name \
          WHERE c.table_schema = 'public' AND c.data_type = 'uuid' \
            AND (c.column_name IN ('user_id', 'actor_id', 'owner_id') OR c.column_name LIKE '%\\_by')",
    )
    .fetch_all(&db.pool)
    .await
    .expect("read user references from information_schema")
    .into_iter()
    .collect();
    assert!(!referencing.is_empty(), "the schema query found nothing");

    let claimed: BTreeSet<(String, String)> = sections::claims()
        .into_iter()
        .map(|(t, c)| (t.to_owned(), c.to_owned()))
        .collect();
    let allowed: BTreeSet<(String, String)> = ALLOWLIST
        .iter()
        .map(|(t, c, _)| ((*t).to_owned(), (*c).to_owned()))
        .collect();

    let missing: Vec<String> = referencing
        .iter()
        .filter(|r| !claimed.contains(*r) && !allowed.contains(*r))
        .map(|(t, c)| format!("{t}.{c}"))
        .collect();
    assert!(
        missing.is_empty(),
        "user references no privacy section claims (add a section in \
         repo::privacy::sections, or an allowlist entry with a reason): {missing:?}"
    );

    let stale: Vec<String> = claimed
        .union(&allowed)
        .filter(|c| !referencing.contains(*c))
        .map(|(t, c)| format!("{t}.{c}"))
        .collect();
    assert!(
        stale.is_empty(),
        "claims or allowlist entries naming no column: {stale:?}"
    );
}

/// The registry carries an export and an erase policy for every section, which is what makes a
/// claim count as covered.
#[tokio::test]
async fn every_section_has_both_policies_and_a_description() {
    let db = TestDb::spawn().await;
    let registry = sections::registry(&db.pool, settings()).expect("registry builds");
    assert!(!registry.is_empty());
    for section in registry.iter() {
        let _ = section.export_policy();
        let _ = section.erase_policy();
        let info = section.describe();
        for field in [
            &info.purpose,
            &info.legal_basis,
            &info.retention,
            &info.recipients,
        ] {
            assert!(
                !field.is_empty(),
                "section {} has an empty description field",
                section.name()
            );
        }
    }
}
