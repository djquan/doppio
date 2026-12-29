//! Copies of the database, whole and consistent, made while it is in use.

use std::collections::{BTreeSet, HashMap};
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use rusqlite::{Connection, OpenFlags};

use crate::api::types::Millis;
use crate::error::{Error, Result};

mod recover;
mod stage;
pub use recover::{list_backup_articles, recover_article};
pub use stage::stage_backup;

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

fn is_day(text: &str) -> bool {
    text.len() == 10 && text.parse::<jiff::civil::Date>().is_ok()
}

fn is_snapshot(path: &Path) -> bool {
    path.symlink_metadata().is_ok_and(|meta| meta.is_file()) && open_snapshot(path).is_ok()
}

// Reading the schema catches a truncated database without scanning every page on a health check.
fn open_snapshot(path: &Path) -> Result<Connection> {
    let copy = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    check_tables(&copy)?;
    Ok(copy)
}

fn check_tables(copy: &Connection) -> Result<()> {
    let tables: i64 = copy.query_row(
        "SELECT count(*) FROM sqlite_schema
         WHERE type = 'table' AND name IN ('users', 'documents', 'highlights')",
        [],
        |row| row.get(0),
    )?;
    if tables != 3 {
        return Err(Error::internal("the backup is missing library tables"));
    }
    Ok(())
}

// SQLite can report a clean database even when an entire table or trigger has disappeared.
// Build the expected layout separately so an old backup stays at its original version.
fn check_schema(copy: &Connection, version: usize) -> Result<()> {
    let reference = Connection::open_in_memory()?;
    reference.execute_batch("PRAGMA foreign_keys = OFF")?;
    for sql in &super::MIGRATIONS[..version] {
        reference.execute_batch(sql)?;
    }
    let required = schema_entries(&reference)?;
    let found = schema_entries(copy)?;
    if let Some((kind, table, name, _)) = required.difference(&found).next() {
        return Err(Error::internal(format!(
            "the snapshot schema is missing or has an incompatible {kind} {table}.{name}"
        )));
    }
    // A version number that went backwards could otherwise skip checking originals.
    if version < super::MIGRATIONS.len() {
        for sql in &super::MIGRATIONS[version..] {
            reference.execute_batch(sql)?;
        }
        if schema_entries(&reference)?
            .difference(&required)
            .any(|entry| found.contains(entry))
        {
            return Err(Error::internal(
                "the snapshot schema contains changes from a newer version",
            ));
        }
    }
    Ok(())
}

