//! The shared `DPoP` replay guard over Postgres.

use sqlx::PgPool;
use tessera_core::dpop::ReplayGuard;
use time::OffsetDateTime;

/// Claims proofs in `tessera.dpop_jti`, shared by every instance.
#[derive(Debug, Clone)]
pub struct PgReplayGuard {
    pool: PgPool,
}

impl PgReplayGuard {
    /// A guard on `pool`.
    #[must_use]
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    /// Deletes claims that have expired, returning how many.
    ///
    /// # Errors
    /// The database's error.
    pub async fn prune(&self, now: OffsetDateTime) -> Result<u64, sqlx::Error> {
        Ok(
            sqlx::query!("DELETE FROM tessera.dpop_jti WHERE expires_at <= $1", now)
                .execute(&self.pool)
                .await?
                .rows_affected(),
        )
    }
}

impl ReplayGuard for PgReplayGuard {
    type Error = sqlx::Error;

    async fn claim(&self, key: [u8; 32], expires_at: OffsetDateTime) -> Result<bool, sqlx::Error> {
        let inserted = sqlx::query!(
            "INSERT INTO tessera.dpop_jti (key, expires_at) VALUES ($1, $2) \
             ON CONFLICT (key) DO NOTHING",
            &key[..],
            expires_at,
        )
        .execute(&self.pool)
        .await?
        .rows_affected();
        Ok(inserted == 1)
    }
}
