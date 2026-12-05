//! [`Store`] over SQLite.

use crate::{from_micros, micros};
use sqlx::{Sqlite, SqlitePool, Transaction};
use tessera_core::{
    BrowserFamily, DeviceLabel, EndReason, NewSession, NewToken, OsFamily, SessionInfo, SessionRow,
    SessionState, Store, TokenRow, TokenState,
};
use time::OffsetDateTime;
use uuid::Uuid;

/// A storage failure.
#[derive(Debug, thiserror::Error)]
pub enum SqliteStoreError {
    /// The database refused or failed.
    #[error("tessera storage query failed")]
    Sqlx(#[from] sqlx::Error),
    /// A stored value this crate never writes.
    #[error("tessera storage holds an unexpected value: {0}")]
    Corrupt(&'static str),
}

/// The session store, on a pool whose database has run [`crate::migrate`] and whose connections
/// carry the settings [`crate::connect_options`] sets.
#[derive(Debug, Clone)]
pub struct SqliteStore {
    pool: SqlitePool,
}

fn time(stored: i64) -> Result<OffsetDateTime, SqliteStoreError> {
    from_micros(stored).ok_or(SqliteStoreError::Corrupt("a time out of range"))
}

fn optional_time(stored: Option<i64>) -> Result<Option<OffsetDateTime>, SqliteStoreError> {
    stored.map(time).transpose()
}

fn device(browser: Option<String>, os: Option<String>) -> Option<DeviceLabel> {
    match (browser, os) {
        (Some(browser), Some(os)) => Some(DeviceLabel {
            browser: BrowserFamily::parse(&browser),
            os: OsFamily::parse(&os),
        }),
        _ => None,
    }
}

impl SqliteStore {
    /// A store on `pool`.
    #[must_use]
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }

    /// The pool, for a host that runs its own statements in the same transactions.
    #[must_use]
    pub fn pool(&self) -> &SqlitePool {
        &self.pool
    }

    /// Moves `subject` to its next epoch in `tx`, returning it: what a host does whenever
    /// something a token's claims depend on changes, if it does not do it from a trigger
    /// through `tessera_epoch_bumps`.
    ///
    /// # Errors
    /// The database's error.
    pub async fn bump_epoch(
        &self,
        tx: &mut Transaction<'static, Sqlite>,
        subject: &str,
    ) -> Result<i64, SqliteStoreError> {
        sqlx::query!(
            "INSERT INTO tessera_epoch_bumps (subject) VALUES ($1)",
            subject
        )
        .execute(&mut **tx)
        .await?;
        Ok(sqlx::query_scalar!(
            "SELECT epoch FROM tessera_subject_epochs WHERE subject = $1",
            subject
        )
        .fetch_one(&mut **tx)
        .await?)
    }

    /// Deletes `subject`'s sessions and makes every token it holds stale for good, in `tx`: the
    /// host's call when it deletes the subject.
    ///
    /// # Errors
    /// The database's error.
    pub async fn forget_subject(
        &self,
        tx: &mut Transaction<'static, Sqlite>,
        subject: &str,
    ) -> Result<(), SqliteStoreError> {
        // The epoch row first, as every path that also changes sessions takes the subject first.
        sqlx::query!(
            "INSERT INTO tessera_subject_epochs (subject, epoch, bumped_at) \
             VALUES ($1, 9223372036854775807, CAST(unixepoch('subsec') * 1000000 AS INTEGER)) \
             ON CONFLICT (subject) DO UPDATE \
                 SET epoch = 9223372036854775807, bumped_at = excluded.bumped_at",
            subject,
        )
        .execute(&mut **tx)
        .await?;
        sqlx::query!("DELETE FROM tessera_sessions WHERE subject = $1", subject)
            .execute(&mut **tx)
            .await?;
        Ok(())
    }

    /// Deletes what can no longer change any answer: sessions that ended or passed their absolute
    /// limit before `before`, with their tokens, and refresh tokens that expired before it.
    /// Returns how many sessions and tokens went.
    ///
    /// Choose `before` at least one access-token lifetime ago: an ended session's access tokens
    /// are refused by its row until they expire. A live session's rotated token is kept until it
    /// expires: its replay is what reuse detection ends the session on, and a missing row would
    /// only refuse the replay.
    ///
    /// # Errors
    /// The database's error.
    pub async fn prune(&self, before: OffsetDateTime) -> Result<(u64, u64), SqliteStoreError> {
        let before = micros(before);
        let sessions = sqlx::query!(
            "DELETE FROM tessera_sessions WHERE revoked_at < $1 OR absolute_expires_at < $1",
            before,
        )
        .execute(&self.pool)
        .await?
        .rows_affected();
        let tokens = sqlx::query!(
            "DELETE FROM tessera_refresh_tokens WHERE expires_at < $1",
            before,
        )
        .execute(&self.pool)
        .await?
        .rows_affected();
        Ok((sessions, tokens))
    }
}

impl Store for SqliteStore {
    type Tx = Transaction<'static, Sqlite>;
    type Error = SqliteStoreError;

