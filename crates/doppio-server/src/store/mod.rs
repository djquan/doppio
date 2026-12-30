//! SQLite behind one writer and a few readers. Nothing here blocks the async runtime.

mod accounts;
mod backup;
mod contents;
mod documents;
mod edit_time;
mod feed_rules;
mod feeds;
mod files;
mod highlights;
mod kindle;
mod mailboxes;
mod pages;
mod retention;
mod saving;
mod search;
mod subscriptions;
mod sync;
mod tags;
mod text;
mod tx;

use std::fs::OpenOptions;
use std::io::ErrorKind;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use rusqlite::{Connection, OpenFlags, OptionalExtension, TransactionBehavior};
use tokio::sync::Semaphore;

use crate::error::{Error, Result};

pub use accounts::*;
pub use backup::*;
pub use contents::*;
pub use documents::*;
pub use edit_time::EditTime;
pub use feed_rules::{feed_rules, save_feed_rules};
pub use feeds::*;
pub use files::*;
pub use highlights::*;
pub use kindle::*;
pub use mailboxes::*;
pub use pages::*;
pub use retention::*;
pub use saving::*;
pub use search::*;
pub use subscriptions::*;
pub use sync::*;
pub use tags::TagChange;
pub use text::{Keyset, Page};
pub use tx::WriteTx;

const MIGRATIONS: &[&str] = &[
    include_str!("../../migrations/0001_initial.sql"),
    include_str!("../../migrations/0002_read_only_tokens.sql"),
    include_str!("../../migrations/0003_files.sql"),
    include_str!("../../migrations/0004_newsletters.sql"),
    include_str!("../../migrations/0005_review.sql"),
    include_str!("../../migrations/0006_kindle.sql"),
    include_str!("../../migrations/0007_obsolete_page_fetches.sql"),
    include_str!("../../migrations/0008_search_candidates.sql"),
    include_str!("../../migrations/0009_tag_edits.sql"),
    include_str!("../../migrations/0010_reading_position.sql"),
    include_str!("../../migrations/0011_feed_rules.sql"),
    include_str!("../../migrations/0012_article_progress.sql"),
    include_str!("../../migrations/0013_review_intervals.sql"),
    include_str!("../../migrations/0014_early_edits.sql"),
    include_str!("../../migrations/0015_note_edits.sql"),
    include_str!("../../migrations/0016_reading_peaks.sql"),
];

const READERS: usize = 4;

#[derive(Clone)]
pub struct Store {
    inner: Arc<Inner>,
}

struct Inner {
    readers: Mutex<Vec<Connection>>,
    /// Dropped after the readers. The last connection to close folds the write-ahead log into
    /// the database file, and a read-only one cannot.
    writer: Mutex<Connection>,
    permits: Arc<Semaphore>,
    path: PathBuf,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// More than there are, so that a loop over many rows compiles each of its statements once.
const CACHED_STATEMENTS: usize = 128;

impl Store {
    /// Opens the database, creating and migrating it if needed. A copy of it goes to `backups`
    /// before it is migrated.
    pub fn open(path: &Path, backups: &Path) -> Result<Self> {
        Self::open_at(path, backups, MIGRATIONS)
    }

    fn open_at(path: &Path, backups: &Path, migrations: &[&str]) -> Result<Self> {
        // SQLite takes the permissions of the database for its WAL and shared memory.
        if let Err(err) = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(path)
            && err.kind() != ErrorKind::AlreadyExists
        {
            return Err(Error::internal(format!(
                "cannot create the database: {err}"
            )));
        }
        let mut writer = Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )?;
        writer.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = FULL;
             PRAGMA temp_store = MEMORY;
             PRAGMA busy_timeout = 5000;",
        )?;
        migrate(&mut writer, path, backups, migrations)?;
        skip_revisions(&mut writer)?;
        writer.set_prepared_statement_cache_capacity(CACHED_STATEMENTS);

