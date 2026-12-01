//! The fixture the personal-data export is compared against: two fully populated accounts, and the
//! single-statement export the sections replaced.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use serde_json::Value;
use sqlx::PgPool;
use tankovault_domain::{AccountStatus, Permission, UserId};
use uuid::Uuid;

use crate::TestDb;

/// The export statement as it stood before the sections replaced it.
pub const FORMER_EXPORT: &str = "SELECT json_build_object( \
   'profile', (SELECT to_jsonb(u) - 'password_hash' FROM users u WHERE u.id = $1), \
   'sessions', (SELECT coalesce(json_agg(to_jsonb(r) - 'token_hash' ORDER BY r.created_at), '[]'::json) \
                  FROM refresh_tokens r WHERE r.user_id = $1), \
   'webauthn_credentials', (SELECT coalesce(json_agg(to_jsonb(k) - 'credential' - 'credential_id' - 'user_id' \
                                                     ORDER BY k.created_at), '[]'::json) \
                              FROM user_webauthn_credentials k WHERE k.user_id = $1), \
   'two_factor', (SELECT coalesce(json_agg(to_jsonb(t) - 'secret' - 'last_step' - 'user_id'), '[]'::json) \
                    FROM user_totp t WHERE t.user_id = $1), \
   'recovery_codes', (SELECT coalesce(json_agg(to_jsonb(rc) - 'code_hash' - 'user_id' \
                                               ORDER BY rc.created_at), '[]'::json) \
                        FROM user_recovery_codes rc WHERE rc.user_id = $1), \
   'watchlist', (SELECT coalesce(json_agg(to_jsonb(w) ORDER BY w.added_at), '[]'::json) \
                   FROM watchlist_entries w WHERE w.user_id = $1), \
   'read_progress', (SELECT coalesce(json_agg(to_jsonb(p) ORDER BY p.updated_at), '[]'::json) \
                       FROM read_progress p WHERE p.user_id = $1), \
   'watchlist_import_pending', (SELECT coalesce(json_agg(to_jsonb(ip) - 'user_id' ORDER BY ip.queued_at), '[]'::json) \
                                  FROM watchlist_import_pending ip WHERE ip.user_id = $1), \
   'source_preferences', (SELECT coalesce(json_agg(json_build_object( \
                                            'position', upp.position, \
                                            'provider_id', upp.provider_id, \
                                            'provider_slug', pr.slug) ORDER BY upp.position), '[]'::json) \
                            FROM user_provider_priority upp JOIN providers pr ON pr.id = upp.provider_id \
                           WHERE upp.user_id = $1), \
   'early_access_sources', (SELECT coalesce(json_agg(json_build_object( \
                                              'provider_id', ea.provider_id, \
                                              'provider_slug', pr.slug, \
                                              'enabled_at', ea.enabled_at) ORDER BY pr.slug), '[]'::json) \
                              FROM user_provider_early_access ea JOIN providers pr ON pr.id = ea.provider_id \
                             WHERE ea.user_id = $1), \
   'notifications', (SELECT coalesce(json_agg(to_jsonb(n) ORDER BY n.created_at), '[]'::json) \
                       FROM notifications n WHERE n.user_id = $1), \
   'recommendation_affinity', (SELECT coalesce(json_agg(to_jsonb(a) - 'user_id' ORDER BY a.affinity DESC), '[]'::json) \
                                 FROM user_series_affinity a WHERE a.user_id = $1), \
   'recommendation_profile', (SELECT coalesce(json_agg(to_jsonb(t) - 'user_id' - 'embedding'), '[]'::json) \
                                FROM user_taste_profile t WHERE t.user_id = $1), \
   'recommendation_feedback', (SELECT coalesce(json_agg(to_jsonb(f) - 'user_id' ORDER BY f.created_at), '[]'::json) \
                                 FROM recommendation_feedback f WHERE f.user_id = $1), \
   'recommendation_shelf', (SELECT coalesce(json_agg(to_jsonb(r) - 'user_id' ORDER BY r.built_at), '[]'::json) \
                              FROM user_recommendations r WHERE r.user_id = $1), \
   'linked_accounts', (SELECT coalesce(json_agg(to_jsonb(e) - 'access_token' - 'refresh_token' \
                                                ORDER BY e.created_at), '[]'::json) \
                         FROM external_accounts e WHERE e.user_id = $1), \
   'sync_remote_entries', (SELECT coalesce(json_agg(to_jsonb(s) ORDER BY s.fetched_at), '[]'::json) \
                             FROM sync_remote_entries s WHERE s.user_id = $1), \
   'sync_overrides', (SELECT coalesce(json_agg(to_jsonb(o)), '[]'::json) \
                        FROM series_sync_overrides o WHERE o.user_id = $1), \
   'sync_conflicts', (SELECT coalesce(json_agg(to_jsonb(c) ORDER BY c.detected_at), '[]'::json) \
                        FROM sync_conflicts c WHERE c.user_id = $1), \
   'sync_history', (SELECT coalesce(json_agg(to_jsonb(h) ORDER BY h.created_at), '[]'::json) \
                      FROM sync_history h WHERE h.user_id = $1), \
   'sync_decisions', (SELECT coalesce(json_agg(to_jsonb(d) - 'user_id' - 'reverted_by' - 'flagged_by' \
                                               ORDER BY d.decided_at), '[]'::json) \
                        FROM sync_decisions d WHERE d.user_id = $1), \
   'audit_entries', (SELECT coalesce(json_agg(json_build_object( \
                              'created_at', a.created_at, \
                              'action', a.action, \
                              'outcome', a.outcome, \
                              'target', CASE WHEN a.target = $1::text THEN a.target ELSE NULL END \
                            ) ORDER BY a.created_at), '[]'::json) \
                       FROM audit_log a WHERE a.actor_id = $1), \
   'permissions', (SELECT coalesce(json_agg(to_jsonb(g) - 'user_id' ORDER BY g.granted_at), '[]'::json) \
                     FROM user_permissions g WHERE g.user_id = $1), \
   'privacy_requests', (SELECT coalesce(json_agg(to_jsonb(q) - 'user_id' ORDER BY q.requested_at), '[]'::json) \
                          FROM gdpr_requests q WHERE q.user_id = $1) \
 )::jsonb";

