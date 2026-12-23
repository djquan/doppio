//! Copies of the database, whole and consistent, made while it is in use.

use std::fs::{self, File, OpenOptions};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use rusqlite::{Connection, OpenFlags};

use crate::api::types::Millis;
use crate::error::{Error, Result};

/// How many daily copies stay. Those made before an upgrade are never removed.
const DAILY: usize = 14;
const OVERDUE: Duration = Duration::from_secs(3 * 24 * 60 * 60);

fn day(now: Millis) -> Result<String> {
    let time = jiff::Timestamp::from_millisecond(now)
        .map_err(|err| Error::internal(format!("the clock is off: {err}")))?;
    Ok(time.strftime("%Y-%m-%d").to_string())
}

fn daily_path(dir: &Path, now: Millis) -> Result<PathBuf> {
    Ok(dir.join(format!("doppio-{}.db", day(now)?)))
}

/// The daily copies, oldest first.
fn dailies(dir: &Path) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .and_then(|name| name.strip_prefix("doppio-")?.strip_suffix(".db"))
                .is_some_and(|day| day.parse::<jiff::civil::Date>().is_ok())
        })
        .collect();
    found.sort();
    found
}

pub fn daily_backup_is_due(dir: &Path, now: Millis) -> bool {
    daily_path(dir, now).is_ok_and(|path| !path.exists())
}

/// Copies the database for today and removes the oldest daily copies.
pub fn back_up_daily(database: &Path, dir: &Path, now: Millis) -> Result<()> {
    copy_to(database, &daily_path(dir, now)?)?;
    let today = daily_path(dir, now)?;
    let mut kept = dailies(dir);
    // A copy with a later date was made while the clock was ahead. It must not push out new ones.
    kept.retain(|path| *path <= today);
    for old in &kept[..kept.len().saturating_sub(DAILY)] {
        fs::remove_file(old).map_err(|err| io_error("remove an old backup", &err))?;
    }
    Ok(())
}

/// The way back from a migration. It is made anew when an upgrade is tried again, because the
/// older version may have run in between.
pub fn back_up_before_upgrade(database: &Path, dir: &Path, version: usize) -> Result<PathBuf> {
    let now = Millis::try_from(
        SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis(),
    )
    .unwrap_or(Millis::MAX);
    let to = dir.join(format!("before-upgrade-from-{version}-{}.db", day(now)?));
    copy_to(database, &to)?;
    Ok(to)
}

/// True if no daily copy was made for days, though there was a database to copy. Making them must be
/// failing then. Not every file system knows when the database was made.
pub fn backups_are_overdue(dir: &Path, database_made: Option<SystemTime>) -> bool {
    let recent = |time: SystemTime| time.elapsed().is_ok_and(|age| age <= OVERDUE);
    let copies = dailies(dir);
    if copies.is_empty() {
        return database_made.is_some_and(|made| !recent(made));
    }
    let copied = copies
        .iter()
        .filter_map(|copy| copy.metadata().ok()?.modified().ok())
        .any(recent);
    !copied && !database_made.is_some_and(recent)
}

/// Makes the directory and proves that files can be stored in it.
pub fn prepare_backup_dir(dir: &Path) -> Result<()> {
    let probe = dir.join("doppio-probe.part");
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(dir)
        .and_then(|()| fs::write(&probe, "probe"))
        .and_then(|()| fs::remove_file(&probe))
        .map_err(|err| io_error(&format!("store backups in {}", dir.display()), &err))
}

/// A file with the final name is always a complete copy that was read back. An unfinished one
/// does not stay, because it may be what fills the disk.
fn copy_to(database: &Path, to: &Path) -> Result<()> {
    let dir = to
        .parent()
        .ok_or_else(|| Error::internal("a backup needs a directory"))?;
    prepare_backup_dir(dir)?;
    remove_unfinished(dir);
    let copied = write_copy(database, dir, to);
    if copied.is_err() {
        remove_unfinished(dir);
    }
    copied
}

fn remove_unfinished(dir: &Path) {
    for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if (name.starts_with("doppio-") || name.starts_with("before-upgrade-"))
            && (name.ends_with(".part") || name.ends_with(".part-journal"))
            && let Err(err) = fs::remove_file(entry.path())
        {
            tracing::warn!(%err, "an unfinished backup could not be removed");
        }
    }
}

fn write_copy(database: &Path, dir: &Path, to: &Path) -> Result<()> {
    let part = to.with_extension("part");
    // It holds password hashes, so nobody else may read it, not even while it is written.
    OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(&part)
        .map_err(|err| io_error("write a backup", &err))?;

    let target = part
        .to_str()
        .ok_or_else(|| Error::internal("the backup directory is not valid UTF-8"))?;
    let source = Connection::open_with_flags(database, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    source.execute_batch("PRAGMA busy_timeout = 5000; PRAGMA temp_store = MEMORY;")?;
    source.execute("VACUUM INTO ?1", [target])?;
    drop(source);

    let copy = Connection::open_with_flags(&part, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let verdict: String = copy.query_row("PRAGMA quick_check(1)", [], |row| row.get(0))?;
    drop(copy);
    if verdict != "ok" {
        return Err(Error::internal(format!("the backup is damaged: {verdict}")));
    }

    let synced = |path: &Path| File::open(path).and_then(|file| file.sync_all());
    synced(&part)
        .and_then(|()| fs::rename(&part, to))
        .and_then(|()| synced(dir))
        .map_err(|err| io_error("store a backup", &err))
}

fn io_error(what: &str, err: &std::io::Error) -> Error {
    Error::internal(format!("cannot {what}: {err}"))
}