        let readers = (0..READERS)
            .map(|_| open_reader(path))
            .collect::<Result<Vec<_>>>()?;
        Ok(Self {
            inner: Arc::new(Inner {
                writer: Mutex::new(writer),
                readers: Mutex::new(readers),
                permits: Arc::new(Semaphore::new(READERS)),
                path: path.to_owned(),
            }),
        })
    }

    pub fn path(&self) -> &Path {
        &self.inner.path
    }

    /// Runs `f` on a reader, in one transaction, so everything it sees is one snapshot.
    pub async fn read<T, F>(&self, f: F) -> Result<T>
    where
        T: Send + 'static,
        F: FnOnce(&Connection) -> Result<T> + Send + 'static,
    {
        let inner = Arc::clone(&self.inner);
        let permit = Arc::clone(&inner.permits)
            .acquire_owned()
            .await
            .map_err(|_| Error::internal("the store is closed"))?;
        tokio::task::spawn_blocking(move || {
            let _permit = permit;
            let idle = lock(&inner.readers).pop();
            // A reader is missing only when an earlier read panicked and took it along.
            let mut conn = match idle {
                Some(conn) => conn,
                None => open_reader(&inner.path)?,
            };
            let result = read_in_transaction(&mut conn, f);
            lock(&inner.readers).push(conn);
            result
        })
        .await
        .map_err(|_| Error::internal("a database task panicked"))?
    }

    /// Runs `f` in the one write transaction. It commits if `f` succeeds and rolls back if not.
    pub async fn write<T, F>(&self, f: F) -> Result<T>
    where
        T: Send + 'static,
        F: FnOnce(&mut WriteTx<'_>) -> Result<T> + Send + 'static,
    {
        let inner = Arc::clone(&self.inner);
        tokio::task::spawn_blocking(move || {
            let mut conn = lock(&inner.writer);
            let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let mut tx = WriteTx::new(tx);
            let value = f(&mut tx)?;
            tx.into_inner().commit()?;
            Ok(value)
        })
        .await
        .map_err(|_| Error::internal("a database task panicked"))?
    }
}

fn read_in_transaction<T>(
    conn: &mut Connection,
    f: impl FnOnce(&Connection) -> Result<T>,
) -> Result<T> {
    let tx = conn.transaction()?;
    let value = f(&tx)?;
    tx.commit()?;
    Ok(value)
}

fn open_reader(path: &Path) -> Result<Connection> {
    let conn = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    conn.execute_batch(
        "PRAGMA busy_timeout = 5000;
         PRAGMA cache_size = -32768;
         PRAGMA temp_store = MEMORY;
         PRAGMA query_only = ON;",
    )?;
    conn.set_prepared_statement_cache_capacity(CACHED_STATEMENTS);
    Ok(conn)
}

/// Brings the database to the newest version, one transaction for each step, and leaves foreign
/// keys enforced. They are off meanwhile, because SQLite can change most of a table only by making
/// it anew, and dropping the old one would delete every row that refers to it.
fn migrate(conn: &mut Connection, path: &Path, backups: &Path, migrations: &[&str]) -> Result<()> {
    let version: i64 = conn.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    let version = usize::try_from(version).unwrap_or(usize::MAX);
    if version > migrations.len() {
        return Err(Error::internal(format!(
            "the database is at version {version}, newer than this binary knows ({})",
            migrations.len()
        )));
    }
    if (1..migrations.len()).contains(&version) {
        let backup = back_up_before_upgrade(path, backups, version)?;
        tracing::info!(from = version, to = migrations.len(), backup = %backup.display(), "upgrading the database");
    }
    conn.execute_batch("PRAGMA foreign_keys = OFF")?;
    for (index, sql) in migrations.iter().enumerate().skip(version) {
        let number = index + 1;
        let mut tx = WriteTx::new(conn.transaction()?);
        tx.conn().execute_batch(sql)?;
        if number == 7 {
            pages::finish_abandoned_fetches(&mut tx)?;
        }
        let tx = tx.into_inner();
        let broken: Option<String> = tx
            .query_row("PRAGMA foreign_key_check", [], |row| row.get(0))
            .optional()?;
        if let Some(table) = broken {
            return Err(Error::internal(format!(
                "migration {number} leaves rows in {table} that refer to nothing"
            )));
        }
        tx.execute_batch(&format!("PRAGMA user_version = {number}"))?;
        tx.commit()?;
    }
    conn.execute_batch("PRAGMA foreign_keys = ON")?;
    Ok(())
}

/// Moves every user's counter ahead by a random step and records the gap. Two runs that start
/// from the same backup then hand out different revisions, so `sync_page` can tell a device
/// that saw the other one.
fn skip_revisions(conn: &mut Connection) -> Result<()> {
    let mut bytes = [0u8; 4];
    getrandom::fill(&mut bytes).map_err(|err| Error::internal(err.to_string()))?;
    let step = i64::from(u32::from_le_bytes(bytes)) + 2;
    let tx = conn.transaction()?;
    tx.execute(
        "INSERT INTO revision_gaps (user_id, after, until) SELECT id, rev, rev + ?1 FROM users",
        [step],
    )?;
    tx.execute("UPDATE users SET rev = rev + ?1", [step])?;
    contents::reserve_content_ids(&tx, step)?;
    tx.commit()?;
    Ok(())
}

/// The plan SQLite chooses for a statement, one line per step. Tests use it to check indexes.
pub fn explain(conn: &Connection, sql: &str, params: impl rusqlite::Params) -> Result<Vec<String>> {
    let mut stmt = conn.prepare(&format!("EXPLAIN QUERY PLAN {sql}"))?;
    let rows = stmt.query_map(params, |row| row.get::<_, String>(3))?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

#[cfg(test)]
mod tests;
