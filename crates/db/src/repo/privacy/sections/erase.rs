//! Batched erasure of the subject's rows, one statement per table, keyed by primary key.
//!
//! Each batch deletes at most `$2` rows whose user column is `$1`, so one statement holds its row
//! locks only briefly; the account's final delete cascades over anything a batch left.

use sqlx::PgConnection;
use uuid::Uuid;

/// A table holding rows that name the subject in its `user_id` column.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Table {
    AuthThrottle,
    EmailVerificationTokens,
    ExternalAccounts,
    MfaChallenges,
    NotificationDedup,
    Notifications,
    OauthLinkStates,
    PasswordResetTokens,
    ReadProgress,
    RecommendationFeedback,
    RefreshTokens,
    SeriesSyncOverrides,
    StepUpGrants,
    SyncConflicts,
    SyncDecisions,
    SyncHistory,
    SyncRemoteEntries,
    UserPermissions,
    UserProviderEarlyAccess,
    UserProviderPriority,
    UserRecommendations,
    UserRecoveryCodes,
    UserSeriesAffinity,
    UserTasteProfile,
    UserTotp,
    UserWebauthnCredentials,
    WatchlistEntries,
    WatchlistImportPending,
    WatchlistUnread,
    WebauthnCeremonies,
}

impl Table {
    /// The table for a section claim, or `None` for a claim this module does not erase.
    pub(super) fn of(table: &str, column: &str) -> Option<Self> {
        if column != "user_id" {
            return None;
        }
        Some(match table {
            "auth_throttle" => Self::AuthThrottle,
            "email_verification_tokens" => Self::EmailVerificationTokens,
            "external_accounts" => Self::ExternalAccounts,
            "mfa_challenges" => Self::MfaChallenges,
            "notification_dedup" => Self::NotificationDedup,
            "notifications" => Self::Notifications,
            "oauth_link_states" => Self::OauthLinkStates,
            "password_reset_tokens" => Self::PasswordResetTokens,
            "read_progress" => Self::ReadProgress,
            "recommendation_feedback" => Self::RecommendationFeedback,
            "refresh_tokens" => Self::RefreshTokens,
            "series_sync_overrides" => Self::SeriesSyncOverrides,
            "step_up_grants" => Self::StepUpGrants,
            "sync_conflicts" => Self::SyncConflicts,
            "sync_decisions" => Self::SyncDecisions,
            "sync_history" => Self::SyncHistory,
            "sync_remote_entries" => Self::SyncRemoteEntries,
            "user_permissions" => Self::UserPermissions,
            "user_provider_early_access" => Self::UserProviderEarlyAccess,
            "user_provider_priority" => Self::UserProviderPriority,
            "user_recommendations" => Self::UserRecommendations,
            "user_recovery_codes" => Self::UserRecoveryCodes,
            "user_series_affinity" => Self::UserSeriesAffinity,
            "user_taste_profile" => Self::UserTasteProfile,
            "user_totp" => Self::UserTotp,
            "user_webauthn_credentials" => Self::UserWebauthnCredentials,
            "watchlist_entries" => Self::WatchlistEntries,
            "watchlist_import_pending" => Self::WatchlistImportPending,
            "watchlist_unread" => Self::WatchlistUnread,
            "webauthn_ceremonies" => Self::WebauthnCeremonies,
            _ => return None,
        })
    }
}

macro_rules! delete {
    ($conn:expr, $user:expr, $limit:expr, $sql:literal) => {
        sqlx::query!($sql, $user, $limit)
            .execute($conn)
            .await?
            .rows_affected()
    };
}

macro_rules! delete_one {
    ($conn:expr, $user:expr, $sql:literal) => {
        sqlx::query!($sql, $user)
            .execute($conn)
            .await?
            .rows_affected()
    };
}

macro_rules! exists {
    ($conn:expr, $user:expr, $sql:literal) => {
        sqlx::query_scalar!($sql, $user).fetch_one($conn).await?
    };
}