    async fn begin(&self) -> Result<Self::Tx, SqliteStoreError> {
        // IMMEDIATE takes the database's write lock now, not at the first write: the stand-in
        // for the subject row lock (see the crate docs).
        Ok(self.pool.begin_with("BEGIN IMMEDIATE").await?)
    }

    async fn commit(&self, tx: Self::Tx) -> Result<(), SqliteStoreError> {
        Ok(tx.commit().await?)
    }

    async fn lock_subject(
        &self,
        tx: &mut Self::Tx,
        subject: &str,
    ) -> Result<i64, SqliteStoreError> {
        sqlx::query!(
            "INSERT OR IGNORE INTO tessera_subject_epochs (subject, epoch, bumped_at) \
             VALUES ($1, 1, CAST(unixepoch('subsec') * 1000000 AS INTEGER))",
            subject,
        )
        .execute(&mut **tx)
        .await?;
        Ok(sqlx::query_scalar!(
            "SELECT epoch FROM tessera_subject_epochs WHERE subject = $1",
            subject
        )
        .fetch_one(&mut **tx)
        .await?)
    }

    async fn epoch(&self, tx: &mut Self::Tx, subject: &str) -> Result<i64, SqliteStoreError> {
        Ok(sqlx::query_scalar!(
            "SELECT coalesce((SELECT epoch FROM tessera_subject_epochs WHERE subject = $1), 1) \
             AS \"epoch!: i64\"",
            subject,
        )
        .fetch_one(&mut **tx)
        .await?)
    }

    async fn find_token(
        &self,
        tx: &mut Self::Tx,
        hash: &str,
    ) -> Result<Option<TokenRow>, SqliteStoreError> {
        let Some(r) = sqlx::query!(
            "SELECT t.id AS \"id: Uuid\", t.session_id AS \"session_id: Uuid\", s.subject, \
                    t.revoked_at, t.replaced_by AS \"replaced_by: Uuid\", t.expires_at, \
                    EXISTS (SELECT 1 FROM tessera_refresh_tokens n \
                             WHERE n.id = t.replaced_by AND n.revoked_at IS NULL) \
                      AS \"successor_live!: bool\" \
             FROM tessera_refresh_tokens t JOIN tessera_sessions s ON s.id = t.session_id \
             WHERE t.token_hash = $1",
            hash,
        )
        .fetch_optional(&mut **tx)
        .await?
        else {
            return Ok(None);
        };
        Ok(Some(TokenRow {
            id: r.id,
            session: r.session_id,
            subject: r.subject,
            state: TokenState {
                revoked_at: optional_time(r.revoked_at)?,
                replaced_by: r.replaced_by,
                successor_live: r.successor_live,
                expires_at: time(r.expires_at)?,
            },
        }))
    }

    async fn session(
        &self,
        tx: &mut Self::Tx,
        id: Uuid,
    ) -> Result<Option<SessionRow>, SqliteStoreError> {
        let Some(r) = sqlx::query!(
            "SELECT s.id AS \"id: Uuid\", s.subject, s.jkt, s.revoked_at, s.absolute_expires_at, \
                    s.last_refreshed_at, \
                    EXISTS (SELECT 1 FROM tessera_refresh_tokens r \
                             WHERE r.session_id = s.id AND r.revoked_at IS NULL) \
                      AS \"has_live_token!: bool\" \
             FROM tessera_sessions s WHERE s.id = $1",
            id,
        )
        .fetch_optional(&mut **tx)
        .await?
        else {
            return Ok(None);
        };
        Ok(Some(SessionRow {
            id: r.id,
            subject: r.subject,
            jkt: r.jkt,
            state: SessionState {
                revoked_at: optional_time(r.revoked_at)?,
                absolute_expires_at: time(r.absolute_expires_at)?,
                last_refreshed_at: time(r.last_refreshed_at)?,
                has_live_token: r.has_live_token,
            },
        }))
    }

    async fn create_session(
        &self,
        tx: &mut Self::Tx,
        session: &NewSession<'_>,
    ) -> Result<(), SqliteStoreError> {
        let browser = session.device.map(|d| d.browser.as_str());
        let os = session.device.map(|d| d.os.as_str());
        let now = micros(session.now);
        let absolute = micros(session.absolute_expires_at);
        sqlx::query!(
            "INSERT INTO tessera_sessions \
                 (id, subject, jkt, device_browser, device_os, created_at, \
                  absolute_expires_at, last_refreshed_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $6)",
            session.id,
            session.subject,
            session.jkt,
            browser,
            os,
            now,
            absolute,
        )
        .execute(&mut **tx)
        .await?;
        Ok(())
    }

    async fn insert_token(
        &self,
        tx: &mut Self::Tx,
        token: &NewToken<'_>,
    ) -> Result<(), SqliteStoreError> {
        let expires = micros(token.expires_at);
        sqlx::query!(
            "INSERT INTO tessera_refresh_tokens (id, session_id, token_hash, expires_at) \
             VALUES ($1, $2, $3, $4)",
            token.id,
            token.session,
            token.hash,
            expires,
        )
        .execute(&mut **tx)
        .await?;
        Ok(())
    }

