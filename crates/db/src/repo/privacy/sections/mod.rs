//! The personal-data export as DSR engine sections, one per top-level key of
//! [`super::export_user_data`], plus policy-only sections for the user-owned tables it leaves out.
//!
//! Paged sections cut partitions at plan time from a key scan, so each partition's upper bound is
//! a concrete key fixed when the job is planned. Sections whose old sort key can change after a
//! row is written (`read_progress.updated_at`, `sync_remote_entries.fetched_at`, an affinity
//! score, a feedback timestamp) are paged by primary key instead: a moving sort key would let a
//! row cross a fixed boundary and be read twice or not at all.

mod erase;
mod queries;

use std::collections::BTreeSet;
use std::num::NonZeroU64;
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use dsr_core::{
    ErasePolicy, ExportPolicy, Partition, RegistryError, RowSink, Section, SectionEraser,
    SectionError, SectionInfo, SectionRegistry, SubjectRef,
};
use futures::TryStreamExt;
use serde_json::{Value as Json, json};
use sqlx::{PgConnection, PgPool};
use time::OffsetDateTime;
use uuid::Uuid;

use queries::{Paged, Whole};

/// Error message of a job that ended before archives were built.
///
/// Every part was verified and nothing packaged them. The privacy service resumes such a job when
/// it starts; until then the API reports one failed with exactly this message as "parts ready".
pub const ARCHIVE_PENDING: &str = "archive pending: parts are ready, packaging is not built yet";

/// Error message a job that waited for packaging ends with when its parts were deleted meanwhile.
pub const PARTS_EXPIRED: &str =
    "the extracted parts expired before the archive could be built; start a new export";

/// Prefix of a downloaded archive's file name.
pub const ARCHIVE_PREFIX: &str = "tankovault";

/// Task class of partitions at or below the heavy-cost threshold.
pub const LIGHT_CLASS: &str = "privacy.light";
/// Task class of partitions above the heavy-cost threshold.
pub const HEAVY_CLASS: &str = "privacy.heavy";
/// Task class of the single-task phases (plan, assemble).
pub const SINGLETON_CLASS: &str = "privacy.control";

/// Target size of one part file; a partition is cut at whichever limit it reaches first.
#[derive(Clone, Copy, Debug)]
pub struct SectionSettings {
    /// Most rows in one part.
    pub part_rows: NonZeroU64,
    /// Approximate most bytes in one part, measured as the stored row size.
    pub part_bytes: NonZeroU64,
}

// `describe()` text, quoted from the sample notice in `deploy/legal/privacy.en.md`.
const CONTRACT: &str = "performance of a contract, Art. 6(1)(b)";
const SECURITY_BASIS: &str = "performance of a contract, Art. 6(1)(b), and the security of \
                              processing, Art. 32";
const INTEREST: &str = "legitimate interest in running the instance securely, Art. 6(1)(f)";
const WITH_ACCOUNT: &str = "until you delete your account";
const NONE: &str = "none";
const ACCOUNT: &str = "Account: to let you sign in and to contact you about your account";
const SIGN_IN: &str = "Sign-in security: to keep your account secure and let you manage how \
                       you sign in";
const SIGN_IN_KEPT: &str = "until you revoke the session or credential, or delete your account";
const SESSION_HISTORY_KEPT: &str = "a session and its renewals until 30 days after it ends, at \
                                    the latest until you delete your account";
const SHORT_LIVED: &str = "Short-lived sign-in state, which expires within minutes to hours";
const SHORT_LIVED_KEPT: &str = "until it expires or is used, at the latest until you delete \
                                your account";
const LIBRARY: &str = "Library: tracking what you read";
const LIBRARY_KEPT: &str = "until you remove an entry or delete your account";
const LIBRARY_TO: &str = "none, unless you link an external tracker";
const NOTIFY: &str = "Notifications: to tell you about changes to series you track";
const TASTE: &str = "Taste profile: to recommend series from your own library";
const TRACKER: &str = "the linked tracker receives your reading progress";
const TRACKER_SYNC: &str = "Linked trackers: to keep your reading progress in step with the \
                            trackers you chose to link";
const TRACKER_BASIS: &str = "performance of a contract at your request, Art. 6(1)(b)";
const TRACKER_KEPT: &str = "until you unlink the account or delete your account";
const TRACKER_KEPT_EXTERNAL: &str = "until you unlink the account or delete your account; the \
                                     tracker keeps its access token valid until it expires \
                                     unless you also revoke this app at the tracker";
const AUDIT: &str = "Audit trail: to detect misuse and to account for privileged actions";
const AUDIT_BASIS: &str = "legitimate interest in security and accountability, Art. 6(1)(f)";
const AUDIT_KEPT: &str = "for the operator's configured retention window; no longer naming \
                          you after the account is deleted";
const REQUESTS: &str = "Privacy requests: to answer your request and to show that it was \
                        answered";
const REQUESTS_BASIS: &str = "legal obligation, Art. 6(1)(c), with Art. 12 and Art. 5(2)";
const REQUESTS_KEPT: &str = "after the account is deleted, with the reference to you removed";
const PERMS: &str = "Permissions: to decide what your account may do";
const RESTRICTIONS: &str = "Restrictions and objections: which uses of your data you stopped, \
                            so every part of the service can honour them";
const RESTRICTIONS_KEPT: &str = "until you delete your account; a lifted one is kept as the \
                                 record that it was honoured";
