//! SQLx-based persistence for `TankoVault`: the connection pool, the embedded migration set,
//! and the repository layer.

pub mod error;
pub mod pool;
pub mod repo;
pub mod restrictions;

pub use error::{DbError, DbResult};
pub use pool::{
    MIGRATOR, MigrationLock, PoolSettings, begin, begin_with_statement_timeout, commit, connect,
    connect_with, lock_migrations, migrate, reset,
};
pub use restrictions::Restrictions;
pub use sqlx::{PgExecutor, PgPool, PgTransaction};