fn schema_entries(db: &Connection) -> Result<BTreeSet<(String, String, String, String)>> {
    let mut entries = db.prepare(
        "SELECT 'column', t.name, c.name, c.type
         FROM pragma_table_list AS t JOIN pragma_table_xinfo(t.name, 'main') AS c
         WHERE t.schema = 'main' AND t.type IN ('table', 'virtual') AND t.name NOT GLOB 'sqlite_*'
         UNION ALL
         SELECT type, tbl_name, name, '' FROM sqlite_schema
         WHERE type IN ('index', 'trigger') AND sql IS NOT NULL",
    )?;
    let rows = entries.query_map([], |row| {
        Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Check a standalone snapshot without migrating it or creating SQLite side files.
pub fn verify_backup(snapshot: &Path, files: &Path) -> Result<usize> {
    check_snapshot(snapshot, |name, size| {
        crate::files::verify_original(files, name, size)
    })
}

pub(crate) fn verify_daily_backup(
    dir: &Path,
    now: Millis,
    files: &crate::files::FileShelf,
) -> Result<usize> {
    check_snapshot(&daily_path(dir, now)?, |name, size| {
        files.check_backup(name, size)
    })
}

fn standalone(snapshot: &Path) -> Result<()> {
    if !snapshot.symlink_metadata().is_ok_and(|m| m.is_file()) {
        return Err(Error::internal("expected a regular snapshot file"));
    }
    for suffix in ["-wal", "-shm", "-journal"] {
        let mut side = snapshot.as_os_str().to_owned();
        side.push(suffix);
        if !matches!(fs::symlink_metadata(side), Err(e) if e.kind() == std::io::ErrorKind::NotFound)
        {
            return Err(Error::internal(
                "expected a standalone snapshot without SQLite side files",
            ));
        }
    }
    Ok(())
}

fn checked_database(snapshot: &Path) -> Result<(Connection, usize)> {
    standalone(snapshot)?;
    let absolute =
        std::path::absolute(snapshot).map_err(|err| io_error("locate the snapshot", &err))?;
    let mut uri =
        url::Url::from_file_path(absolute).map_err(|_| Error::internal("invalid snapshot path"))?;
    uri.set_query(Some("immutable=1"));
    let copy = Connection::open_with_flags(
        uri.as_str(),
        OpenFlags::SQLITE_OPEN_READ_ONLY
            | OpenFlags::SQLITE_OPEN_URI
            | OpenFlags::SQLITE_OPEN_NOFOLLOW,
    )?;
    copy.execute_batch("PRAGMA trusted_schema = OFF; PRAGMA temp_store = MEMORY;")?;
    check_tables(&copy)?;
    let version: i64 = copy.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if !(1..=super::MIGRATIONS.len() as i64).contains(&version) {
        return Err(Error::internal("unsupported snapshot version"));
    }
    if copy.query_row("PRAGMA integrity_check(1)", [], |row| {
        row.get::<_, String>(0)
    })? != "ok"
    {
        return Err(Error::internal("SQLite found damage in the snapshot"));
    }
    check_references(&copy)?;
    check_schema(&copy, version as usize)?;
    Ok((copy, version as usize))
}

fn check_snapshot(
    snapshot: &Path,
    mut original: impl FnMut(&str, u64) -> Result<()>,
) -> Result<usize> {
    let (copy, version) = checked_database(snapshot)?;
    if version < 3 {
        return Ok(0);
    }
    let mut checked = HashMap::new();
    let mut owners = copy.prepare("SELECT id FROM users")?;
    let mut originals = copy.prepare(
        "SELECT f.sha256, f.size FROM documents d LEFT JOIN files f ON d.id = f.document_id
         WHERE d.user_id = ?1 AND d.deleted_at IS NULL
           AND (f.document_id IS NOT NULL OR d.source = 'file' OR d.kind = 'pdf'
                OR (d.kind = 'book' AND d.source != 'kindle'))",
    )?;
    for owner in owners.query_map([], |row| row.get::<_, String>(0))? {
        let mut rows = originals.query([owner?])?;
        while let Some(row) = rows.next()? {
            let name = row
                .get::<_, Option<String>>(0)?
                .ok_or_else(|| Error::internal("a document has no original file record"))?;
            let size = u64::try_from(row.get::<_, i64>(1)?)
                .map_err(|_| Error::internal("invalid original file size"))?;
            match checked.get(&name) {
                Some(previous) if *previous != size => {
                    return Err(Error::internal("conflicting sizes for a shared original"));
                }
                Some(_) => continue,
                None => original(&name, size)?,
            }
            checked.insert(name, size);
        }
    }
    Ok(checked.len())
}

fn check_references(copy: &Connection) -> Result<()> {
    if copy.prepare("PRAGMA foreign_key_check")?.exists([])? {
        return Err(Error::internal("the backup has broken foreign keys"));
    }
    Ok(())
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
                .is_some_and(is_day)
        })
        .collect();
    found.sort();
    found
}

pub fn daily_backup_is_due(dir: &Path, now: Millis) -> bool {
    daily_path(dir, now).is_ok_and(|path| !is_snapshot(&path))
}

/// Copies the database for today and removes the oldest daily copies.
pub fn back_up_daily(database: &Path, dir: &Path, now: Millis) -> Result<()> {
    let today = daily_path(dir, now)?;
    copy_to(database, &today)?;
    let mut kept = dailies(dir);
    // A copy with a later date was made while the clock was ahead. It must not push out new ones.
    kept.retain(|path| *path <= today && is_snapshot(path));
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
    let mut found = false;
    for copy in dailies(dir)
        .into_iter()
        .rev()
        .filter(|path| is_snapshot(path))
    {
        found = true;
        if copy
            .metadata()
            .and_then(|meta| meta.modified())
            .is_ok_and(recent)
        {
            return false;
        }
    }
    database_made.map_or(found, |made| !recent(made))
}

/// Makes the directory and proves that files can be stored in it.
pub fn prepare_backup_dir(dir: &Path) -> Result<()> {
    let probe = dir.join(format!(".doppio-probe-{}", uuid::Uuid::now_v7()));
    let check = || {
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(dir)?;
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&probe)?;
        let written = file.write_all(b"probe");
        let removed = fs::remove_file(&probe);
        written.and(removed)
    };
    check().map_err(|err| io_error(&format!("store backups in {}", dir.display()), &err))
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
        let Some(stem) = name
            .strip_suffix(".part")
            .or_else(|| name.strip_suffix(".part-journal"))
        else {
            continue;
        };
        let daily = stem.strip_prefix("doppio-").is_some_and(is_day);
        let upgrade = stem
            .strip_prefix("before-upgrade-from-")
            .and_then(|rest| rest.split_once('-'))
            .is_some_and(|(version, day)| version.parse::<usize>().is_ok() && is_day(day));
        if (daily || upgrade)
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
        .create_new(true)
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

    let copy = open_snapshot(&part)?;
    let verdict: String = copy.query_row("PRAGMA quick_check(1)", [], |row| row.get(0))?;
    if verdict != "ok" {
        return Err(Error::internal(format!("the backup is damaged: {verdict}")));
    }
    check_references(&copy)?;
    drop(copy);

    let synced = |path: &Path| File::open(path).and_then(|file| file.sync_all());
    synced(&part)
        .and_then(|()| fs::rename(&part, to))
        .and_then(|()| synced(dir))
        .map_err(|err| io_error("store a backup", &err))
}

fn io_error(what: &str, err: &std::io::Error) -> Error {
    Error::internal(format!("cannot {what}: {err}"))
}
