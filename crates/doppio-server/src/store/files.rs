//! Which file a document was read from, and where its text is on the pages.

use std::collections::HashSet;

use doppio_ingest::pdf;
use rusqlite::{Connection, OptionalExtension, params};
use uuid::Uuid;

use super::pages::PageBody;
use super::text::Text;
use super::tx::WriteTx;
use crate::api::types::{DocumentKind, Millis};
use crate::error::{Error, Result};
use crate::files::{FileKind, KeptFile};

/// A stored file and what it says.
#[derive(Debug)]
pub struct FileBody {
    pub file: KeptFile,
    /// What the person or the site calls it.
    pub name: Option<String>,
    pub body: PageBody,
    /// Only a PDF has pages.
    pub pages: Option<Vec<pdf::Page>>,
}

impl FileBody {
    pub fn document_kind(&self) -> DocumentKind {
        match self.file.kind {
            FileKind::Pdf => DocumentKind::Pdf,
            FileKind::Epub => DocumentKind::Book,
        }
    }
}

/// The file of a live document and its name, whoever's it is.
pub fn file_of(conn: &Connection, id: Uuid) -> Result<Option<(KeptFile, Option<String>)>> {
    let found: Option<(String, String, i64, Option<String>)> = conn
        .query_row(
            "SELECT f.kind, f.sha256, f.size, f.name FROM files f
             JOIN documents d ON d.id = f.document_id
             WHERE d.id = ?1 AND d.deleted_at IS NULL",
            [id.to_string()],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .optional()?;
    found
        .map(|(kind, sha256, size, name)| {
            let kind = FileKind::parse(&kind)
                .ok_or_else(|| Error::internal("a stored file has an unknown kind"))?;
            Ok((KeptFile { kind, sha256, size }, name))
        })
        .transpose()
}

/// Whether one of the user's documents was read from this file.
pub fn has_file(conn: &Connection, user_id: Uuid, sha256: &str) -> Result<bool> {
    Ok(document_with(conn, &user_id.to_string(), sha256)?.is_some())
}

/// The user's oldest live document that was read from this file.
pub(super) fn document_with(conn: &Connection, user: &str, sha256: &str) -> Result<Option<String>> {
    Ok(conn
        .prepare_cached(
            "SELECT d.id FROM files f JOIN documents d ON d.id = f.document_id
             WHERE f.sha256 = ?1 AND d.user_id = ?2 AND d.deleted_at IS NULL
             ORDER BY d.created_at, d.id LIMIT 1",
        )?
        .query_row(params![sha256, user], |row| row.get(0))
        .optional()?)
}

/// The hash of the file that this document was read from, deleted or not.
pub(super) fn hash_of(conn: &Connection, document: &str) -> Result<Option<String>> {
    Ok(conn
        .query_row(
            "SELECT sha256 FROM files WHERE document_id = ?1",
            [document],
            |row| row.get(0),
        )
        .optional()?)
}

pub fn page_layouts(conn: &Connection, content_id: i64) -> Result<Option<Vec<pdf::Page>>> {
    let pages: Option<String> = conn
        .query_row(
            "SELECT pages FROM page_layouts WHERE content_id = ?1",
            [content_id],
            |row| row.get(0),
        )
        .optional()?;
    pages
        .map(|pages| {
            serde_json::from_str(&pages)
                .map_err(|err| Error::internal(format!("a stored layout is damaged: {err}")))
        })
        .transpose()
}

/// Records where the body of `document` came from: a file, or `None` for the web.
pub(super) fn set_file(
    tx: &mut WriteTx<'_>,
    document: &str,
    content_id: i64,
    from: Option<&FileBody>,
) -> Result<()> {
    tx.conn()
        .execute("DELETE FROM files WHERE document_id = ?1", [document])?;
    let Some(from) = from else {
        return Ok(());
    };
    tx.conn().execute(
        "INSERT INTO files (document_id, kind, sha256, size, name) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![
            document,
            from.file.kind.as_str(),
            from.file.sha256,
            from.file.size,
            from.name
        ],
    )?;
    if let Some(pages) = &from.pages {
        let pages = serde_json::to_string(pages)
            .map_err(|err| Error::internal(format!("a layout could not be stored: {err}")))?;
        tx.conn().execute(
            "INSERT INTO page_layouts (content_id, pages) VALUES (?1, ?2)",
            params![content_id, pages],
        )?;
    }
    Ok(())
}

/// The files that a document needs, or did until `cutoff`.
pub fn wanted_files(conn: &Connection, cutoff: Millis) -> Result<HashSet<String>> {
    let mut stmt = conn.prepare(
        "SELECT DISTINCT f.sha256 FROM files f JOIN documents d ON d.id = f.document_id
         WHERE d.deleted_at IS NULL OR d.deleted_at >= ?1",
    )?;
    let rows = stmt.query_map([cutoff], |row| row.get(0))?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}
