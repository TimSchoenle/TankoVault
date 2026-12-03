//! The `DPoP` replay guard over SQLite.

use crate::micros;
use sqlx::SqlitePool;
use tessera_core::dpop::ReplayGuard;
use time::OffsetDateTime;

/// Claims proofs in `tessera_dpop_jti`, shared by every process on the database.
#[derive(Debug, Clone)]
pub struct SqliteReplayGuard {
    pool: SqlitePool,
}

impl SqliteReplayGuard {
    /// A guard on `pool`.
    #[must_use]
    pub fn new(pool: SqlitePool) -> Self {
        Self { pool }
    }

    /// Deletes claims that have expired, returning how many.
    ///
    /// # Errors
    /// The database's error.
    pub async fn prune(&self, now: OffsetDateTime) -> Result<u64, sqlx::Error> {
        let now = micros(now);
        Ok(
            sqlx::query!("DELETE FROM tessera_dpop_jti WHERE expires_at <= $1", now)
                .execute(&self.pool)
                .await?
                .rows_affected(),
        )
    }
}

impl ReplayGuard for SqliteReplayGuard {
    type Error = sqlx::Error;

    async fn claim(&self, key: [u8; 32], expires_at: OffsetDateTime) -> Result<bool, sqlx::Error> {
        let key = &key[..];
        let expires_at = micros(expires_at);
        let inserted = sqlx::query!(
            "INSERT OR IGNORE INTO tessera_dpop_jti (key, expires_at) VALUES ($1, $2)",
            key,
            expires_at,
        )
        .execute(&self.pool)
        .await?
        .rows_affected();
        Ok(inserted == 1)
    }
}
