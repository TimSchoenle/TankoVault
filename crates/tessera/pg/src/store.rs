//! [`Store`] over Postgres.

use sqlx::{PgPool, Postgres, Transaction};
use tessera_core::{
    BrowserFamily, DeviceLabel, EndReason, NewSession, NewToken, OsFamily, SessionInfo, SessionRow,
    SessionState, Store, TokenRow, TokenState,
};
use time::OffsetDateTime;
use uuid::Uuid;

/// A storage failure.
#[derive(Debug, thiserror::Error)]
pub enum PgStoreError {
    /// The database refused or failed.
    #[error("tessera storage query failed")]
    Sqlx(#[from] sqlx::Error),
    /// A stored value this crate never writes.
    #[error("tessera storage holds an unexpected value: {0}")]
    Corrupt(&'static str),
}

/// The session store, on a pool whose database has run [`crate::migrate`].
#[derive(Debug, Clone)]
pub struct PgStore {
    pool: PgPool,
}

impl PgStore {
    /// A store on `pool`.
    #[must_use]
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    /// The pool, for a host that runs its own statements in the same transactions.
    #[must_use]
    pub fn pool(&self) -> &PgPool {
        &self.pool
    }

    /// Deletes what can no longer change any answer: sessions that ended or passed their absolute
    /// limit before `before`, with their tokens, and refresh tokens revoked or expired before it.
    /// Returns how many sessions and tokens went.
    ///
    /// Choose `before` at least one access-token lifetime ago: an ended session's access tokens
    /// are refused by its row until they expire. A token pruned while its session lives was
    /// already useless: a replay of it finds no row and is refused, which is what reuse detection
    /// would have ended in.
    ///
    /// # Errors
    /// The database's error.
    pub async fn prune(&self, before: OffsetDateTime) -> Result<(u64, u64), PgStoreError> {
        let sessions = sqlx::query!(
            "DELETE FROM tessera.sessions \
              WHERE revoked_at < $1 OR absolute_expires_at < $1",
            before,
        )
        .execute(&self.pool)
        .await?
        .rows_affected();
        let tokens = sqlx::query!(
            "DELETE FROM tessera.refresh_tokens \
              WHERE revoked_at < $1 OR expires_at < $1",
            before,
        )
        .execute(&self.pool)
        .await?
        .rows_affected();
        Ok((sessions, tokens))
    }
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

impl Store for PgStore {
    type Tx = Transaction<'static, Postgres>;
    type Error = PgStoreError;

    async fn begin(&self) -> Result<Self::Tx, PgStoreError> {
        Ok(self.pool.begin().await?)
    }

    async fn commit(&self, tx: Self::Tx) -> Result<(), PgStoreError> {
        Ok(tx.commit().await?)
    }

    async fn lock_subject(&self, tx: &mut Self::Tx, subject: &str) -> Result<i64, PgStoreError> {
        sqlx::query!(
            "INSERT INTO tessera.subject_epochs (subject) VALUES ($1) ON CONFLICT DO NOTHING",
            subject,
        )
        .execute(&mut **tx)
        .await?;
        // `bump_epoch` updates this same row, so a bump waits for this lock and every token
        // minted under it is stale the moment the bump commits.
        let epoch = sqlx::query_scalar!(
            "SELECT epoch FROM tessera.subject_epochs WHERE subject = $1 FOR NO KEY UPDATE",
            subject,
        )
        .fetch_one(&mut **tx)
        .await?;
        Ok(epoch)
    }

    async fn epoch(&self, tx: &mut Self::Tx, subject: &str) -> Result<i64, PgStoreError> {
        Ok(sqlx::query_scalar!(
            "SELECT coalesce((SELECT epoch FROM tessera.subject_epochs WHERE subject = $1), 1) \
             AS \"epoch!\"",
            subject,
        )
        .fetch_one(&mut **tx)
        .await?)
    }

    async fn find_token(
        &self,
        tx: &mut Self::Tx,
        hash: &str,
    ) -> Result<Option<TokenRow>, PgStoreError> {
        let row = sqlx::query!(
            "SELECT t.id, t.session_id, s.subject, t.revoked_at, t.replaced_by, t.expires_at, \
                    EXISTS (SELECT 1 FROM tessera.refresh_tokens n \
                             WHERE n.id = t.replaced_by AND n.revoked_at IS NULL) \
                      AS \"successor_live!\" \
             FROM tessera.refresh_tokens t JOIN tessera.sessions s ON s.id = t.session_id \
             WHERE t.token_hash = $1",
            hash,
        )
        .fetch_optional(&mut **tx)
        .await?;
        Ok(row.map(|r| TokenRow {
            id: r.id,
            session: r.session_id,
            subject: r.subject,
            state: TokenState {
                revoked_at: r.revoked_at,
                replaced_by: r.replaced_by,
                successor_live: r.successor_live,
                expires_at: r.expires_at,
            },
        }))
    }

    async fn session(
        &self,
        tx: &mut Self::Tx,
        id: Uuid,
    ) -> Result<Option<SessionRow>, PgStoreError> {
        let row = sqlx::query!(
            "SELECT s.id, s.subject, s.jkt, s.revoked_at, s.absolute_expires_at, \
                    s.last_refreshed_at, \
                    EXISTS (SELECT 1 FROM tessera.refresh_tokens r \
                             WHERE r.session_id = s.id AND r.revoked_at IS NULL) \
                      AS \"has_live_token!\" \
             FROM tessera.sessions s WHERE s.id = $1",
            id,
        )
        .fetch_optional(&mut **tx)
        .await?;
        Ok(row.map(|r| SessionRow {
            id: r.id,
            subject: r.subject,
            jkt: r.jkt,
            state: SessionState {
                revoked_at: r.revoked_at,
                absolute_expires_at: r.absolute_expires_at,
                last_refreshed_at: r.last_refreshed_at,
                has_live_token: r.has_live_token,
            },
        }))
    }

    async fn create_session(
        &self,
        tx: &mut Self::Tx,
        session: &NewSession<'_>,
    ) -> Result<(), PgStoreError> {
        sqlx::query!(
            "INSERT INTO tessera.sessions \
                 (id, subject, jkt, device_browser, device_os, created_at, \
                  absolute_expires_at, last_refreshed_at) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $6)",
            session.id,
            session.subject,
            session.jkt,
            session.device.map(|d| d.browser.as_str()),
            session.device.map(|d| d.os.as_str()),
            session.now,
            session.absolute_expires_at,
        )
        .execute(&mut **tx)
        .await?;
        Ok(())
    }

    async fn insert_token(
        &self,
        tx: &mut Self::Tx,
        token: &NewToken<'_>,
    ) -> Result<(), PgStoreError> {
        sqlx::query!(
            "INSERT INTO tessera.refresh_tokens (id, session_id, token_hash, expires_at) \
             VALUES ($1, $2, $3, $4)",
            token.id,
            token.session,
            token.hash,
            token.expires_at,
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
    ) -> Result<bool, PgStoreError> {
        let revoked = sqlx::query!(
            "UPDATE tessera.refresh_tokens SET revoked_at = $3, replaced_by = $2 \
             WHERE id = $1 AND revoked_at IS NULL",
            old,
            successor.id,
            now,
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
    ) -> Result<(), PgStoreError> {
        // No successor link on these: one of them read as rotated could be recovered in turn.
        sqlx::query!(
            "UPDATE tessera.refresh_tokens SET revoked_at = $2 \
             WHERE session_id = $1 AND revoked_at IS NULL",
            successor.session,
            now,
        )
        .execute(&mut **tx)
        .await?;
        self.insert_token(tx, successor).await?;
        touch(tx, successor.session, now).await
    }

    async fn end_session(
        &self,
        tx: &mut Self::Tx,
        id: Uuid,
        reason: &EndReason,
        now: OffsetDateTime,
    ) -> Result<bool, PgStoreError> {
        let ended = sqlx::query!(
            "UPDATE tessera.sessions SET revoked_at = $2, revoked_reason = $3 \
             WHERE id = $1 AND revoked_at IS NULL",
            id,
            now,
            reason.as_str(),
        )
        .execute(&mut **tx)
        .await?
        .rows_affected();
        revoke_tokens(tx, &[id], now).await?;
        Ok(ended == 1)
    }

    async fn end_all(
        &self,
        tx: &mut Self::Tx,
        subject: &str,
        reason: &EndReason,
        _now: OffsetDateTime,
    ) -> Result<Vec<Uuid>, PgStoreError> {
        // Read under the subject lock the caller holds, so no session can start or end between
        // this read and the function below.
        let live = sqlx::query_scalar!(
            "SELECT id FROM tessera.sessions WHERE subject = $1 AND revoked_at IS NULL",
            subject,
        )
        .fetch_all(&mut **tx)
        .await?;
        // The SQL function a host's triggers may also call, so both paths end sessions, revoke
        // tokens and bump the epoch identically, at the database's clock.
        let ended = sqlx::query_scalar!(
            "SELECT tessera.end_subject_sessions($1, $2) AS \"ended!\"",
            subject,
            reason.as_str(),
        )
        .fetch_one(&mut **tx)
        .await?;
        if usize::try_from(ended).ok() != Some(live.len()) {
            return Err(PgStoreError::Corrupt(
                "the sessions ended differ from the sessions read under the subject lock",
            ));
        }
        Ok(live)
    }

    async fn list(
        &self,
        tx: &mut Self::Tx,
        subject: &str,
        now: OffsetDateTime,
    ) -> Result<Vec<SessionInfo>, PgStoreError> {
        let rows = sqlx::query!(
            "SELECT s.id, s.created_at, s.last_refreshed_at, s.absolute_expires_at, \
                    least(s.absolute_expires_at, max(t.expires_at)) AS \"renewable_until!\", \
                    s.device_browser, s.device_os \
             FROM tessera.sessions s \
             JOIN tessera.refresh_tokens t \
               ON t.session_id = s.id AND t.revoked_at IS NULL AND t.expires_at > $2 \
             WHERE s.subject = $1 AND s.revoked_at IS NULL AND s.absolute_expires_at > $2 \
             GROUP BY s.id \
             ORDER BY s.created_at DESC",
            subject,
            now,
        )
        .fetch_all(&mut **tx)
        .await?;
        Ok(rows
            .into_iter()
            .map(|r| SessionInfo {
                id: r.id,
                created_at: r.created_at,
                last_refreshed_at: r.last_refreshed_at,
                absolute_expires_at: r.absolute_expires_at,
                renewable_until: r.renewable_until,
                device: device(r.device_browser, r.device_os),
            })
            .collect())
    }
}

async fn touch(
    tx: &mut Transaction<'static, Postgres>,
    session: Uuid,
    now: OffsetDateTime,
) -> Result<(), PgStoreError> {
    sqlx::query!(
        "UPDATE tessera.sessions SET last_refreshed_at = $2 WHERE id = $1",
        session,
        now,
    )
    .execute(&mut **tx)
    .await?;
    Ok(())
}

async fn revoke_tokens(
    tx: &mut Transaction<'static, Postgres>,
    sessions: &[Uuid],
    now: OffsetDateTime,
) -> Result<(), PgStoreError> {
    sqlx::query!(
        "UPDATE tessera.refresh_tokens SET revoked_at = $2 \
         WHERE session_id = ANY($1) AND revoked_at IS NULL",
        sessions,
        now,
    )
    .execute(&mut **tx)
    .await?;
    Ok(())
}
