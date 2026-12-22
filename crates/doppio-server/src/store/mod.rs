//! SQLite behind one writer and a few readers. Nothing here blocks the async runtime.

mod accounts;
mod contents;
mod documents;
mod feeds;
mod highlights;
mod pages;
mod retention;
mod saving;
mod search;
mod subscriptions;
mod sync;
mod text;
mod tx;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use rusqlite::{Connection, OpenFlags, TransactionBehavior};
use tokio::sync::Semaphore;

use crate::error::{Error, Result};

pub use accounts::*;
pub use contents::*;
pub use documents::*;
pub use feeds::*;
pub use highlights::*;
pub use pages::*;
pub use retention::*;
pub use saving::*;
pub use search::*;
pub use subscriptions::*;
pub use sync::*;
pub use text::{Keyset, Page};
pub use tx::WriteTx;

const MIGRATIONS: &[&str] = &[include_str!("../../migrations/0001_initial.sql")];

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

impl Store {
    /// Opens the database, creating and migrating it if needed.
    pub fn open(path: &Path) -> Result<Self> {
        let mut writer = Connection::open(path)?;
        writer.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = FULL;
             PRAGMA foreign_keys = ON;
             PRAGMA temp_store = MEMORY;
             PRAGMA busy_timeout = 5000;",
        )?;
        migrate(&mut writer)?;
        skip_revisions(&mut writer)?;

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
    Ok(conn)
}

fn migrate(conn: &mut Connection) -> Result<()> {
    let version: i64 = conn.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    let version = usize::try_from(version).unwrap_or(usize::MAX);
    if version > MIGRATIONS.len() {
        return Err(Error::internal(format!(
            "the database is at version {version}, newer than this binary knows ({})",
            MIGRATIONS.len()
        )));
    }
    for (index, sql) in MIGRATIONS.iter().enumerate().skip(version) {
        let tx = conn.transaction()?;
        tx.execute_batch(sql)?;
        tx.execute_batch(&format!("PRAGMA user_version = {}", index + 1))?;
        tx.commit()?;
    }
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
mod tests {
    use super::*;

    #[tokio::test]
    async fn no_connection_needs_a_place_for_temporary_files() {
        let dir = std::env::temp_dir().join(format!("doppio-store-{}", uuid::Uuid::now_v7()));
        std::fs::create_dir_all(&dir).expect("a temp dir");
        let store = Store::open(&dir.join("doppio.db")).expect("a store");
        let setting = |conn: &Connection| -> Result<i64> {
            Ok(conn.query_row("PRAGMA temp_store", [], |row| row.get(0))?)
        };
        let memory = 2;
        assert_eq!(store.read(setting).await.expect("a read"), memory);
        let writer = store.write(move |tx| setting(tx.conn())).await;
        assert_eq!(
            writer.expect("a write"),
            memory,
            "the container's root is read-only"
        );
        drop(store);
        std::fs::remove_dir_all(&dir).expect("the temp dir removed");
    }

    #[tokio::test]
    async fn reads_keep_working_after_more_of_them_panicked_than_there_are_readers() {
        let dir = std::env::temp_dir().join(format!("doppio-store-{}", uuid::Uuid::now_v7()));
        std::fs::create_dir_all(&dir).expect("a temp dir");
        let store = Store::open(&dir.join("doppio.db")).expect("a store");
        for _ in 0..=READERS {
            let outcome = store.read::<(), _>(|_| panic!("a bug in a query")).await;
            assert!(outcome.is_err());
        }
        let users = store
            .read(|conn| {
                Ok(conn.query_row("SELECT count(*) FROM users", [], |r| r.get::<_, i64>(0))?)
            })
            .await
            .expect("a working read");
        assert_eq!(users, 0);
        drop(store);
        std::fs::remove_dir_all(&dir).expect("the temp dir removed");
    }
}