const PERMS_KEPT: &str = "until revoked or until you delete your account";

#[derive(Clone, Copy)]
enum Source {
    Paged(Paged),
    Whole(Whole),
    /// Not exported; the policy says why.
    None,
}

#[derive(Clone, Copy)]
enum Export {
    Exported,
    Excluded(&'static str),
    Derived(&'static str),
}

#[derive(Clone, Copy)]
enum Erase {
    Cascade,
    Explicit,
    Retained(&'static str),
    External(&'static str),
}

/// One section: what it reads, its policies, and the `(table, column)` user references it owns.
struct Spec {
    name: &'static str,
    source: Source,
    info: [&'static str; 4],
    export: Export,
    erase: Erase,
    claims: &'static [(&'static str, &'static str)],
}

const fn exported(
    name: &'static str,
    source: Source,
    info: [&'static str; 4],
    erase: Erase,
    claims: &'static [(&'static str, &'static str)],
) -> Spec {
    Spec {
        name,
        source,
        info,
        export: Export::Exported,
        erase,
        claims,
    }
}

const fn left_out(
    name: &'static str,
    info: [&'static str; 4],
    export: Export,
    claims: &'static [(&'static str, &'static str)],
) -> Spec {
    Spec {
        name,
        source: Source::None,
        info,
        export,
        erase: Erase::Cascade,
        claims,
    }
}

/// A section held outside Postgres, whose eraser the privacy service registers.
const fn external(
    name: &'static str,
    info: [&'static str; 4],
    export: Export,
    reason: &'static str,
) -> Spec {
    Spec {
        name,
        source: Source::None,
        info,
        export,
        erase: Erase::External(reason),
        claims: &[],
    }
}

/// Name of the section whose eraser removes linked tracker accounts and their tokens.
pub const LINKED_ACCOUNTS: &str = "linked_accounts";
/// Name of the section whose eraser removes the subject's keys from Redis.
pub const REDIS_STATE: &str = "redis_state";
/// Name of the section whose eraser removes the subject's working files from the blob store.
pub const JOB_BLOBS: &str = "job_blobs";
/// Name of the section holding the subject's sessions in the session system's own tables.
pub const SIGN_IN_SESSIONS: &str = "sign_in_sessions";
/// Name of the section holding the subject's restrictions of processing and objections.
pub const PROCESSING_RESTRICTIONS: &str = "processing_restrictions";

const LINKED_EXTERNAL: &str = "the stored tracker tokens are deleted here; AniList documents no \
                               endpoint to revoke a token, which stays valid at AniList until it \
                               expires a year after issue unless you revoke the app in your \
                               AniList account settings";
const REDIS_EXTERNAL: &str = "rate-limit buckets and stream tickets in Redis, keyed by the \
                              account id, deleted by the privacy service";
const BLOBS_EXTERNAL: &str = "export working files and archives in the privacy service's blob \
                              store, deleted by the privacy service";
const CACHE_STATE: &str = "Short-lived request state: rate-limit counters and live-stream \
                           tickets";
const EXPORT_FILES: &str = "Export files: the parts and archives of an export you requested";
const EXPORT_KEPT: &str = "until the export expires, is downloaded as often as it allows, or \
                           your account is deleted";

const AUDIT_RETAINED: &str = "the audit trail is kept for the operator's retention window under \
                              legitimate interest; the actor reference is nulled";
const REQUEST_RETAINED: &str = "the compliance record of a request outlives the account; the \
                                subject reference is nulled";

static SPECS: &[Spec] = &[
    exported(
        "profile",
        Source::Whole(Whole::Profile),
        [ACCOUNT, CONTRACT, WITH_ACCOUNT, NONE],
        Erase::Explicit,
        &[],
    ),
    exported(
        "sessions",
        Source::Paged(Paged::Sessions),
        [SIGN_IN, SECURITY_BASIS, SIGN_IN_KEPT, NONE],
        Erase::Cascade,
        &[("refresh_tokens", "user_id")],
    ),
    // Not a claim: the session system keys it by text subject reference, so it has no user
    // column the coverage scan could find. The account's delete forgets the subject's sessions
    // through `tessera.forget_subject`, as a cascade would.
    exported(
        SIGN_IN_SESSIONS,
        Source::Paged(Paged::SignInSessions),
        [SIGN_IN, SECURITY_BASIS, SESSION_HISTORY_KEPT, NONE],
        Erase::Cascade,
        &[],
    ),
    exported(
        "webauthn_credentials",
        Source::Whole(Whole::WebauthnCredentials),
        [SIGN_IN, SECURITY_BASIS, SIGN_IN_KEPT, NONE],
        Erase::Cascade,
        &[("user_webauthn_credentials", "user_id")],
    ),
    exported(
        "two_factor",
        Source::Whole(Whole::TwoFactor),
        [SIGN_IN, SECURITY_BASIS, SIGN_IN_KEPT, NONE],
        Erase::Cascade,
        &[("user_totp", "user_id")],
    ),
    exported(
        "recovery_codes",
        Source::Whole(Whole::RecoveryCodes),
        [SIGN_IN, SECURITY_BASIS, SIGN_IN_KEPT, NONE],
        Erase::Cascade,
        &[("user_recovery_codes", "user_id")],
    ),
    exported(
        "watchlist",
        Source::Paged(Paged::Watchlist),
        [LIBRARY, CONTRACT, LIBRARY_KEPT, LIBRARY_TO],
        Erase::Cascade,
        &[("watchlist_entries", "user_id")],
    ),
    exported(
        "read_progress",
        Source::Paged(Paged::ReadProgress),
        [LIBRARY, CONTRACT, LIBRARY_KEPT, LIBRARY_TO],
        Erase::Cascade,
        &[("read_progress", "user_id")],
    ),
    exported(
        "watchlist_import_pending",
        Source::Paged(Paged::WatchlistImportPending),
        [
            LIBRARY,
            CONTRACT,
            "until matched, cleared, or the account is deleted",
            NONE,
        ],
        Erase::Cascade,
        &[("watchlist_import_pending", "user_id")],
    ),
    exported(
        "source_preferences",
        Source::Whole(Whole::SourcePreferences),
        [LIBRARY, CONTRACT, LIBRARY_KEPT, NONE],
        Erase::Cascade,
        &[("user_provider_priority", "user_id")],
    ),
    exported(
        "early_access_sources",
        Source::Whole(Whole::EarlyAccessSources),
        [LIBRARY, CONTRACT, LIBRARY_KEPT, NONE],
        Erase::Cascade,
        &[("user_provider_early_access", "user_id")],
    ),
    exported(
        "notifications",
        Source::Paged(Paged::Notifications),
        [NOTIFY, CONTRACT, WITH_ACCOUNT, NONE],
        Erase::Cascade,
        &[("notifications", "user_id")],
    ),
    exported(
        "recommendation_affinity",
        Source::Paged(Paged::RecommendationAffinity),
        [TASTE, CONTRACT, WITH_ACCOUNT, NONE],
        Erase::Cascade,
        &[("user_series_affinity", "user_id")],
    ),
    exported(
        "recommendation_profile",
        Source::Whole(Whole::RecommendationProfile),
        [TASTE, CONTRACT, WITH_ACCOUNT, NONE],
        Erase::Cascade,
        &[("user_taste_profile", "user_id")],
    ),
    exported(
        "recommendation_feedback",
        Source::Paged(Paged::RecommendationFeedback),
        [TASTE, CONTRACT, WITH_ACCOUNT, NONE],
        Erase::Cascade,
        &[("recommendation_feedback", "user_id")],
    ),
    exported(
        "recommendation_shelf",
        Source::Whole(Whole::RecommendationShelf),
        [TASTE, CONTRACT, WITH_ACCOUNT, NONE],
        Erase::Cascade,
        &[("user_recommendations", "user_id")],
    ),
    exported(
        LINKED_ACCOUNTS,
        Source::Whole(Whole::LinkedAccounts),
        [TRACKER_SYNC, TRACKER_BASIS, TRACKER_KEPT_EXTERNAL, TRACKER],
        Erase::External(LINKED_EXTERNAL),
        &[("external_accounts", "user_id")],
    ),
    exported(
        "sync_remote_entries",
        Source::Paged(Paged::SyncRemoteEntries),
        [TRACKER_SYNC, TRACKER_BASIS, TRACKER_KEPT, TRACKER],
        Erase::Cascade,
        &[("sync_remote_entries", "user_id")],
    ),
    exported(
        "sync_overrides",
        Source::Paged(Paged::SyncOverrides),
        [TRACKER_SYNC, TRACKER_BASIS, TRACKER_KEPT, TRACKER],
        Erase::Cascade,
        &[("series_sync_overrides", "user_id")],
    ),
    exported(
        "sync_conflicts",
        Source::Paged(Paged::SyncConflicts),
        [TRACKER_SYNC, TRACKER_BASIS, TRACKER_KEPT, TRACKER],
        Erase::Cascade,
        &[("sync_conflicts", "user_id")],
    ),
    exported(
        "sync_history",
        Source::Paged(Paged::SyncHistory),
        [TRACKER_SYNC, TRACKER_BASIS, TRACKER_KEPT, TRACKER],
        Erase::Cascade,
        &[("sync_history", "user_id")],
    ),
    exported(
        "sync_decisions",
        Source::Paged(Paged::SyncDecisions),
        [TRACKER_SYNC, TRACKER_BASIS, TRACKER_KEPT, TRACKER],
        Erase::Cascade,
        &[("sync_decisions", "user_id")],
    ),
    exported(
        "audit_entries",
        Source::Paged(Paged::AuditEntries),
        [AUDIT, AUDIT_BASIS, AUDIT_KEPT, NONE],
        Erase::Retained(AUDIT_RETAINED),
        &[("audit_log", "actor_id")],
    ),
    exported(
        "permissions",
        Source::Whole(Whole::Permissions),
        [PERMS, INTEREST, PERMS_KEPT, NONE],
        Erase::Cascade,
        &[("user_permissions", "user_id")],
    ),
    exported(
        "privacy_requests",
        Source::Whole(Whole::PrivacyRequests),
        [REQUESTS, REQUESTS_BASIS, REQUESTS_KEPT, NONE],
        Erase::Retained(REQUEST_RETAINED),
        &[("gdpr_requests", "user_id")],
    ),
    // Not a claim: the engine keys it by text subject reference, so it has no user column the
    // coverage scan could find. Erased by its own batch delete, like the profile's scrub.
    exported(
        PROCESSING_RESTRICTIONS,
        Source::Whole(Whole::ProcessingRestrictions),
        [RESTRICTIONS, REQUESTS_BASIS, RESTRICTIONS_KEPT, NONE],
        Erase::Explicit,
        &[],
    ),
    left_out(
        "password_reset_tokens",
        [SHORT_LIVED, SECURITY_BASIS, SHORT_LIVED_KEPT, NONE],
        Export::Excluded("live credential material, and an export is a commonly emailed file"),
        &[("password_reset_tokens", "user_id")],
    ),
    left_out(
        "email_verification_tokens",
        [SHORT_LIVED, SECURITY_BASIS, SHORT_LIVED_KEPT, NONE],
        Export::Excluded("live credential material, and an export is a commonly emailed file"),
        &[("email_verification_tokens", "user_id")],
    ),
    left_out(
        "webauthn_ceremonies",
        [SHORT_LIVED, SECURITY_BASIS, SHORT_LIVED_KEPT, NONE],
        Export::Excluded("in-flight sign-in state that expires within minutes"),
        &[("webauthn_ceremonies", "user_id")],
    ),
    left_out(
        "mfa_challenges",
        [SHORT_LIVED, SECURITY_BASIS, SHORT_LIVED_KEPT, NONE],
        Export::Excluded("in-flight sign-in state that expires within minutes"),
        &[("mfa_challenges", "user_id")],
    ),
    left_out(
        "oauth_link_states",
        [SHORT_LIVED, SECURITY_BASIS, SHORT_LIVED_KEPT, NONE],
        Export::Excluded("in-flight account-linking state that expires within minutes"),
        &[("oauth_link_states", "user_id")],
    ),
    left_out(
        "step_up_grants",
        [SHORT_LIVED, SECURITY_BASIS, SHORT_LIVED_KEPT, NONE],
        Export::Excluded("a short-lived authorisation grant, credential material while live"),
        &[("step_up_grants", "user_id")],
    ),
    left_out(
        "auth_throttle",
        [SHORT_LIVED, SECURITY_BASIS, SHORT_LIVED_KEPT, NONE],
        Export::Excluded("abuse-control counters that expire, not a record about the subject"),
        &[("auth_throttle", "user_id")],
    ),
    left_out(
        "notification_dedup",
        [NOTIFY, CONTRACT, WITH_ACCOUNT, NONE],
        Export::Derived("delivery bookkeeping for the notifications section"),
        &[("notification_dedup", "user_id")],
    ),
    left_out(
        "watchlist_unread",
        [LIBRARY, CONTRACT, WITH_ACCOUNT, NONE],
        Export::Derived("unread counts computed from the watchlist and the catalogue"),
        &[("watchlist_unread", "user_id")],
    ),
    external(
        REDIS_STATE,
        [CACHE_STATE, SECURITY_BASIS, SHORT_LIVED_KEPT, NONE],
        Export::Excluded("abuse-control counters and single-use tickets that expire"),
        REDIS_EXTERNAL,
    ),
    external(
        JOB_BLOBS,
        [EXPORT_FILES, CONTRACT, EXPORT_KEPT, NONE],
        Export::Excluded("the files are the export itself, delivered on request"),
        BLOBS_EXTERNAL,
    ),
];

/// Sections that must be erased before others: `(section, sections erased first)`.
///
/// Sync records describe the linked account, so they go before it; the unread projection before
/// the watchlist it is computed from; and the profile is scrubbed last, after the sign-in state
/// and the permissions that gate what the account may do.
static ERASE_AFTER: &[(&str, &[&str])] = &[
    (
        LINKED_ACCOUNTS,
        &[
            "sync_remote_entries",
            "sync_overrides",
            "sync_conflicts",
            "sync_history",
            "sync_decisions",
        ],
    ),
    ("watchlist", &["watchlist_unread"]),
    ("profile", &["sessions", "permissions", "two_factor"]),
];

/// The sections `name` is erased after.
#[must_use]
pub fn erase_after(name: &str) -> &'static [&'static str] {
    ERASE_AFTER
        .iter()
        .find(|(section, _)| *section == name)
        .map_or(&[], |(_, after)| after)
}

/// How each batch of an erasure runs.
#[derive(Clone, Copy, Debug)]
pub struct EraseSettings {
    /// Most rows one batch deletes.
    pub batch_rows: NonZeroU64,
    /// Longest a batch waits for a lock before it gives up and its task retries.
    pub lock_timeout: Duration,
}

struct SpecSection {
    spec: &'static Spec,
    pool: PgPool,
    settings: SectionSettings,
}

/// Every section of the export, each with its export and erase policy.
///
/// # Errors
/// [`RegistryError`] when two sections share a name, which is a bug in this module.
pub fn registry(
    pool: &PgPool,
    settings: SectionSettings,
) -> Result<SectionRegistry, RegistryError> {
    SectionRegistry::new(
        SPECS
            .iter()
            .map(|spec| {
                Arc::new(SpecSection {
                    spec,
                    pool: pool.clone(),
                    settings,
                }) as Arc<dyn Section>
            })
            .collect(),
    )
}

/// Every section with its erasers: this crate's for the data in Postgres, plus `external`, the
/// erasers of the sections held elsewhere ([`LINKED_ACCOUNTS`], [`REDIS_STATE`], [`JOB_BLOBS`]).
///
/// # Errors
/// [`RegistryError`] when an eraser is missing a section, is duplicated, or the erase order is
/// unknown or cyclic.
pub fn registry_with_erasers(
    pool: &PgPool,
    settings: SectionSettings,
    erase: EraseSettings,
    external: Vec<Arc<dyn SectionEraser>>,
) -> Result<SectionRegistry, RegistryError> {
    let mut all = erasers(pool, erase);
    all.extend(external);
    registry(pool, settings)?.with_erasers(all)
}

/// This crate's erasers: every section whose data is in Postgres and erased (`Cascade`,
/// `Explicit`). Retained sections have nothing to pseudonymise beyond the final delete's
/// `SET NULL`, so they get none.
#[must_use]
pub fn erasers(pool: &PgPool, settings: EraseSettings) -> Vec<Arc<dyn SectionEraser>> {
    SPECS
        .iter()
        .filter(|spec| matches!(spec.erase, Erase::Cascade | Erase::Explicit))
        .map(|spec| Arc::new(SpecEraser::new(spec, pool, settings)) as Arc<dyn SectionEraser>)
        .collect()
}

/// The Postgres half of an external section's erasure: its claimed tables, deleted in batches.
/// The privacy service wraps it with what it does outside the database. `None` for a name that
/// is not a section.
#[must_use]
pub fn table_eraser(
    pool: &PgPool,
    settings: EraseSettings,
    name: &str,
) -> Option<Arc<dyn SectionEraser>> {
    SPECS
        .iter()
        .find(|spec| spec.name == name)
        .map(|spec| Arc::new(SpecEraser::new(spec, pool, settings)) as Arc<dyn SectionEraser>)
}

/// A table privilege the privacy service's role holds in schema `public`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Privilege {
    /// `SELECT`.
    Select,
    /// `INSERT`.
    Insert,
    /// `UPDATE`.
    Update,
    /// `DELETE`.
    Delete,
}

impl Privilege {
    /// The privilege as `information_schema.role_table_grants` spells it.
    #[must_use]
    pub const fn as_sql(self) -> &'static str {
        match self {
            Self::Select => "SELECT",
            Self::Insert => "INSERT",
            Self::Update => "UPDATE",
            Self::Delete => "DELETE",
        }
    }
}

/// Tables a section's export reads beyond its own claims, by its joins.
const SECTION_JOINS: &[(&str, &str)] = &[
    ("source_preferences", "providers"),
    ("early_access_sources", "providers"),
];

/// What the privacy service does outside the sections, each with why.
const SERVICE_GRANTS: &[(&str, Privilege, &str)] = &[
    (
        "users",
        Privilege::Select,
        "the profile section and the finalize's checks",
    ),
    (
        "users",
        Privilege::Update,
        "the profile scrub, and the finalize's row lock",
    ),
    (
        "users",
        Privilege::Delete,
        "the finalize deletes the account",
    ),
    (
        "gdpr_requests",
        Privilege::Update,
        "the finalize closes the subject's requests",
    ),
    (
        "privacy_erasure_ledger",
        Privilege::Select,
        "the reconciler copies rows to the blobs",
    ),
    (
        "privacy_erasure_ledger",
        Privilege::Insert,
        "the finalize records the erasure",
    ),
    (
        "privacy_erasure_ledger",
        Privilege::Delete,
        "the reconciler sweeps expired entries",
    ),
    (
        "audit_log",
        Privilege::Insert,
        "finalised, failed and purged events",
    ),
    (
        "notifications",
        Privilege::Insert,
        "the export-ready notification",
    ),
    (
        "user_taste_profile",
        Privilege::Update,
        "trigger: deleting watchlist rows marks it stale",
    ),
    (
        "watchlist_unread",
        Privilege::Insert,
        "trigger: deleting progress refreshes it",
    ),
    (
        "watchlist_unread",
        Privilege::Update,
        "trigger: deleting progress refreshes it",
    ),
    (
        "series_sources",
        Privilege::Select,
        "trigger: the unread refresh reads sources",
    ),
    (
        "chapters",
        Privilege::Select,
        "trigger: the unread refresh reads chapters",
    ),
];

/// Every `public` table privilege the privacy service's role needs, derived from the sections.
///
/// `SELECT` on what each reads or checks, `DELETE` on what each erases, plus what the service does
/// around them. `tankovault_grant_privacy_role()` (migration 0074) must grant exactly this.
#[must_use]
pub fn role_grants() -> BTreeSet<(&'static str, Privilege)> {
    let mut grants = BTreeSet::new();
    for spec in SPECS {
        let erased = matches!(
            spec.erase,
            Erase::Cascade | Erase::Explicit | Erase::External(_)
        );
        for (table, _) in spec.claims {
            // Read by the export, or by the erase check; a filtered `DELETE` needs it too.
            grants.insert((*table, Privilege::Select));
            if erased && erase::Table::of(table, "user_id").is_some() {
                grants.insert((*table, Privilege::Delete));
            }
        }
        for (section, table) in SECTION_JOINS {
            if *section == spec.name {
                grants.insert((*table, Privilege::Select));
            }
        }
    }
    for (table, privilege, _) in SERVICE_GRANTS {
        grants.insert((*table, *privilege));
    }
    grants
}

/// The `(table, column)` pairs referencing a user that the registry's sections claim.
#[must_use]
pub fn claims() -> Vec<(&'static str, &'static str)> {
    SPECS
        .iter()
        .flat_map(|s| s.claims.iter().copied())
        .collect()
}

/// Every exported section's rows as one JSON object keyed by section name, read on `conn`.
///
/// `profile` is the one object-valued key (`null` for an unknown user); every other key is an
/// array. Each section is its own short statement, so callers wanting one snapshot run this inside
/// a `REPEATABLE READ` transaction.
pub(crate) async fn document(
    conn: &mut PgConnection,
    user: Uuid,
) -> Result<serde_json::Map<String, Json>, sqlx::Error> {
    let mut doc = serde_json::Map::new();
    for spec in SPECS {
        let rows = match spec.source {
            Source::None => continue,
            Source::Whole(area) => queries::whole(&mut *conn, area, user).try_collect().await?,
            Source::Paged(area) => {
                let last = queries::keys(&mut *conn, area, user)
                    .try_fold(None, |_, key| async move { Ok(Some(key)) })
                    .await?;
                match last {
                    Some((hi, _)) => {
                        queries::rows(&mut *conn, area, user, None, &hi)
                            .try_collect()
                            .await?
                    }
                    None => Vec::new(),
                }
            }
        };
        let value = if matches!(spec.source, Source::Whole(Whole::Profile)) {
            rows.into_iter().next().unwrap_or(Json::Null)
        } else {
            Json::Array(rows)
        };
        doc.insert(spec.name.to_owned(), value);
    }
    Ok(doc)
}

/// One partition: `(exclusive lower key, inclusive upper key, rows)`; the first lower key is
/// `None`.
type Cut<K> = (Option<K>, K, u64);

/// Cuts keys, fed in keyset order, into partitions of at most `part_rows` rows, closing one
/// early once it reaches `part_bytes`.
///
/// Holds only the bounds of the partitions cut so far, never the keys between them: a section
/// can have millions of keys, and collecting them first ran the service out of memory.
struct Cutter<K> {
    settings: SectionSettings,
    out: Vec<Cut<K>>,
    lo: Option<K>,
    last: Option<K>,
    rows: u64,
    bytes: u64,
}

impl<K: Clone> Cutter<K> {
    fn new(settings: SectionSettings) -> Self {
        Self {
            settings,
            out: Vec::new(),
            lo: None,
            last: None,
            rows: 0,
            bytes: 0,
        }
    }

    fn push(&mut self, key: K, size: i64) {
        self.rows += 1;
        self.bytes = self.bytes.saturating_add(u64::try_from(size).unwrap_or(0));
        if self.rows >= self.settings.part_rows.get()
            || self.bytes >= self.settings.part_bytes.get()
        {
            self.out.push((self.lo.take(), key.clone(), self.rows));
            self.lo = Some(key);
            (self.rows, self.bytes) = (0, 0);
            self.last = None;
        } else {
            self.last = Some(key);
        }
    }

    fn finish(mut self) -> Vec<Cut<K>> {
        if let Some(key) = self.last {
            self.out.push((self.lo, key, self.rows));
        }
        self.out
    }
}

fn subject_id(subject: &SubjectRef) -> Result<Uuid, SectionError> {
    Uuid::parse_str(subject.as_str())
        .map_err(|_| SectionError::permanent("subject is not a user id"))
}

fn db_error(name: &str, err: &sqlx::Error) -> SectionError {
    tracing::warn!(section = name, error = %err, "privacy section query failed");
    SectionError::transient(format!("section {name}: database error"))
}

#[async_trait]
impl Section for SpecSection {
    fn name(&self) -> &str {
        self.spec.name
    }

    fn describe(&self) -> SectionInfo {
        let [purpose, basis, retention, recipients] = self.spec.info;
        SectionInfo::new(purpose, basis, retention, recipients)
    }

    fn export_policy(&self) -> ExportPolicy {
        match self.spec.export {
            Export::Exported => ExportPolicy::Exported,
            Export::Excluded(reason) => ExportPolicy::Excluded {
                reason: reason.to_owned(),
            },
            Export::Derived(reason) => ExportPolicy::Derived {
                reason: reason.to_owned(),
            },
        }
    }

    fn erase_policy(&self) -> ErasePolicy {
        match self.spec.erase {
            Erase::Cascade => ErasePolicy::Cascade,
            Erase::Explicit => ErasePolicy::Explicit,
            Erase::Retained(reason) => ErasePolicy::RetainedPseudonymised {
                reason: reason.to_owned(),
            },
            Erase::External(reason) => ErasePolicy::External {
                reason: reason.to_owned(),
            },
        }
    }

    async fn plan(
        &self,
        subject: &SubjectRef,
        as_of: OffsetDateTime,
    ) -> Result<Vec<Partition>, SectionError> {
        let user = subject_id(subject)?;
        let as_of = as_of.unix_timestamp_nanos().to_string();
        match self.spec.source {
            Source::None => Ok(Vec::new()),
            Source::Whole(_) => Ok(vec![Partition {
                bounds: json!({ "as_of": as_of }),
                cost: 1,
            }]),
            Source::Paged(area) => {
                let mut conn = self
                    .pool
                    .acquire()
                    .await
                    .map_err(|e| db_error(self.spec.name, &e))?;
                let mut keys = queries::keys(&mut conn, area, user);
                let mut cutter = Cutter::new(self.settings);
                while let Some((key, size)) = keys
                    .try_next()
                    .await
                    .map_err(|e| db_error(self.spec.name, &e))?
                {
                    cutter.push(key, size);
                }
                Ok(cutter
                    .finish()
                    .into_iter()
                    .map(|(lo, hi, rows)| Partition {
                        bounds: json!({ "as_of": as_of, "lo": lo, "hi": hi }),
                        cost: rows,
                    })
                    .collect())
            }
        }
    }

    async fn extract(
        &self,
        subject: &SubjectRef,
        partition: &Partition,
        sink: &mut dyn RowSink,
    ) -> Result<(), SectionError> {
        let user = subject_id(subject)?;
        let mut conn = self
            .pool
            .acquire()
            .await
            .map_err(|e| db_error(self.spec.name, &e))?;
        match self.spec.source {
            Source::None => Err(SectionError::permanent(format!(
                "section {} is not exported",
                self.spec.name
            ))),
            Source::Whole(area) => {
                let mut rows = queries::whole(&mut conn, area, user);
                while let Some(row) = rows
                    .try_next()
                    .await
                    .map_err(|e| db_error(self.spec.name, &e))?
                {
                    sink.push(row).await?;
                }
                Ok(())
            }
            Source::Paged(area) => {
                let bounds = &partition.bounds;
                let hi = bounds
                    .get("hi")
                    .filter(|v| v.is_array())
                    .ok_or_else(|| SectionError::permanent("partition has no upper bound"))?;
                let lo = bounds.get("lo").filter(|v| !v.is_null());
                let mut rows = queries::rows(&mut conn, area, user, lo, hi);
                while let Some(row) = rows
                    .try_next()
                    .await
                    .map_err(|e| db_error(self.spec.name, &e))?
                {
                    sink.push(row).await?;
                }
                Ok(())
            }
        }
    }
}

/// Erases one section's claimed tables, or scrubs the profile.
struct SpecEraser {
    spec: &'static Spec,
    tables: Vec<erase::Table>,
    pool: PgPool,
    settings: EraseSettings,
}

impl SpecEraser {
    fn new(spec: &'static Spec, pool: &PgPool, settings: EraseSettings) -> Self {
        Self {
            spec,
            tables: spec
                .claims
                .iter()
                .filter_map(|(table, column)| erase::Table::of(table, column))
                .collect(),
            pool: pool.clone(),
            settings,
        }
    }

    fn is_profile(&self) -> bool {
        matches!(self.spec.source, Source::Whole(Whole::Profile))
    }

    fn is_restrictions(&self) -> bool {
        matches!(
            self.spec.source,
            Source::Whole(Whole::ProcessingRestrictions)
        )
    }

    /// One batch in its own transaction, under the configured lock timeout.
    async fn batch(&self, user: Uuid) -> Result<u64, sqlx::Error> {
        let mut tx = self.pool.begin().await?;
        let timeout = format!("{}ms", self.settings.lock_timeout.as_millis().max(1));
        sqlx::query_scalar!(
            r#"SELECT set_config('lock_timeout', $1, true) AS "set!""#,
            timeout
        )
        .fetch_one(&mut *tx)
        .await?;
        let limit = i64::try_from(self.settings.batch_rows.get()).unwrap_or(i64::MAX);
        let mut removed = 0;
        if self.is_profile() {
            removed = crate::repo::privacy::erasure::scrub_profile(&mut tx, user).await?;
        } else if self.is_restrictions() {
            removed =
                crate::repo::privacy::restrictions::delete_batch(&mut tx, user, limit).await?;
        } else {
            for table in &self.tables {
                removed = erase::delete_batch(&mut tx, *table, user, limit).await?;
                if removed > 0 {
                    break;
                }
            }
        }
        tx.commit().await?;
        Ok(removed)
    }
}

#[async_trait]
impl SectionEraser for SpecEraser {
    fn name(&self) -> &str {
        self.spec.name
    }

    fn after(&self) -> &[&str] {
        erase_after(self.spec.name)
    }

    async fn erase(&self, subject: &SubjectRef, _batch: &Partition) -> Result<u64, SectionError> {
        let user = subject_id(subject)?;
        self.batch(user)
            .await
            .map_err(|e| db_error(self.spec.name, &e))
    }

    async fn verify_erased(&self, subject: &SubjectRef) -> Result<bool, SectionError> {
        let user = subject_id(subject)?;
        let mut conn = self
            .pool
            .acquire()
            .await
            .map_err(|e| db_error(self.spec.name, &e))?;
        if self.is_profile() {
            return crate::repo::privacy::erasure::profile_scrubbed(&mut conn, user)
                .await
                .map_err(|e| db_error(self.spec.name, &e));
        }
        if self.is_restrictions() {
            return crate::repo::privacy::restrictions::none_left(&mut conn, user)
                .await
                .map_err(|e| db_error(self.spec.name, &e));
        }
        for table in &self.tables {
            if erase::remains(&mut conn, *table, user)
                .await
                .map_err(|e| db_error(self.spec.name, &e))?
            {
                return Ok(false);
            }
        }
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::rc::Rc;

    use super::*;

    fn settings(rows: u64, bytes: u64) -> SectionSettings {
        SectionSettings {
            part_rows: NonZeroU64::new(rows).expect("non-zero"),
            part_bytes: NonZeroU64::new(bytes).expect("non-zero"),
        }
    }

    fn keys(n: i64, size: i64) -> Vec<(Json, i64)> {
        (0..n).map(|i| (json!([i]), size)).collect()
    }

    fn cut<K: Clone>(keys: Vec<(K, i64)>, settings: SectionSettings) -> Vec<Cut<K>> {
        let mut cutter = Cutter::new(settings);
        for (key, size) in keys {
            cutter.push(key, size);
        }
        cutter.finish()
    }

    /// The bug this pins: the session history promised it went when a session was revoked,
    /// though revocation only marks a session ended; its rows go 30 days later.
    #[test]
    fn the_session_history_is_described_as_kept_until_the_account_goes() {
        let spec = SPECS
            .iter()
            .find(|spec| spec.name == SIGN_IN_SESSIONS)
            .expect("the section is declared");
        let kept = spec.info[2];
        assert!(kept.contains("30 days after it ends"), "{kept}");
        assert!(!kept.contains("revoke"), "{kept}");
    }

    /// A key that counts how many copies of it are alive, and the most there ever were.
    struct Tracked {
        live: Rc<Cell<usize>>,
        peak: Rc<Cell<usize>>,
    }

    impl Tracked {
        fn new(live: &Rc<Cell<usize>>, peak: &Rc<Cell<usize>>) -> Self {
            live.set(live.get() + 1);
            peak.set(peak.get().max(live.get()));
            Self {
                live: Rc::clone(live),
                peak: Rc::clone(peak),
            }
        }
    }

    impl Clone for Tracked {
        fn clone(&self) -> Self {
            Self::new(&self.live, &self.peak)
        }
    }

    impl Drop for Tracked {
        fn drop(&mut self) {
            self.live.set(self.live.get() - 1);
        }
    }

    /// Pins an out-of-memory kill: planning collected every key of a section before cutting it,
    /// so a subject with millions of rows in one table (an admin's audit trail) needed hundreds
    /// of MiB, and the privacy service died at its 512 MiB limit without a log line. This pins
    /// the cutter's half: fed one key at a time, it keeps only partition bounds. The other half
    /// is `queries::keys` returning a stream.
    #[test]
    fn cutting_holds_partition_bounds_not_every_key() {
        let (live, peak) = (Rc::new(Cell::new(0)), Rc::new(Cell::new(0)));
        let mut cutter = Cutter::new(settings(1_000, u64::MAX));
        for _ in 0..100_000 {
            cutter.push(Tracked::new(&live, &peak), 1);
        }
        let parts = cutter.finish();
        assert_eq!(parts.len(), 100);
        // Two bounds per partition, plus a few keys held transiently inside `push`.
        assert!(
            peak.get() <= 2 * parts.len() + 4,
            "peak of {} live keys for {} partitions",
            peak.get(),
            parts.len()
        );
    }

    /// Each key lands in exactly one partition: a boundary key closes one partition as its
    /// inclusive upper bound and opens the next as its exclusive lower bound.
    #[test]
    fn partitions_tile_the_keys_without_gaps_or_overlap() {
        let parts = cut(keys(7, 1), settings(3, u64::MAX));
        assert_eq!(
            parts,
            vec![
                (None, json!([2]), 3),
                (Some(json!([2])), json!([5]), 3),
                (Some(json!([5])), json!([6]), 1),
            ]
        );
    }

    #[test]
    fn the_byte_target_closes_a_partition_early() {
        let parts = cut(keys(4, 10), settings(100, 20));
        assert_eq!(parts.len(), 2);
        assert_eq!(parts[0], (None, json!([1]), 2));
    }

    #[test]
    fn no_keys_means_no_partitions() {
        assert_eq!(cut(Vec::<(Json, i64)>::new(), settings(10, 10)), Vec::new());
    }

    /// A new exported section has to be named in every language of the sample privacy notice,
    /// so the notice cannot fall behind what the export contains.
    #[test]
    fn every_exported_section_is_named_in_the_privacy_notice() {
        let legal = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../deploy/legal");
        for lang in ["en", "de"] {
            let path = legal.join(format!("privacy.{lang}.md"));
            let notice = std::fs::read_to_string(&path).expect("read the privacy notice");
            for spec in SPECS
                .iter()
                .filter(|s| matches!(s.export, Export::Exported))
            {
                assert!(
                    notice.contains(&format!("`{}`", spec.name)),
                    "{} does not name section `{}`",
                    path.display(),
                    spec.name
                );
            }
        }
    }

    /// A claimed table the erasers cannot reach would be left to the final delete, or never
    /// erased at all if it has no foreign key: every claim of an erased section must map to a
    /// batched statement.
    #[test]
    fn every_erased_claim_has_a_batched_statement() {
        for spec in SPECS
            .iter()
            .filter(|s| matches!(s.erase, Erase::Cascade | Erase::External(_)))
        {
            for (table, column) in spec.claims {
                assert!(
                    erase::Table::of(table, column).is_some(),
                    "section {} claims {table}.{column}, which no erase statement covers",
                    spec.name
                );
            }
        }
    }

    #[test]
    fn the_erase_order_names_only_sections() {
        for (section, after) in ERASE_AFTER {
            for name in std::iter::once(section).chain(after.iter()) {
                assert!(
                    SPECS.iter().any(|s| s.name == *name),
                    "{name} is not a section"
                );
            }
        }
    }

    #[test]
    fn section_names_are_unique_and_claims_are_distinct() {
        let mut names: Vec<_> = SPECS.iter().map(|s| s.name).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), SPECS.len());
        let mut claims = claims();
        let total = claims.len();
        claims.sort_unstable();
        claims.dedup();
        assert_eq!(claims.len(), total);
    }
}
