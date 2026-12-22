//! Shared feeds and their entries. The server's own endpoints never write these; the poller will.

use rusqlite::params;

use super::tx::WriteTx;
use crate::api::types::Millis;
use crate::error::Result;

/// The feed at `url`, made if it is new.
pub fn upsert_feed(
    tx: &mut WriteTx<'_>,
    url: &str,
    title: &str,
    site_url: Option<&str>,
    now: Millis,
) -> Result<i64> {
    Ok(tx.conn().query_row(
        "INSERT INTO feeds (url, title, site_url, next_poll_at) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT (url) DO UPDATE SET url = url RETURNING id",
        params![url, title, site_url, now],
        |row| row.get(0),
    )?)
}

pub struct NewFeedEntry<'a> {
    pub feed_id: i64,
    pub guid: &'a str,
    pub url: Option<&'a str>,
    pub title: &'a str,
    pub excerpt: &'a str,
    pub published_at: Option<Millis>,
    pub content_id: i64,
}

pub fn insert_feed_entry(
    tx: &mut WriteTx<'_>,
    entry: &NewFeedEntry<'_>,
    now: Millis,
) -> Result<i64> {
    tx.conn().execute(
        "INSERT INTO feed_entries
            (feed_id, guid, fingerprint, url, title, excerpt, published_at, content_id, created_at)
         VALUES (?1, ?2, x'', ?3, ?4, ?5, ?6, ?7, ?8)",
        params![
            entry.feed_id,
            entry.guid,
            entry.url,
            entry.title,
            entry.excerpt,
            entry.published_at,
            entry.content_id,
            now
        ],
    )?;
    Ok(tx.conn().last_insert_rowid())
}

/// Records a failed poll, so a subscription shows its problem.
pub fn record_feed_failure(tx: &mut WriteTx<'_>, feed_id: i64, error: &str) -> Result<()> {
    tx.conn().execute(
        "UPDATE feeds SET failures = failures + 1, last_error = ?2 WHERE id = ?1",
        params![feed_id, error],
    )?;
    Ok(())
}
