//! `SqliteStore`: the store in one SQLite file (ADR 0032). The program that a person
//! installs has no database server; the file is the database.
//!
//! This step has the schema and no other port. The PostgreSQL store stays the store of each
//! command until this one has every port.

mod store;
mod values;

use std::path::Path;
use std::time::Duration;

use sqlx::migrate::Migrator;
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePool, SqlitePoolOptions};

use crate::application::ports::{MigrationReport, SchemaStore, StoreError};

/// The migrations under `migrations-sqlite/`, embedded at compile time.
pub static MIGRATOR: Migrator = sqlx::migrate!("./migrations-sqlite");

/// The store in SQLite: one pool behind every store port. A clone shares the pool.
#[derive(Clone)]
pub struct SqliteStore {
    pool: SqlitePool,
}

fn database_error(operation: &'static str, source: sqlx::Error) -> StoreError {
    StoreError::Database {
        operation,
        source: Box::new(source),
    }
}

/// What each connection is opened with: foreign keys are checked, which SQLite does only on
/// request, and a statement waits five seconds for another writer and does not fail at once.
fn options() -> SqliteConnectOptions {
    SqliteConnectOptions::new()
        .foreign_keys(true)
        .busy_timeout(Duration::from_secs(5))
}

impl SqliteStore {
    /// Opens the database in the file at `path` and makes the file when it is not there. The
    /// folder of the file must be there. The journal is a rollback journal that SQLite
    /// deletes after each transaction, so the database is one file when no statement runs,
    /// and a copy of that file is a backup. A write-ahead log would keep the newest rows in
    /// a second file until a connection closes it with care.
    ///
    /// # Errors
    ///
    /// [`StoreError::Database`] with the operation `open` when the file cannot be opened or
    /// made, or is no SQLite database.
    pub async fn open(path: &Path) -> Result<Self, StoreError> {
        let options = options()
            .filename(path)
            .create_if_missing(true)
            .journal_mode(SqliteJournalMode::Delete);
        let pool = SqlitePoolOptions::new()
            .max_connections(4)
            .connect_with(options)
            .await
            .map_err(|source| database_error("open", source))?;
        Ok(Self { pool })
    }

    /// Opens a database in memory, for a test. It has one connection, because each
    /// connection to memory is a database of its own, and it is gone when the store is
    /// dropped.
    ///
    /// # Errors
    ///
    /// [`StoreError::Database`] with the operation `open` when SQLite cannot start.
    pub async fn in_memory() -> Result<Self, StoreError> {
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .idle_timeout(None)
            .max_lifetime(None)
            .connect_with(options().in_memory(true))
            .await
            .map_err(|source| database_error("open", source))?;
        Ok(Self { pool })
    }

    /// Wraps a pool that a test made.
    pub fn from_pool(pool: SqlitePool) -> Self {
        Self { pool }
    }

    /// The connection pool of this store, for a test that reads the schema.
    pub fn pool(&self) -> &SqlitePool {
        &self.pool
    }
}

/// The versions SQLx has recorded as applied, or none when the table does not exist yet.
async fn applied_migrations(pool: &SqlitePool) -> Result<Vec<(i64, String)>, StoreError> {
    let (tables,): (i64,) = sqlx::query_as(
        "select count(*) from sqlite_master where type = 'table' and name = '_sqlx_migrations'",
    )
    .fetch_one(pool)
    .await
    .map_err(|source| database_error("check the migrations table", source))?;
    if tables == 0 {
        return Ok(Vec::new());
    }
    sqlx::query_as::<_, (i64, String)>(
        "select version, description from _sqlx_migrations where success order by version",
    )
    .fetch_all(pool)
    .await
    .map_err(|source| database_error("list applied migrations", source))
}

/// How many rows refer to a row that is not there.
async fn broken_references(connection: &mut sqlx::SqliteConnection) -> Result<usize, StoreError> {
    sqlx::query("pragma foreign_key_check")
        .fetch_all(connection)
        .await
        .map(|rows| rows.len())
        .map_err(|source| database_error("check the references", source))
}

impl SchemaStore for SqliteStore {
    async fn migrate(&self) -> Result<MigrationReport, StoreError> {
        let before = applied_migrations(&self.pool).await?;
        // A migration that makes a table again (0008) drops a table that other tables
        // refer to, and SQLite refuses that while it enforces the references. The switch
        // works only outside a transaction, so it is set on the one connection that runs
        // the migrations, before they start. So no migration can count on a delete that
        // follows a reference. The references that point at no row are counted before and
        // after: a run that made one is an error. One that was there before is not: the
        // migrations are applied by then, and to refuse would refuse each later start.
        let mut connection = self
            .pool
            .acquire()
            .await
            .map_err(|source| database_error("take a connection for the migrations", source))?;
        let broken_before = broken_references(&mut connection).await?;
        sqlx::query("pragma foreign_keys = off")
            .execute(&mut *connection)
            .await
            .map_err(|source| database_error("switch the references off", source))?;
        let ran = MIGRATOR.run(&mut *connection).await;
        let broken_after = broken_references(&mut connection).await;
        // The connection goes back to the pool only when it enforces the references again.
        let enforced = match sqlx::query("pragma foreign_keys = on")
            .execute(&mut *connection)
            .await
        {
            Ok(_) => sqlx::query_as::<_, (i64,)>("pragma foreign_keys")
                .fetch_one(&mut *connection)
                .await
                .map(|(on,)| on == 1),
            Err(error) => Err(error),
        };
        if !matches!(enforced, Ok(true)) {
            // Closed, not given back: a connection that does not enforce the references
            // must not serve a later statement.
            let _closed = connection.close().await;
            return Err(StoreError::Migration(
                "the references could not be enforced again after the migrations".to_owned(),
            ));
        }
        drop(connection);
        ran.map_err(|error| StoreError::Migration(error.to_string()))?;
        let broken_after = broken_after?;
        if broken_after > broken_before {
            return Err(StoreError::Migration(format!(
                "{broken_after} rows refer to a row that is not there after the migrations; \
                 {broken_before} did before them"
            )));
        }
        let after = applied_migrations(&self.pool).await?;
        let applied = after
            .iter()
            .filter(|(version, _)| !before.iter().any(|(known, _)| known == version))
            .map(|(version, description)| format!("{version} {description}"))
            .collect();
        Ok(MigrationReport {
            applied,
            already_applied: before.len(),
        })
    }
}
