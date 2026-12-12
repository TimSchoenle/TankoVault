//! The checked statements behind each section: a key scan for planning, and a bounded projection
//! for extraction.
//!
//! Every projection is the one [`super::super::export_user_data`] uses for the same key, so the
//! credential columns it drops never reach a part file. Keyset comparisons are on the order the
//! plan scan emits; `$2` is the exclusive lower bound (`NULL` for the first partition) and `$3`
//! the inclusive upper bound, both fixed when the job was planned.

use futures::{StreamExt, stream::BoxStream};
use serde_json::Value as Json;
use sqlx::PgConnection;
use uuid::Uuid;

/// A data area that is paged by keyset.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Paged {
    Sessions,
    SignInSessions,
    Watchlist,
    ReadProgress,
    WatchlistImportPending,
    Notifications,
    RecommendationAffinity,
    RecommendationFeedback,
    SyncRemoteEntries,
    SyncOverrides,
    SyncConflicts,
    SyncHistory,
    SyncDecisions,
    AuditEntries,
}

/// A data area small enough to be one partition.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Whole {
    Profile,
    WebauthnCredentials,
    TwoFactor,
    RecoveryCodes,
    SourcePreferences,
    EarlyAccessSources,
    RecommendationProfile,
    RecommendationShelf,
    LinkedAccounts,
    Permissions,
    PrivacyRequests,
    ProcessingRestrictions,
}

macro_rules! keys {
    ($pool:expr, $user:expr, $sql:literal) => {
        sqlx::query!($sql, $user)
            .fetch($pool)
            .map(|r| r.map(|r| (r.key, r.size)))
            .boxed()
    };
}

macro_rules! rows {
    ($pool:expr, $user:expr, $lo:expr, $hi:expr, $sql:literal) => {
        sqlx::query_scalar!($sql, $user, $lo, $hi)
            .fetch($pool)
            .boxed()
    };
}

macro_rules! whole {
    ($pool:expr, $user:expr, $sql:literal) => {
        sqlx::query_scalar!($sql, $user).fetch($pool).boxed()
    };
}

