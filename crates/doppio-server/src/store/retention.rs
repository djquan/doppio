//! Keeping the database from growing without end.

use rusqlite::params;

use super::contents::empty_content;
use super::documents::delete_document_in;
use super::tx::WriteTx;
use crate::api::types::Millis;
use crate::error::Result;

pub const BATCH: usize = 500;

fn batch() -> i64 {
    i64::try_from(BATCH).unwrap_or(500)
}

/// Deletes feed documents that arrived before `cutoff` and that nobody highlighted, tagged,
/// or moved out of `feed`. Each becomes a tombstone, so every client drops it. Returns how
/// many were deleted.
pub fn expire_feed_documents(tx: &mut WriteTx<'_>, cutoff: Millis, now: Millis) -> Result<usize> {
    let due: Vec<(String, String)> = {
        let mut stmt = tx.conn().prepare(
            "SELECT d.id, d.user_id FROM documents d
             WHERE d.deleted_at IS NULL AND d.location = 'feed' AND d.tags = '[]'
               AND d.created_at < ?1
               AND NOT EXISTS (SELECT 1 FROM highlights h
                               WHERE h.document_id = d.id AND h.deleted_at IS NULL)
             LIMIT ?2",
        )?;
        stmt.query_map(params![cutoff, batch()], |row| {
            Ok((row.get(0)?, row.get(1)?))
        })?
        .collect::<std::result::Result<_, _>>()?
    };
    for (id, user) in &due {
        delete_document_in(tx, user, id, now, false)?;
    }
    Ok(due.len())
}

/// Frees the bodies of entries that no live document shows, once they are old or nobody follows
/// the feed. The entry itself stays, so a poll does not make it again, unless nobody follows
/// the feed and nobody deleted the entry. The mails of a sender that was muted are kept until they
/// are old, because no poll could bring them back. Returns how many entries changed.
pub fn compact_entries(tx: &mut WriteTx<'_>, cutoff: Option<Millis>, now: Millis) -> Result<usize> {
    let empty = empty_content(tx, now)?;
    tx.conn().execute(
        "UPDATE feeds SET etag = NULL, last_modified = NULL
         WHERE (etag IS NOT NULL OR last_modified IS NOT NULL)
           AND NOT EXISTS (SELECT 1 FROM subscriptions s
                           WHERE s.feed_id = feeds.id AND s.deleted_at IS NULL)",
        [],
    )?;
    let orphaned = tx.conn().execute(
        "DELETE FROM feed_entries WHERE id IN (
            SELECT e.id FROM feed_entries e
            WHERE NOT EXISTS (SELECT 1 FROM subscriptions s
                              WHERE s.feed_id = e.feed_id AND s.deleted_at IS NULL)
              AND NOT EXISTS (SELECT 1 FROM feeds f
                              WHERE f.id = e.feed_id AND f.mailbox_id IS NOT NULL)
              AND NOT EXISTS (SELECT 1 FROM documents d
                              WHERE d.feed_entry_id = e.id AND d.released = 0)
            LIMIT ?1)",
        [batch()],
    )?;
    let aged = tx.conn().execute(
        "UPDATE feed_entries SET content_id = ?1 WHERE id IN (
            SELECT e.id FROM feed_entries e
            WHERE e.content_id <> ?1
              AND (e.created_at < ?2
                   OR NOT EXISTS (SELECT 1 FROM subscriptions s
                                  WHERE s.feed_id = e.feed_id AND s.deleted_at IS NULL)
                      AND NOT EXISTS (SELECT 1 FROM feeds f
                                      WHERE f.id = e.feed_id AND f.mailbox_id IS NOT NULL))
              AND NOT EXISTS (SELECT 1 FROM documents d
                              WHERE d.feed_entry_id = e.id AND d.deleted_at IS NULL)
            LIMIT ?3)",
        params![empty, cutoff, batch()],
    )?;
    Ok(orphaned + aged)
}

/// Removes bodies that no document, entry or highlight refers to. Returns how many.
pub fn delete_unreferenced_contents(tx: &mut WriteTx<'_>) -> Result<usize> {
    Ok(tx.conn().execute(
        "DELETE FROM contents WHERE id IN (
            SELECT c.id FROM contents c
            WHERE c.id <> COALESCE((SELECT CAST(value AS INTEGER) FROM meta WHERE key = 'empty_content'), -1)
              AND NOT EXISTS (SELECT 1 FROM documents d WHERE d.content_id = c.id)
              AND NOT EXISTS (SELECT 1 FROM feed_entries e WHERE e.content_id = c.id)
              AND NOT EXISTS (SELECT 1 FROM highlights h WHERE h.content_id = c.id)
            LIMIT ?1)",
        [batch()],
    )?)
}
