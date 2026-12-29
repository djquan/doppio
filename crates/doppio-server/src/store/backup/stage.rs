use std::fs::{self, File, OpenOptions};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::Path;

use super::{check_snapshot, io_error, standalone, verify_backup};
use crate::error::Result;
use crate::store::Store;

/// Leave the original snapshot bytes and exactly the originals needed for a restore.
/// Only a new directory can be staged. A failed run never cleans up an existing one.
pub fn stage_backup(snapshot: &Path, files: &Path, destination: &Path) -> Result<usize> {
    standalone(snapshot)?;
    in_new_directory(destination, || stage(snapshot, files, destination))
}

pub(super) fn in_new_directory<T>(
    destination: &Path,
    write: impl FnOnce() -> Result<T>,
) -> Result<T> {
    fs::DirBuilder::new()
        .mode(0o700)
        .create(destination)
        .map_err(|err| io_error("create a new staging directory", &err))?;
    let result = write().and_then(|output| {
        File::open(destination)
            .and_then(|dir| dir.sync_all())
            .map_err(|err| io_error("finish the private directory", &err))?;
        Ok(output)
    });
    if result.is_err() {
        fs::remove_dir_all(destination)
            .map_err(|err| io_error("remove the incomplete private staging directory", &err))?;
    }
    result
}

fn private_copy(from: &Path, to: &Path) -> std::io::Result<()> {
    let mut source = File::open(from)?;
    let mut copy = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(to)?;
    std::io::copy(&mut source, &mut copy)?;
    copy.sync_all()
}

fn stage(snapshot: &Path, files: &Path, destination: &Path) -> Result<usize> {
    let originals = destination.join("files");
    let scratch = destination.join("rehearsal");
    let staged = destination.join("snapshot.part");
    let trial = scratch.join("trial.db");
    for dir in [&originals, &scratch] {
        fs::DirBuilder::new()
            .mode(0o700)
            .create(dir)
            .map_err(|err| io_error("prepare a private restore", &err))?;
    }
    private_copy(snapshot, &staged).map_err(|err| io_error("stage the snapshot", &err))?;
    let count = check_snapshot(&staged, |name, size| {
        crate::files::stage_original(files, &originals, name, size)
    })?;

    // Opening a store migrates older snapshots and advances sync counters. Only the
    // rehearsal copy may change. No server, page fetcher or mailbox worker runs here.
    private_copy(&staged, &trial)
        .map_err(|err| io_error("copy the staged snapshot for a trial", &err))?;
    drop(Store::open(&trial, &scratch)?);
    let conn = rusqlite::Connection::open(&trial)?;
    conn.execute_batch("PRAGMA journal_mode = DELETE;")?;
    drop(conn);
    verify_backup(&trial, &originals)?;
    fs::remove_dir_all(&scratch).map_err(|err| io_error("remove the rehearsal", &err))?;
    fs::rename(&staged, destination.join("doppio.db"))
        .map_err(|err| io_error("finish the staged backup", &err))?;
    Ok(count)
}