/// Rows seeded per paged table, so one row per part gives several partitions per section.
pub const ROWS: usize = 3;

/// The seeded accounts, and every credential string planted on the subject.
pub struct Fixture {
    /// The account the export is about.
    pub subject: UserId,
    /// A bystander with the same activity.
    pub other: UserId,
    /// Text that must not appear in an export.
    pub secrets: Vec<String>,
}

fn hex(text: &str) -> String {
    text.bytes().fold(String::new(), |mut out, b| {
        let _ = write!(out, "{b:02x}");
        out
    })
}

async fn seed_activity(
    pool: &PgPool,
    user: Uuid,
    other: Uuid,
    tag: &str,
    series: &[Uuid],
    providers: &[Uuid],
) {
    let mut sql = String::new();
    for (i, s) in series.iter().enumerate() {
        let _ = write!(
            sql,
            "INSERT INTO refresh_tokens (user_id, family_id, token_hash, expires_at) \
               VALUES ('{user}', gen_random_uuid(), 'tokhash-{tag}-{i}', now() + interval '1 day'); \
             INSERT INTO watchlist_entries (user_id, series_id) VALUES ('{user}', '{s}'); \
             INSERT INTO read_progress (user_id, series_id, last_read_whole_number) VALUES ('{user}', '{s}', {i}); \
             INSERT INTO watchlist_import_pending (user_id, identity_key, title, status, notify, sync_excluded, \
                                                   added_at, prefer_imported, match_titles) \
               VALUES ('{user}', 'key-{tag}-{i}', 'Title {i}', 'reading', false, false, now(), false, false); \
             INSERT INTO notifications (user_id, kind, payload) VALUES ('{user}', 'test', '{{\"i\": {i}}}'); \
             INSERT INTO user_series_affinity (user_id, series_id, affinity, engagement, observed_at) \
               VALUES ('{user}', '{s}', 0.5, 0.25, now()); \
             INSERT INTO recommendation_feedback (user_id, series_id, verdict) VALUES ('{user}', '{s}', 'not_interested'); \
             INSERT INTO sync_remote_entries (user_id, provider, external_id, title, status, updated_at) \
               VALUES ('{user}', 'anilist', 'ext-{i}', 'Remote {i}', 'CURRENT', now()); \
             INSERT INTO series_sync_overrides (user_id, series_id, provider, excluded) VALUES ('{user}', '{s}', 'anilist', false); \
             INSERT INTO sync_conflicts (user_id, series_id, provider, field, local_value, remote_value) \
               VALUES ('{user}', '{s}', 'anilist', 'progress', '1', '2'); \
             INSERT INTO sync_history (user_id, series_id, provider, action, detail) \
               VALUES ('{user}', '{s}', 'anilist', 'push', '{{}}'); \
             INSERT INTO sync_decisions (id, run_id, user_id, provider, scope, action, reason) \
               VALUES (gen_random_uuid(), gen_random_uuid(), '{user}', 'anilist', 'progress', 'push', 'r'); \
             INSERT INTO user_recovery_codes (user_id, code_hash) VALUES ('{user}', 'codehash-{tag}-{i}'); "
        );
    }
    let _ = write!(
        sql,
        "INSERT INTO audit_log (actor_id, action, target, outcome) VALUES \
           ('{user}', 'test.self', '{user}', 'success'), \
           ('{user}', 'test.other', '{other}', 'success'), \
           ('{user}', 'test.none', NULL, 'denied'); \
         INSERT INTO user_webauthn_credentials (user_id, credential_id, credential, label, purpose) \
           VALUES ('{user}', convert_to('credid-{tag}', 'UTF8'), '{{\"key\": \"credsecret-{tag}\"}}', 'Key', 'passkey'); \
         INSERT INTO user_totp (user_id, secret, label) VALUES ('{user}', convert_to('totpsecret-{tag}', 'UTF8'), 'Phone'); \
         INSERT INTO user_provider_priority (user_id, provider_id, position) VALUES \
           ('{user}', '{p0}', 0), ('{user}', '{p1}', 1); \
         INSERT INTO user_provider_early_access (user_id, provider_id) VALUES ('{user}', '{p0}'); \
         INSERT INTO user_taste_profile (user_id) VALUES ('{user}'); \
         INSERT INTO user_recommendations (user_id, items, profile_at) VALUES ('{user}', '[]', now()); \
         INSERT INTO external_accounts (user_id, provider, access_token) \
           VALUES ('{user}', 'anilist', convert_to('oauthsecret-{tag}', 'UTF8')); \
         INSERT INTO gdpr_requests (user_id, kind) VALUES ('{user}', 'access');",
        p0 = providers[0],
        p1 = providers[1],
    );
    // Built from generated uuids and fixed tags only.
    sqlx::raw_sql(sqlx::AssertSqlSafe(sql))
        .execute(pool)
        .await
        .expect("seed a subject's activity");
}