/// Deletes up to `limit` of the subject's rows from `table`, returning how many went.
#[expect(
    clippy::too_many_lines,
    reason = "one `query!` per table: the length is the SQL literals, and each must stay a literal \
              for the offline cache and the query-plan sweep"
)]
pub(super) async fn delete_batch(
    conn: &mut PgConnection,
    table: Table,
    user: Uuid,
    limit: i64,
) -> Result<u64, sqlx::Error> {
    Ok(match table {
        Table::AuthThrottle => delete!(
            &mut *conn,
            user,
            limit,
            "DELETE FROM auth_throttle WHERE user_id = $1 AND kind IN (SELECT kind FROM auth_throttle WHERE user_id = $1 ORDER BY kind LIMIT $2)"
        ),
        Table::EmailVerificationTokens => delete!(
            &mut *conn,
            user,
            limit,
            "DELETE FROM email_verification_tokens WHERE id IN (SELECT id FROM email_verification_tokens WHERE user_id = $1 ORDER BY id LIMIT $2)"
        ),
        Table::ExternalAccounts => delete!(
            &mut *conn,
            user,
            limit,
            "DELETE FROM external_accounts WHERE user_id = $1 AND provider IN (SELECT provider FROM external_accounts WHERE user_id = $1 ORDER BY provider LIMIT $2)"
        ),
        Table::MfaChallenges => delete!(
            &mut *conn,
            user,
            limit,
            "DELETE FROM mfa_challenges WHERE id IN (SELECT id FROM mfa_challenges WHERE user_id = $1 ORDER BY id LIMIT $2)"
        ),
        Table::NotificationDedup => delete!(
            &mut *conn,
            user,
            limit,
            "DELETE FROM notification_dedup WHERE user_id = $1 AND (series_id, chapter_number) IN (SELECT series_id, chapter_number FROM notification_dedup WHERE user_id = $1 ORDER BY series_id, chapter_number LIMIT $2)"
        ),
        Table::Notifications => delete!(
            &mut *conn,
            user,
            limit,
            "DELETE FROM notifications WHERE id IN (SELECT id FROM notifications WHERE user_id = $1 ORDER BY id LIMIT $2)"
        ),
        Table::OauthLinkStates => delete!(
            &mut *conn,
            user,
            limit,
            "DELETE FROM oauth_link_states WHERE token_hash IN (SELECT token_hash FROM oauth_link_states WHERE user_id = $1 ORDER BY token_hash LIMIT $2)"
        ),
        Table::PasswordResetTokens => delete!(
            &mut *conn,
            user,
            limit,
            "DELETE FROM password_reset_tokens WHERE id IN (SELECT id FROM password_reset_tokens WHERE user_id = $1 ORDER BY id LIMIT $2)"
        ),
        Table::ReadProgress => delete!(
            &mut *conn,
            user,
            limit,
            "DELETE FROM read_progress WHERE user_id = $1 AND series_id IN (SELECT series_id FROM read_progress WHERE user_id = $1 ORDER BY series_id LIMIT $2)"
        ),
        Table::RecommendationFeedback => delete!(
            &mut *conn,
            user,
            limit,
            "DELETE FROM recommendation_feedback WHERE user_id = $1 AND series_id IN (SELECT series_id FROM recommendation_feedback WHERE user_id = $1 ORDER BY series_id LIMIT $2)"
        ),
        Table::RefreshTokens => delete!(
            &mut *conn,
            user,
            limit,
            "DELETE FROM refresh_tokens WHERE id IN (SELECT id FROM refresh_tokens WHERE user_id = $1 ORDER BY id LIMIT $2)"
        ),
        Table::SeriesSyncOverrides => delete!(
            &mut *conn,
            user,
            limit,
            "DELETE FROM series_sync_overrides WHERE user_id = $1 AND (series_id, provider) IN (SELECT series_id, provider FROM series_sync_overrides WHERE user_id = $1 ORDER BY series_id, provider LIMIT $2)"
        ),
        Table::StepUpGrants => delete!(
            &mut *conn,
            user,
            limit,
            "DELETE FROM step_up_grants WHERE id IN (SELECT id FROM step_up_grants WHERE user_id = $1 ORDER BY id LIMIT $2)"
        ),
        Table::SyncConflicts => delete!(
            &mut *conn,
            user,
            limit,
            "DELETE FROM sync_conflicts WHERE id IN (SELECT id FROM sync_conflicts WHERE user_id = $1 ORDER BY id LIMIT $2)"
        ),
        Table::SyncDecisions => delete!(
            &mut *conn,
            user,
            limit,
            "DELETE FROM sync_decisions WHERE id IN (SELECT id FROM sync_decisions WHERE user_id = $1 ORDER BY id LIMIT $2)"
        ),
        Table::SyncHistory => delete!(
            &mut *conn,
            user,
            limit,
            "DELETE FROM sync_history WHERE id IN (SELECT id FROM sync_history WHERE user_id = $1 ORDER BY id LIMIT $2)"
        ),
        Table::SyncRemoteEntries => delete!(
            &mut *conn,
            user,
            limit,
            "DELETE FROM sync_remote_entries WHERE user_id = $1 AND (provider, external_id) IN (SELECT provider, external_id FROM sync_remote_entries WHERE user_id = $1 ORDER BY provider, external_id LIMIT $2)"
        ),
        Table::UserPermissions => delete!(
            &mut *conn,
            user,
            limit,
            "DELETE FROM user_permissions WHERE user_id = $1 AND permission IN (SELECT permission FROM user_permissions WHERE user_id = $1 ORDER BY permission LIMIT $2)"
        ),
        Table::UserProviderEarlyAccess => delete!(
            &mut *conn,
            user,
            limit,
            "DELETE FROM user_provider_early_access WHERE user_id = $1 AND provider_id IN (SELECT provider_id FROM user_provider_early_access WHERE user_id = $1 ORDER BY provider_id LIMIT $2)"
        ),
        Table::UserProviderPriority => delete!(
            &mut *conn,
            user,
            limit,
            "DELETE FROM user_provider_priority WHERE user_id = $1 AND provider_id IN (SELECT provider_id FROM user_provider_priority WHERE user_id = $1 ORDER BY provider_id LIMIT $2)"
        ),
        Table::UserRecommendations => delete_one!(
            &mut *conn,
            user,
            "DELETE FROM user_recommendations WHERE user_id = $1"
        ),
        Table::UserRecoveryCodes => delete!(
            &mut *conn,
            user,
            limit,
            "DELETE FROM user_recovery_codes WHERE id IN (SELECT id FROM user_recovery_codes WHERE user_id = $1 ORDER BY id LIMIT $2)"
        ),
        Table::UserSeriesAffinity => delete!(
            &mut *conn,
            user,
            limit,
            "DELETE FROM user_series_affinity WHERE user_id = $1 AND series_id IN (SELECT series_id FROM user_series_affinity WHERE user_id = $1 ORDER BY series_id LIMIT $2)"
        ),
        Table::UserTasteProfile => delete_one!(
            &mut *conn,
            user,
            "DELETE FROM user_taste_profile WHERE user_id = $1"
        ),
        Table::UserTotp => {
            delete_one!(&mut *conn, user, "DELETE FROM user_totp WHERE user_id = $1")
        }
        Table::UserWebauthnCredentials => delete!(
            &mut *conn,
            user,
            limit,
            "DELETE FROM user_webauthn_credentials WHERE id IN (SELECT id FROM user_webauthn_credentials WHERE user_id = $1 ORDER BY id LIMIT $2)"
        ),
        Table::WatchlistEntries => delete!(
            &mut *conn,
            user,
            limit,
            "DELETE FROM watchlist_entries WHERE user_id = $1 AND series_id IN (SELECT series_id FROM watchlist_entries WHERE user_id = $1 ORDER BY series_id LIMIT $2)"
        ),
        Table::WatchlistImportPending => delete!(
            &mut *conn,
            user,
            limit,
            "DELETE FROM watchlist_import_pending WHERE id IN (SELECT id FROM watchlist_import_pending WHERE user_id = $1 ORDER BY id LIMIT $2)"
        ),
        Table::WatchlistUnread => delete!(
            &mut *conn,
            user,
            limit,
            "DELETE FROM watchlist_unread WHERE user_id = $1 AND series_id IN (SELECT series_id FROM watchlist_unread WHERE user_id = $1 ORDER BY series_id LIMIT $2)"
        ),
        Table::WebauthnCeremonies => delete!(
            &mut *conn,
            user,
            limit,
            "DELETE FROM webauthn_ceremonies WHERE id IN (SELECT id FROM webauthn_ceremonies WHERE user_id = $1 ORDER BY id LIMIT $2)"
        ),
    })
}