/// The subject's keys in keyset order, each with its row's stored size in bytes.
///
/// A stream, not a `Vec`: one section can hold millions of the subject's rows.
pub(super) fn keys(
    conn: &mut PgConnection,
    area: Paged,
    user: Uuid,
) -> BoxStream<'_, Result<(Json, i64), sqlx::Error>> {
    match area {
        Paged::Sessions => keys!(
            conn,
            user,
            "SELECT jsonb_build_array(r.created_at, r.id) AS \"key!\", \
                    pg_column_size(r.*)::int8 AS \"size!\" \
               FROM refresh_tokens r WHERE r.user_id = $1 ORDER BY r.created_at, r.id"
        ),
        Paged::SignInSessions => sign_in_session_keys(conn, user),
        Paged::Watchlist => keys!(
            conn,
            user,
            "SELECT jsonb_build_array(w.added_at, w.series_id) AS \"key!\", \
                    pg_column_size(w.*)::int8 AS \"size!\" \
               FROM watchlist_entries w WHERE w.user_id = $1 ORDER BY w.added_at, w.series_id"
        ),
        Paged::ReadProgress => keys!(
            conn,
            user,
            "SELECT jsonb_build_array(p.series_id) AS \"key!\", \
                    pg_column_size(p.*)::int8 AS \"size!\" \
               FROM read_progress p WHERE p.user_id = $1 ORDER BY p.series_id"
        ),
        Paged::WatchlistImportPending => keys!(
            conn,
            user,
            "SELECT jsonb_build_array(ip.queued_at, ip.id) AS \"key!\", \
                    pg_column_size(ip.*)::int8 AS \"size!\" \
               FROM watchlist_import_pending ip WHERE ip.user_id = $1 \
              ORDER BY ip.queued_at, ip.id"
        ),
        Paged::Notifications => keys!(
            conn,
            user,
            "SELECT jsonb_build_array(n.created_at, n.id) AS \"key!\", \
                    pg_column_size(n.*)::int8 AS \"size!\" \
               FROM notifications n WHERE n.user_id = $1 ORDER BY n.created_at, n.id"
        ),
        Paged::RecommendationAffinity => keys!(
            conn,
            user,
            "SELECT jsonb_build_array(a.series_id) AS \"key!\", \
                    pg_column_size(a.*)::int8 AS \"size!\" \
               FROM user_series_affinity a WHERE a.user_id = $1 ORDER BY a.series_id"
        ),
        Paged::RecommendationFeedback => keys!(
            conn,
            user,
            "SELECT jsonb_build_array(f.series_id) AS \"key!\", \
                    pg_column_size(f.*)::int8 AS \"size!\" \
               FROM recommendation_feedback f WHERE f.user_id = $1 ORDER BY f.series_id"
        ),
        Paged::SyncRemoteEntries => keys!(
            conn,
            user,
            "SELECT jsonb_build_array(s.provider, s.external_id) AS \"key!\", \
                    pg_column_size(s.*)::int8 AS \"size!\" \
               FROM sync_remote_entries s WHERE s.user_id = $1 \
              ORDER BY s.provider, s.external_id"
        ),
        Paged::SyncOverrides => keys!(
            conn,
            user,
            "SELECT jsonb_build_array(o.series_id, o.provider) AS \"key!\", \
                    pg_column_size(o.*)::int8 AS \"size!\" \
               FROM series_sync_overrides o WHERE o.user_id = $1 \
              ORDER BY o.series_id, o.provider"
        ),
        Paged::SyncConflicts => keys!(
            conn,
            user,
            "SELECT jsonb_build_array(c.detected_at, c.id) AS \"key!\", \
                    pg_column_size(c.*)::int8 AS \"size!\" \
               FROM sync_conflicts c WHERE c.user_id = $1 ORDER BY c.detected_at, c.id"
        ),
        Paged::SyncHistory => keys!(
            conn,
            user,
            "SELECT jsonb_build_array(h.created_at, h.id) AS \"key!\", \
                    pg_column_size(h.*)::int8 AS \"size!\" \
               FROM sync_history h WHERE h.user_id = $1 ORDER BY h.created_at, h.id"
        ),
        Paged::SyncDecisions => keys!(
            conn,
            user,
            "SELECT jsonb_build_array(d.decided_at, d.id) AS \"key!\", \
                    pg_column_size(d.*)::int8 AS \"size!\" \
               FROM sync_decisions d WHERE d.user_id = $1 ORDER BY d.decided_at, d.id"
        ),
        Paged::AuditEntries => keys!(
            conn,
            user,
            "SELECT jsonb_build_array(a.created_at, a.id) AS \"key!\", \
                    pg_column_size(a.*)::int8 AS \"size!\" \
               FROM audit_log a WHERE a.actor_id = $1 ORDER BY a.created_at, a.id"
        ),
    }
}

/// The subject's rows of one partition, in keyset order.
/// The subject's sessions in the session system's tables, as [`keys`] scans the others.
fn sign_in_session_keys(
    conn: &mut PgConnection,
    user: Uuid,
) -> BoxStream<'_, Result<(Json, i64), sqlx::Error>> {
    keys!(
        conn,
        user,
        "SELECT jsonb_build_array(s.created_at, s.id) AS \"key!\", \
                pg_column_size(s.*)::int8 AS \"size!\" \
           FROM tessera.sessions s WHERE s.subject = $1::uuid::text \
          ORDER BY s.created_at, s.id"
    )
}

