use rusqlite::{Connection, OptionalExtension, params};
use uuid::Uuid;

use super::tx::WriteTx;
use crate::api::types::Millis;
use crate::error::Result;

/// A body, as the sanitizer made it. A row never changes after this.
pub struct NewContent<'a> {
    pub title: &'a str,
    pub html: &'a str,
    pub text: &'a str,
    pub word_count: i64,
}

pub fn insert_content(tx: &mut WriteTx<'_>, content: &NewContent<'_>, now: Millis) -> Result<i64> {
    tx.conn().execute(
        "INSERT INTO contents (title, html, text, word_count, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![content.title, content.html, content.text, content.word_count, now],
    )?;
    Ok(tx.conn().last_insert_rowid())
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