/// Whether any of the subject's rows remain in `table`.
#[expect(
    clippy::too_many_lines,
    reason = "one `query!` per table: the length is the SQL literals, and each must stay a literal \
              for the offline cache and the query-plan sweep"
)]
pub(super) async fn remains(
    conn: &mut PgConnection,
    table: Table,
    user: Uuid,
) -> Result<bool, sqlx::Error> {
    Ok(match table {
        Table::AuthThrottle => exists!(
            &mut *conn,
            user,
            r#"SELECT EXISTS (SELECT 1 FROM auth_throttle WHERE user_id = $1) AS "e!""#
        ),
        Table::EmailVerificationTokens => exists!(
            &mut *conn,
            user,
            r#"SELECT EXISTS (SELECT 1 FROM email_verification_tokens WHERE user_id = $1) AS "e!""#
        ),
        Table::ExternalAccounts => exists!(
            &mut *conn,
            user,
            r#"SELECT EXISTS (SELECT 1 FROM external_accounts WHERE user_id = $1) AS "e!""#
        ),
        Table::MfaChallenges => exists!(
            &mut *conn,
            user,
            r#"SELECT EXISTS (SELECT 1 FROM mfa_challenges WHERE user_id = $1) AS "e!""#
        ),
        Table::NotificationDedup => exists!(
            &mut *conn,
            user,
            r#"SELECT EXISTS (SELECT 1 FROM notification_dedup WHERE user_id = $1) AS "e!""#
        ),
        Table::Notifications => exists!(
            &mut *conn,
            user,
            r#"SELECT EXISTS (SELECT 1 FROM notifications WHERE user_id = $1) AS "e!""#
        ),
        Table::OauthLinkStates => exists!(
            &mut *conn,
            user,
            r#"SELECT EXISTS (SELECT 1 FROM oauth_link_states WHERE user_id = $1) AS "e!""#
        ),
        Table::PasswordResetTokens => exists!(
            &mut *conn,
            user,
            r#"SELECT EXISTS (SELECT 1 FROM password_reset_tokens WHERE user_id = $1) AS "e!""#
        ),
        Table::ReadProgress => exists!(
            &mut *conn,
            user,
            r#"SELECT EXISTS (SELECT 1 FROM read_progress WHERE user_id = $1) AS "e!""#
        ),
        Table::RecommendationFeedback => exists!(
            &mut *conn,
            user,
            r#"SELECT EXISTS (SELECT 1 FROM recommendation_feedback WHERE user_id = $1) AS "e!""#
        ),
        Table::RefreshTokens => exists!(
            &mut *conn,
            user,
            r#"SELECT EXISTS (SELECT 1 FROM refresh_tokens WHERE user_id = $1) AS "e!""#
        ),
        Table::SeriesSyncOverrides => exists!(
            &mut *conn,
            user,
            r#"SELECT EXISTS (SELECT 1 FROM series_sync_overrides WHERE user_id = $1) AS "e!""#
        ),
        Table::StepUpGrants => exists!(
            &mut *conn,
            user,
            r#"SELECT EXISTS (SELECT 1 FROM step_up_grants WHERE user_id = $1) AS "e!""#
        ),
        Table::SyncConflicts => exists!(
            &mut *conn,
            user,
            r#"SELECT EXISTS (SELECT 1 FROM sync_conflicts WHERE user_id = $1) AS "e!""#
        ),
        Table::SyncDecisions => exists!(
            &mut *conn,
            user,
            r#"SELECT EXISTS (SELECT 1 FROM sync_decisions WHERE user_id = $1) AS "e!""#
        ),
        Table::SyncHistory => exists!(
            &mut *conn,
            user,
            r#"SELECT EXISTS (SELECT 1 FROM sync_history WHERE user_id = $1) AS "e!""#
        ),
        Table::SyncRemoteEntries => exists!(
            &mut *conn,
            user,
            r#"SELECT EXISTS (SELECT 1 FROM sync_remote_entries WHERE user_id = $1) AS "e!""#
        ),
        Table::UserPermissions => exists!(
            &mut *conn,
            user,
            r#"SELECT EXISTS (SELECT 1 FROM user_permissions WHERE user_id = $1) AS "e!""#
        ),
        Table::UserProviderEarlyAccess => exists!(
            &mut *conn,
            user,
            r#"SELECT EXISTS (SELECT 1 FROM user_provider_early_access WHERE user_id = $1) AS "e!""#
        ),
        Table::UserProviderPriority => exists!(
            &mut *conn,
            user,
            r#"SELECT EXISTS (SELECT 1 FROM user_provider_priority WHERE user_id = $1) AS "e!""#
        ),
        Table::UserRecommendations => exists!(
            &mut *conn,
            user,
            r#"SELECT EXISTS (SELECT 1 FROM user_recommendations WHERE user_id = $1) AS "e!""#
        ),
        Table::UserRecoveryCodes => exists!(
            &mut *conn,
            user,
            r#"SELECT EXISTS (SELECT 1 FROM user_recovery_codes WHERE user_id = $1) AS "e!""#
        ),
        Table::UserSeriesAffinity => exists!(
            &mut *conn,
            user,
            r#"SELECT EXISTS (SELECT 1 FROM user_series_affinity WHERE user_id = $1) AS "e!""#
        ),
        Table::UserTasteProfile => exists!(
            &mut *conn,
            user,
            r#"SELECT EXISTS (SELECT 1 FROM user_taste_profile WHERE user_id = $1) AS "e!""#
        ),
        Table::UserTotp => exists!(
            &mut *conn,
            user,
            r#"SELECT EXISTS (SELECT 1 FROM user_totp WHERE user_id = $1) AS "e!""#
        ),
        Table::UserWebauthnCredentials => exists!(
            &mut *conn,
            user,
            r#"SELECT EXISTS (SELECT 1 FROM user_webauthn_credentials WHERE user_id = $1) AS "e!""#
        ),
        Table::WatchlistEntries => exists!(
            &mut *conn,
            user,
            r#"SELECT EXISTS (SELECT 1 FROM watchlist_entries WHERE user_id = $1) AS "e!""#
        ),
        Table::WatchlistImportPending => exists!(
            &mut *conn,
            user,
            r#"SELECT EXISTS (SELECT 1 FROM watchlist_import_pending WHERE user_id = $1) AS "e!""#
        ),
        Table::WatchlistUnread => exists!(
            &mut *conn,
            user,
            r#"SELECT EXISTS (SELECT 1 FROM watchlist_unread WHERE user_id = $1) AS "e!""#
        ),
        Table::WebauthnCeremonies => exists!(
            &mut *conn,
            user,
            r#"SELECT EXISTS (SELECT 1 FROM webauthn_ceremonies WHERE user_id = $1) AS "e!""#
        ),
    })
}
