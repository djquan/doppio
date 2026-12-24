use rusqlite::{Connection, OptionalExtension, params};
use uuid::Uuid;

use super::tx::WriteTx;
use crate::api::types::Millis;
use crate::error::{Error, Result};

/// A body, as the sanitizer made it. A row never changes after this.
pub struct NewContent<'a> {
    pub title: &'a str,
    pub html: &'a str,
    pub text: &'a str,
    pub word_count: i64,
}

fn last_content_id(conn: &Connection) -> Result<i64> {
    Ok(conn
        .prepare_cached(
            "SELECT max(COALESCE((SELECT max(id) FROM contents), 0),
                        COALESCE((SELECT CAST(value AS INTEGER) FROM meta WHERE key = 'content_id_floor'), 0))",
        )?
        .query_row([], |row| row.get(0))?)
}

/// Offline readers use the id to decide whether their cached text still matches. Remember the
/// largest id before cleanup, and skip ahead on startup as we do for revisions after a restore.
pub(super) fn reserve_content_ids(conn: &Connection, step: i64) -> Result<()> {
    let floor = last_content_id(conn)? + step;
    conn.execute(
        "INSERT INTO meta (key, value) VALUES ('content_id_floor', ?1)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value WHERE value <> excluded.value",
        [floor.to_string().into_bytes()],
    )?;
    Ok(())
}

pub fn insert_content(tx: &mut WriteTx<'_>, content: &NewContent<'_>, now: Millis) -> Result<i64> {
    let id = last_content_id(tx.conn())? + 1;
    tx.conn()
        .prepare_cached(
            "INSERT INTO contents (id, title, html, text, word_count, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        )?
        .execute(params![
            id,
            content.title,
            content.html,
            content.text,
            content.word_count,
            now
        ])?;
    Ok(id)
}

/// The id of the body of one of the user's documents.
pub fn document_content_id(conn: &Connection, user_id: Uuid, id: Uuid) -> Result<Option<i64>> {
    Ok(conn
        .query_row(
            "SELECT content_id FROM documents WHERE id = ?1 AND user_id = ?2 AND deleted_at IS NULL",
            params![id.to_string(), user_id.to_string()],
            |row| row.get(0),
        )
        .optional()?)
}

pub fn content_html(conn: &Connection, content_id: i64) -> Result<Option<String>> {
    Ok(conn
        .query_row(
            "SELECT html FROM contents WHERE id = ?1",
            [content_id],
            |row| row.get(0),
        )
        .optional()?)
}

pub(super) fn text_of(conn: &Connection, content_id: i64) -> Result<Option<String>> {
    Ok(conn
        .query_row(
            "SELECT text FROM contents WHERE id = ?1",
            [content_id],
            |row| row.get(0),
        )
        .optional()?)
}

/// The one body with no text. Pending pages and deleted documents point at it, so a body
/// nothing reads can be removed.
pub fn empty_content(tx: &mut WriteTx<'_>, now: Millis) -> Result<i64> {
    let known: Option<i64> = tx
        .conn()
        .query_row(
            "SELECT CAST(value AS INTEGER) FROM meta WHERE key = 'empty_content'",
            [],
            |row| row.get(0),
        )
        .optional()?;
    if let Some(id) = known {
        return Ok(id);
    }
    let id = insert_content(
        tx,
        &NewContent {
            title: "",
            html: "",
            text: "",
            word_count: 0,
        },
        now,
    )?;
    tx.conn().execute(
        "INSERT INTO meta (key, value) VALUES ('empty_content', ?1)",
        [id.to_string().into_bytes()],
    )?;
    Ok(id)
}

pub fn text_len(conn: &Connection, content_id: i64) -> Result<usize> {
    Ok(conn
        .query_row(
            "SELECT length(text) FROM contents WHERE id = ?1",
            [content_id],
            |row| row.get::<_, i64>(0),
        )
        .optional()?
        .map_or(0, |len| usize::try_from(len).unwrap_or(0)))
}

/// The key that signs image addresses. Made once, on first use, and kept in `meta`.
pub fn image_key(tx: &mut WriteTx<'_>) -> Result<[u8; 32]> {
    let mut fresh = [0u8; 32];
    getrandom::fill(&mut fresh).map_err(|_| Error::internal("no randomness available"))?;
    tx.conn().execute(
        "INSERT OR IGNORE INTO meta (key, value) VALUES ('image_key', ?1)",
        [fresh.to_vec()],
    )?;
    let stored: Vec<u8> = tx.conn().query_row(
        "SELECT value FROM meta WHERE key = 'image_key'",
        [],
        |row| row.get(0),
    )?;
    stored
        .try_into()
        .map_err(|_| Error::internal("the stored image key has the wrong length"))
}