#[expect(
    clippy::too_many_lines,
    reason = "one `query!` per paged section: the length is the SQL literals, and each must stay \
              a literal for the offline cache and the query-plan sweep"
)]
pub(super) fn rows<'a>(
    conn: &'a mut PgConnection,
    area: Paged,
    user: Uuid,
    lo: Option<&'a Json>,
    hi: &'a Json,
) -> BoxStream<'a, Result<Json, sqlx::Error>> {
    match area {
        Paged::Sessions => rows!(
            conn,
            user,
            lo,
            hi,
            "SELECT to_jsonb(r) - 'token_hash' AS \"row!\" \
               FROM refresh_tokens r \
              WHERE r.user_id = $1 \
                AND ($2::jsonb IS NULL OR (r.created_at, r.id) \
                     > (($2::jsonb->>0)::timestamptz, ($2::jsonb->>1)::uuid)) \
                AND (r.created_at, r.id) <= (($3::jsonb->>0)::timestamptz, ($3::jsonb->>1)::uuid) \
              ORDER BY r.created_at, r.id"
        ),
        Paged::SignInSessions => rows!(
            conn,
            user,
            lo,
            hi,
            "SELECT to_jsonb(s) - 'subject' || jsonb_build_object('renewals', \
                    (SELECT coalesce(jsonb_agg(to_jsonb(t) - 'token_hash' - 'session_id' \
                                               ORDER BY t.created_at, t.id), '[]'::jsonb) \
                       FROM tessera.refresh_tokens t WHERE t.session_id = s.id)) AS \"row!\" \
               FROM tessera.sessions s \
              WHERE s.subject = $1::uuid::text \
                AND ($2::jsonb IS NULL OR (s.created_at, s.id) \
                     > (($2::jsonb->>0)::timestamptz, ($2::jsonb->>1)::uuid)) \
                AND (s.created_at, s.id) <= (($3::jsonb->>0)::timestamptz, ($3::jsonb->>1)::uuid) \
              ORDER BY s.created_at, s.id"
        ),
        Paged::Watchlist => rows!(
            conn,
            user,
            lo,
            hi,
            "SELECT to_jsonb(w) AS \"row!\" \
               FROM watchlist_entries w \
              WHERE w.user_id = $1 \
                AND ($2::jsonb IS NULL OR (w.added_at, w.series_id) \
                     > (($2::jsonb->>0)::timestamptz, ($2::jsonb->>1)::uuid)) \
                AND (w.added_at, w.series_id) \
                    <= (($3::jsonb->>0)::timestamptz, ($3::jsonb->>1)::uuid) \
              ORDER BY w.added_at, w.series_id"
        ),
        Paged::ReadProgress => rows!(
            conn,
            user,
            lo,
            hi,
            "SELECT to_jsonb(p) AS \"row!\" \
               FROM read_progress p \
              WHERE p.user_id = $1 \
                AND ($2::jsonb IS NULL OR p.series_id > ($2::jsonb->>0)::uuid) \
                AND p.series_id <= ($3::jsonb->>0)::uuid \
              ORDER BY p.series_id"
        ),
        Paged::WatchlistImportPending => rows!(
            conn,
            user,
            lo,
            hi,
            "SELECT to_jsonb(ip) - 'user_id' AS \"row!\" \
               FROM watchlist_import_pending ip \
              WHERE ip.user_id = $1 \
                AND ($2::jsonb IS NULL OR (ip.queued_at, ip.id) \
                     > (($2::jsonb->>0)::timestamptz, ($2::jsonb->>1)::uuid)) \
                AND (ip.queued_at, ip.id) \
                    <= (($3::jsonb->>0)::timestamptz, ($3::jsonb->>1)::uuid) \
              ORDER BY ip.queued_at, ip.id"
        ),
        Paged::Notifications => rows!(
            conn,
            user,
            lo,
            hi,
            "SELECT to_jsonb(n) AS \"row!\" \
               FROM notifications n \
              WHERE n.user_id = $1 \
                AND ($2::jsonb IS NULL OR (n.created_at, n.id) \
                     > (($2::jsonb->>0)::timestamptz, ($2::jsonb->>1)::uuid)) \
                AND (n.created_at, n.id) <= (($3::jsonb->>0)::timestamptz, ($3::jsonb->>1)::uuid) \
              ORDER BY n.created_at, n.id"
        ),
        Paged::RecommendationAffinity => rows!(
            conn,
            user,
            lo,
            hi,
            "SELECT to_jsonb(a) - 'user_id' AS \"row!\" \
               FROM user_series_affinity a \
              WHERE a.user_id = $1 \
                AND ($2::jsonb IS NULL OR a.series_id > ($2::jsonb->>0)::uuid) \
                AND a.series_id <= ($3::jsonb->>0)::uuid \
              ORDER BY a.series_id"
        ),
        Paged::RecommendationFeedback => rows!(
            conn,
            user,
            lo,
            hi,
            "SELECT to_jsonb(f) - 'user_id' AS \"row!\" \
               FROM recommendation_feedback f \
              WHERE f.user_id = $1 \
                AND ($2::jsonb IS NULL OR f.series_id > ($2::jsonb->>0)::uuid) \
                AND f.series_id <= ($3::jsonb->>0)::uuid \
              ORDER BY f.series_id"
        ),
        Paged::SyncRemoteEntries => rows!(
            conn,
            user,
            lo,
            hi,
            "SELECT to_jsonb(s) AS \"row!\" \
               FROM sync_remote_entries s \
              WHERE s.user_id = $1 \
                AND ($2::jsonb IS NULL OR (s.provider, s.external_id) \
                     > ($2::jsonb->>0, $2::jsonb->>1)) \
                AND (s.provider, s.external_id) <= ($3::jsonb->>0, $3::jsonb->>1) \
              ORDER BY s.provider, s.external_id"
        ),
        Paged::SyncOverrides => rows!(
            conn,
            user,
            lo,
            hi,
            "SELECT to_jsonb(o) AS \"row!\" \
               FROM series_sync_overrides o \
              WHERE o.user_id = $1 \
                AND ($2::jsonb IS NULL OR (o.series_id, o.provider) \
                     > (($2::jsonb->>0)::uuid, $2::jsonb->>1)) \
                AND (o.series_id, o.provider) <= (($3::jsonb->>0)::uuid, $3::jsonb->>1) \
              ORDER BY o.series_id, o.provider"
        ),
        Paged::SyncConflicts => rows!(
            conn,
            user,
            lo,
            hi,
            "SELECT to_jsonb(c) AS \"row!\" \
               FROM sync_conflicts c \
              WHERE c.user_id = $1 \
                AND ($2::jsonb IS NULL OR (c.detected_at, c.id) \
                     > (($2::jsonb->>0)::timestamptz, ($2::jsonb->>1)::uuid)) \
                AND (c.detected_at, c.id) \
                    <= (($3::jsonb->>0)::timestamptz, ($3::jsonb->>1)::uuid) \
              ORDER BY c.detected_at, c.id"
        ),
        Paged::SyncHistory => rows!(
            conn,
            user,
            lo,
            hi,
            "SELECT to_jsonb(h) AS \"row!\" \
               FROM sync_history h \
              WHERE h.user_id = $1 \
                AND ($2::jsonb IS NULL OR (h.created_at, h.id) \
                     > (($2::jsonb->>0)::timestamptz, ($2::jsonb->>1)::uuid)) \
                AND (h.created_at, h.id) <= (($3::jsonb->>0)::timestamptz, ($3::jsonb->>1)::uuid) \
              ORDER BY h.created_at, h.id"
        ),
        Paged::SyncDecisions => rows!(
            conn,
            user,
            lo,
            hi,
            "SELECT to_jsonb(d) - 'user_id' - 'reverted_by' - 'flagged_by' AS \"row!\" \
               FROM sync_decisions d \
              WHERE d.user_id = $1 \
                AND ($2::jsonb IS NULL OR (d.decided_at, d.id) \
                     > (($2::jsonb->>0)::timestamptz, ($2::jsonb->>1)::uuid)) \
                AND (d.decided_at, d.id) \
                    <= (($3::jsonb->>0)::timestamptz, ($3::jsonb->>1)::uuid) \
              ORDER BY d.decided_at, d.id"
        ),
        // `target` only when it names the subject, so another subject is never disclosed
        // (Art. 15(4)); `detail` is never projected.
        Paged::AuditEntries => rows!(
            conn,
            user,
            lo,
            hi,
            "SELECT jsonb_build_object( \
                      'created_at', a.created_at, \
                      'action', a.action, \
                      'outcome', a.outcome, \
                      'target', CASE WHEN a.target = $1::uuid::text THEN a.target ELSE NULL END \
                    ) AS \"row!\" \
               FROM audit_log a \
              WHERE a.actor_id = $1::uuid \
                AND ($2::jsonb IS NULL OR (a.created_at, a.id) \
                     > (($2::jsonb->>0)::timestamptz, ($2::jsonb->>1)::uuid)) \
                AND (a.created_at, a.id) <= (($3::jsonb->>0)::timestamptz, ($3::jsonb->>1)::uuid) \
              ORDER BY a.created_at, a.id"
        ),
    }
}