/// Seeds both accounts with rows in every exported section.
pub async fn seed(db: &TestDb) -> Fixture {
    let subject = db
        .seed_user("parity", &[Permission::AuditRead], AccountStatus::Active)
        .await;
    let other = db
        .seed_user("bystander", &[Permission::AuditRead], AccountStatus::Active)
        .await;
    let mut series = Vec::new();
    for i in 0..ROWS {
        let id: Uuid = sqlx::query_scalar(
            "INSERT INTO series (canonical_title, normalized_title) VALUES ($1, $1) RETURNING id",
        )
        .bind(format!("parity series {i}"))
        .fetch_one(&db.pool)
        .await
        .expect("seed a series");
        series.push(id);
    }
    let mut providers = Vec::new();
    for slug in ["parity-a", "parity-b"] {
        let id: Uuid = sqlx::query_scalar(
            "INSERT INTO providers (slug, name, base_url, adapter) \
             VALUES ($1, $1, 'https://example.invalid', 'madara') RETURNING id",
        )
        .bind(slug)
        .fetch_one(&db.pool)
        .await
        .expect("seed a provider");
        providers.push(id);
    }
    let (s, o) = (subject.as_uuid(), other.as_uuid());
    seed_activity(&db.pool, s, o, "subj", &series, &providers).await;
    seed_activity(&db.pool, o, s, "othr", &series, &providers).await;

    let mut secrets = Vec::new();
    for plain in [
        "credsecret-subj",
        "totpsecret-subj",
        "oauthsecret-subj",
        "credid-subj",
    ] {
        secrets.push(plain.to_owned());
        secrets.push(hex(plain));
    }
    for i in 0..ROWS {
        secrets.push(format!("tokhash-subj-{i}"));
        secrets.push(format!("codehash-subj-{i}"));
    }
    Fixture {
        subject,
        other,
        secrets,
    }
}

/// Recursively sorts object keys, so two documents compare by content only.
#[must_use]
pub fn normalise(value: &Value) -> String {
    fn sorted(value: &Value) -> Value {
        match value {
            Value::Object(map) => {
                let ordered: BTreeMap<_, _> =
                    map.iter().map(|(k, v)| (k.clone(), sorted(v))).collect();
                Value::Object(ordered.into_iter().collect())
            }
            Value::Array(items) => Value::Array(items.iter().map(sorted).collect()),
            other => other.clone(),
        }
    }
    sorted(value).to_string()
}
