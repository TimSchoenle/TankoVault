//! A fresh, migrated SQLite database file per test.

use sqlx::SqlitePool;
use sqlx::sqlite::SqlitePoolOptions;
use uuid::Uuid;

/// A pool on a new database file in the temporary directory, migrated.
pub(crate) async fn fresh_pool() -> SqlitePool {
    let path = std::env::temp_dir().join(format!("tessera-test-{}.db", Uuid::new_v4().simple()));
    let pool = SqlitePoolOptions::new()
        .max_connections(8)
        .connect_with(tessera_sqlite::connect_options(path))
        .await
        .expect("open the test database");
    tessera_sqlite::migrate(&pool).await.expect("migrate");
    pool
}
