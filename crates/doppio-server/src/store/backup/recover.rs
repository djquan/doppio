use std::fs::{self, File, OpenOptions};
use std::io::{BufWriter, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

use rusqlite::{Connection, OptionalExtension, params};
use uuid::Uuid;

use super::{checked_database, io_error, stage::in_new_directory};
use crate::api::types::{Document, DocumentKind, DocumentSource};
use crate::error::{Error, Result};
use crate::store::documents::{DOCUMENT_COLUMNS, read_document};
use crate::store::highlights::{HIGHLIGHT_COLUMNS, highlight_from_row};
use crate::store::{contents, text::uuid_col};

fn library(snapshot: &Path, username: &str) -> Result<(Connection, usize, Uuid)> {
    let (db, version) = checked_database(snapshot)?;
    let user = db
        .query_row(
            "SELECT id FROM users WHERE username = ?1",
            [username],
            |row| uuid_col(row, 0),
        )
        .optional()?
        .ok_or_else(Error::not_found)?;
    Ok((db, version, user))
}

/// Keep even the titles out of terminal output. A person can find an id without
/// having to open the database or knowing the original article URL.
pub fn list_backup_articles(snapshot: &Path, username: &str, destination: &Path) -> Result<usize> {
    let (db, _, user) = library(snapshot, username)?;
    let mut stmt = db.prepare(
        "SELECT d.id, d.title, (SELECT count(*) FROM highlights h
          WHERE h.user_id = ?1 AND h.document_id = d.id AND h.deleted_at IS NULL)
         FROM documents d WHERE d.user_id = ?1 AND d.deleted_at IS NULL
         ORDER BY d.sort_at DESC, d.id DESC",
    )?;
    let rows = stmt.query_map([user.to_string()], |row| {
        Ok(serde_json::json!({
            "id": uuid_col(row, 0)?,
            "title": row.get::<_, String>(1)?,
            "highlights": row.get::<_, i64>(2)?,
        }))
    })?;
    in_new_directory(destination, || {
        write_rows(destination, "articles.json", rows)
    })
}

/// Extract one person's article without opening the live library or starting a restore.
/// An unrelated missing original must not prevent recovery of this person's notes.
pub fn recover_article(
    snapshot: &Path,
    files: Option<&Path>,
    username: &str,
    id: Uuid,
    destination: &Path,
) -> Result<usize> {
    let (db, version, user) = library(snapshot, username)?;
    let columns = if version < 10 {
        DOCUMENT_COLUMNS
            .replace("d.position_content_id", "NULL")
            .replace("d.position_offset", "NULL")
    } else {
        DOCUMENT_COLUMNS.to_owned()
    };
    let doc = read_document(&db, user, id, &columns)?.ok_or_else(Error::not_found)?;
    let text = contents::text_of(&db, doc.content_id)?.ok_or_else(Error::not_found)?;
    in_new_directory(destination, || {
        if version >= 3
            && let Some(files) = files
        {
            recover_original(&db, user, &doc, files, destination)?;
        }
        write_file(destination, "article.txt", |out| {
            out.write_all(text.as_bytes())
        })?;
        write_file(destination, "document.json", |out| {
            serde_json::to_writer_pretty(out, &doc)?;
            Ok(())
        })?;
        recover_highlights(&db, version, user, id, destination)
    })
}

fn write_file(
    dir: &Path,
    name: &str,
    write: impl FnOnce(&mut File) -> std::io::Result<()>,
) -> Result<()> {
    let mut file = private_file(dir, name)?;
    write(&mut file)
        .and_then(|()| file.sync_all())
        .map_err(|err| io_error("write the recovered article", &err))
}

fn private_file(dir: &Path, name: &str) -> Result<File> {
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(dir.join(name))
        .map_err(|err| io_error("create a private recovery file", &err))
}

fn recover_highlights(
    db: &Connection,
    version: usize,
    user: Uuid,
    id: Uuid,
    dir: &Path,
) -> Result<usize> {
    let mut columns = HIGHLIGHT_COLUMNS.to_owned();
    if version < 5 {
        columns = columns.replace("h.reviewed_at", "NULL");
    }
    if version < 13 {
        columns = columns.replace("h.review_interval_days", "NULL");
    }
    let mut stmt = db.prepare(&format!(
        "SELECT {columns} FROM highlights h
         WHERE h.user_id = ?1 AND h.document_id = ?2 AND h.deleted_at IS NULL
         ORDER BY h.highlighted_at, h.id"
    ))?;
    let rows = stmt.query_map(
        params![user.to_string(), id.to_string()],
        highlight_from_row,
    )?;
    write_rows(dir, "highlights.json", rows)
}

fn write_rows<T: serde::Serialize>(
    dir: &Path,
    name: &str,
    rows: impl Iterator<Item = rusqlite::Result<T>>,
) -> Result<usize> {
    let failed = |err: std::io::Error| io_error("write recovery records", &err);
    let mut out = BufWriter::new(private_file(dir, name)?);
    out.write_all(b"[").map_err(failed)?;
    let mut count = 0;
    for row in rows {
        if count != 0 {
            out.write_all(b",\n").map_err(failed)?;
        }
        serde_json::to_writer(&mut out, &row?).map_err(|err| failed(err.into()))?;
        count += 1;
    }
    out.write_all(b"]\n")
        .and_then(|()| out.flush())
        .and_then(|()| out.get_ref().sync_all())
        .map_err(failed)?;
    Ok(count)
}

fn recover_original(
    db: &Connection,
    user: Uuid,
    doc: &Document,
    files: &Path,
    dir: &Path,
) -> Result<()> {
    let file = db
        .query_row(
            "SELECT f.sha256, f.size, f.kind FROM files f JOIN documents d ON d.id = f.document_id
         WHERE d.id = ?1 AND d.user_id = ?2 AND d.deleted_at IS NULL",
            params![doc.id.to_string(), user.to_string()],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, i64>(1)?,
                    row.get::<_, String>(2)?,
                ))
            },
        )
        .optional()?;
    if let Some((hash, size, kind)) = file {
        let name = match kind.as_str() {
            "pdf" => "original.pdf",
            "epub" => "original.epub",
            _ => return Err(Error::internal("unknown original file type")),
        };
        let size =
            u64::try_from(size).map_err(|_| Error::internal("invalid original file size"))?;
        crate::files::stage_original(files, dir, &hash, size)?;
        fs::rename(dir.join(hash), dir.join(name))
            .map_err(|err| io_error("name the recovered original", &err))?;
    } else if doc.source == DocumentSource::File
        || doc.kind == DocumentKind::Pdf
        || (doc.kind == DocumentKind::Book && doc.source != DocumentSource::Kindle)
    {
        return Err(Error::internal("the document has no original file record"));
    }
    Ok(())
}