    async fn rotate(
        &self,
        tx: &mut Self::Tx,
        old: Uuid,
        successor: &NewToken<'_>,
        now: OffsetDateTime,
    ) -> Result<bool, SqliteStoreError> {
        let at = micros(now);
        let revoked = sqlx::query!(
            "UPDATE tessera_refresh_tokens SET revoked_at = $3, replaced_by = $2 \
             WHERE id = $1 AND revoked_at IS NULL",
            old,
            successor.id,
            at,
        )
        .execute(&mut **tx)
        .await?
        .rows_affected();
        if revoked != 1 {
            return Ok(false);
        }
        self.insert_token(tx, successor).await?;
        touch(tx, successor.session, now).await?;
        Ok(true)
    }

    async fn collapse(
        &self,
        tx: &mut Self::Tx,
        successor: &NewToken<'_>,
        now: OffsetDateTime,
    ) -> Result<(), SqliteStoreError> {
        // No successor link on these: one of them read as rotated could be recovered in turn.
        revoke_tokens(tx, successor.session, now).await?;
        self.insert_token(tx, successor).await?;
        touch(tx, successor.session, now).await
    }

    async fn end_session(
        &self,
        tx: &mut Self::Tx,
        id: Uuid,
        reason: &EndReason,
        now: OffsetDateTime,
    ) -> Result<bool, SqliteStoreError> {
        let at = micros(now);
        let reason = reason.as_str();
        let ended = sqlx::query!(
            "UPDATE tessera_sessions SET revoked_at = $2, revoked_reason = $3, \
                 revoked_stamp = CAST(unixepoch('subsec') * 1000000 AS INTEGER) \
             WHERE id = $1 AND revoked_at IS NULL",
            id,
            at,
            reason,
        )
        .execute(&mut **tx)
        .await?
        .rows_affected();
        revoke_tokens(tx, id, now).await?;
        Ok(ended == 1)
    }

    async fn end_all(
        &self,
        tx: &mut Self::Tx,
        subject: &str,
        reason: &EndReason,
        now: OffsetDateTime,
    ) -> Result<Vec<Uuid>, SqliteStoreError> {
        let live = sqlx::query_scalar!(
            "SELECT id AS \"id: Uuid\" FROM tessera_sessions \
             WHERE subject = $1 AND revoked_at IS NULL",
            subject,
        )
        .fetch_all(&mut **tx)
        .await?;
        for id in &live {
            self.end_session(tx, *id, reason, now).await?;
        }
        // Every outstanding access token of the subject becomes stale, not only the sessions'
        // refresh tokens.
        self.bump_epoch(tx, subject).await?;
        Ok(live)
    }

    async fn list(
        &self,
        tx: &mut Self::Tx,
        subject: &str,
        now: OffsetDateTime,
    ) -> Result<Vec<SessionInfo>, SqliteStoreError> {
        let now = micros(now);
        let rows = sqlx::query!(
            "SELECT s.id AS \"id!: Uuid\", s.created_at AS \"created_at!\", \
                    s.last_refreshed_at AS \"last_refreshed_at!\", \
                    s.absolute_expires_at AS \"absolute_expires_at!\", \
                    min(s.absolute_expires_at, max(t.expires_at)) AS \"renewable_until!: i64\", \
                    s.device_browser, s.device_os \
             FROM tessera_sessions s \
             JOIN tessera_refresh_tokens t \
               ON t.session_id = s.id AND t.revoked_at IS NULL AND t.expires_at > $2 \
             WHERE s.subject = $1 AND s.revoked_at IS NULL AND s.absolute_expires_at > $2 \
             GROUP BY s.id \
             ORDER BY s.created_at DESC",
            subject,
            now,
        )
        .fetch_all(&mut **tx)
        .await?;
        rows.into_iter()
            .map(|r| {
                Ok(SessionInfo {
                    id: r.id,
                    created_at: time(r.created_at)?,
                    last_refreshed_at: time(r.last_refreshed_at)?,
                    absolute_expires_at: time(r.absolute_expires_at)?,
                    renewable_until: time(r.renewable_until)?,
                    device: device(r.device_browser, r.device_os),
                })
            })
            .collect()
    }
}

async fn touch(
    tx: &mut Transaction<'static, Sqlite>,
    session: Uuid,
    now: OffsetDateTime,
) -> Result<(), SqliteStoreError> {
    let at = micros(now);
    sqlx::query!(
        "UPDATE tessera_sessions SET last_refreshed_at = $2 WHERE id = $1",
        session,
        at,
    )
    .execute(&mut **tx)
    .await?;
    Ok(())
}

async fn revoke_tokens(
    tx: &mut Transaction<'static, Sqlite>,
    session: Uuid,
    now: OffsetDateTime,
) -> Result<(), SqliteStoreError> {
    let at = micros(now);
    sqlx::query!(
        "UPDATE tessera_refresh_tokens SET revoked_at = $2 \
         WHERE session_id = $1 AND revoked_at IS NULL",
        session,
        at,
    )
    .execute(&mut **tx)
    .await?;
    Ok(())
}