/// Every row of a single-partition area.
pub(super) fn whole(
    conn: &mut PgConnection,
    area: Whole,
    user: Uuid,
) -> BoxStream<'_, Result<Json, sqlx::Error>> {
    match area {
        Whole::Profile => whole!(
            conn,
            user,
            "SELECT to_jsonb(u) - 'password_hash' AS \"row!\" FROM users u WHERE u.id = $1"
        ),
        // `credential_id` is withheld: observing one is the first half of the
        // registration-collision takeover `0022_passkeys.up.sql` blocks with its `UNIQUE`.
        Whole::WebauthnCredentials => whole!(
            conn,
            user,
            "SELECT to_jsonb(k) - 'credential' - 'credential_id' - 'user_id' AS \"row!\" \
               FROM user_webauthn_credentials k WHERE k.user_id = $1 ORDER BY k.created_at, k.id"
        ),
        // `secret` is a symmetric shared secret: whoever reads it can mint codes. `last_step`
        // discloses when the factor was last used.
        Whole::TwoFactor => whole!(
            conn,
            user,
            "SELECT to_jsonb(t) - 'secret' - 'last_step' - 'user_id' AS \"row!\" \
               FROM user_totp t WHERE t.user_id = $1"
        ),
        // `code_hash` is live credential material.
        Whole::RecoveryCodes => whole!(
            conn,
            user,
            "SELECT to_jsonb(rc) - 'code_hash' - 'user_id' AS \"row!\" \
               FROM user_recovery_codes rc WHERE rc.user_id = $1 ORDER BY rc.created_at, rc.id"
        ),
        Whole::SourcePreferences => whole!(
            conn,
            user,
            "SELECT jsonb_build_object( \
                      'position', upp.position, \
                      'provider_id', upp.provider_id, \
                      'provider_slug', pr.slug) AS \"row!\" \
               FROM user_provider_priority upp \
               JOIN providers pr ON pr.id = upp.provider_id \
              WHERE upp.user_id = $1 \
              ORDER BY upp.position, upp.provider_id"
        ),
        Whole::EarlyAccessSources => whole!(
            conn,
            user,
            "SELECT jsonb_build_object( \
                      'provider_id', ea.provider_id, \
                      'provider_slug', pr.slug, \
                      'enabled_at', ea.enabled_at) AS \"row!\" \
               FROM user_provider_early_access ea \
               JOIN providers pr ON pr.id = ea.provider_id \
              WHERE ea.user_id = $1 \
              ORDER BY pr.slug, ea.provider_id"
        ),
        Whole::RecommendationProfile => whole!(
            conn,
            user,
            "SELECT to_jsonb(t) - 'user_id' - 'embedding' AS \"row!\" \
               FROM user_taste_profile t WHERE t.user_id = $1"
        ),
        Whole::RecommendationShelf => whole!(
            conn,
            user,
            "SELECT to_jsonb(r) - 'user_id' AS \"row!\" \
               FROM user_recommendations r WHERE r.user_id = $1"
        ),
        Whole::LinkedAccounts => whole!(
            conn,
            user,
            "SELECT to_jsonb(e) - 'access_token' - 'refresh_token' AS \"row!\" \
               FROM external_accounts e WHERE e.user_id = $1 ORDER BY e.created_at, e.provider"
        ),
        Whole::Permissions => whole!(
            conn,
            user,
            "SELECT to_jsonb(g) - 'user_id' AS \"row!\" \
               FROM user_permissions g WHERE g.user_id = $1 ORDER BY g.granted_at, g.permission"
        ),
        Whole::PrivacyRequests => whole!(
            conn,
            user,
            "SELECT to_jsonb(q) - 'user_id' AS \"row!\" \
               FROM gdpr_requests q WHERE q.user_id = $1 ORDER BY q.requested_at, q.id"
        ),
        // The engine's table: the subject is its text reference, and the request it answers is
        // already in `privacy_requests`.
        Whole::ProcessingRestrictions => whole!(
            conn,
            user,
            "SELECT jsonb_build_object( \
                      'purpose', r.purpose, \
                      'basis', r.basis, \
                      'since', r.since, \
                      'lift_due_at', r.lift_due_at, \
                      'lifted_at', r.lifted_at, \
                      'lift_note', r.lift_note) AS \"row!\" \
               FROM tabula.processing_restrictions r \
              WHERE r.tenant_id = 'default' AND r.subject_ref = ($1::uuid)::text \
              ORDER BY r.since, r.id"
        ),
    }
}
