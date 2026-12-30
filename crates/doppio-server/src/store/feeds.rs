//! Shared feeds and their entries, and what a poll does to them.

use std::collections::{HashMap, HashSet};

use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::contents::{NewContent, empty_content, insert_content};
use super::documents::{NewDocument, insert_document};
use super::highlights::place_highlights;
use super::pages::set_state;
use super::text::Text;
use super::tx::WriteTx;
use crate::api::types::{ContentState, DocumentKind, DocumentSource, Location, Millis};
use crate::error::Result;

/// A feed that is never polled.
pub const NEVER: Millis = i64::MAX;
/// Nothing is put off for longer than a day.
const FARTHEST: Millis = 2 * 24 * 60 * 60 * 1000;

/// SQL for work whose time in `column` has come at `?1`. A time that is too far away was set while
/// the clock was ahead, and has come too.
pub(super) fn is_due(column: &str) -> String {
    format!("({column} <= ?1 OR {column} > ?1 + {FARTHEST} AND {column} <> {NEVER})")
}
/// What a new subscriber gets of a feed's history.
pub const NEW_SUBSCRIBER_ENTRIES: usize = 50;

/// The feed at `url`, made if it is new. A new feed is due at once.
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

pub fn feed_id_by_url(conn: &Connection, url: &str) -> Result<Option<i64>> {
    Ok(conn
        .query_row("SELECT id FROM feeds WHERE url = ?1", [url], |row| {
            row.get(0)
        })
        .optional()?)
}

/// An entry as a poll prepared it: sanitized, with the list fields worked out.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PreparedEntry {
    pub guid: String,
    /// Of what the feed sent, so an unchanged entry costs no write.
    pub fingerprint: Vec<u8>,
    pub url: Option<String>,
    pub title: String,
    pub author: Option<String>,
    pub image_url: Option<String>,
    pub published_at: Option<Millis>,
    pub excerpt: String,
    pub html: String,
    pub text: String,
    pub word_count: i64,
    /// The body is a teaser, so the entry's page is worth fetching.
    pub teaser: bool,
}

/// What a poll compares the feed with.
pub struct PollBasis {
    /// Of each stored entry, by guid. Empty where the body was cleaned up and is wanted again.
    pub fingerprints: HashMap<String, Vec<u8>>,
    /// The subscriptions that are owed older entries, which this poll will bring.
    pub new_followers: Vec<String>,
}

pub fn poll_basis(conn: &Connection, feed_id: i64) -> Result<PollBasis> {
    let mut stmt = conn.prepare("SELECT guid, fingerprint FROM feed_entries WHERE feed_id = ?1")?;
    let fingerprints = stmt
        .query_map([feed_id], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<std::result::Result<_, _>>()?;
    Ok(PollBasis {
        fingerprints,
        new_followers: new_followers(conn, feed_id)?,
    })
}

fn new_followers(conn: &Connection, feed_id: i64) -> Result<Vec<String>> {
    let mut stmt = conn.prepare(
        "SELECT n.subscription_id FROM new_followers n
         JOIN subscriptions s ON s.id = n.subscription_id WHERE s.feed_id = ?1",
    )?;
    let rows = stmt.query_map([feed_id], |row| row.get(0))?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

#[derive(Debug, Clone)]
pub struct DueFeed {
    pub id: i64,
    pub url: String,
    pub etag: Option<String>,
    pub last_modified: Option<String>,
    pub failures: i64,
}

fn due_feed_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<DueFeed> {
    Ok(DueFeed {
        id: row.get(0)?,
        url: row.get(1)?,
        etag: row.get(2)?,
        last_modified: row.get(3)?,
        failures: row.get(4)?,
    })
}

/// Feeds whose time has come and that someone follows.
pub fn due_feeds(conn: &Connection, now: Millis, limit: usize) -> Result<Vec<DueFeed>> {
    let mut stmt = conn.prepare_cached(&format!(
        "SELECT f.id, f.url, f.etag, f.last_modified, f.failures FROM feeds f
         WHERE {}
           AND EXISTS (SELECT 1 FROM subscriptions s WHERE s.feed_id = f.id AND s.deleted_at IS NULL)
         ORDER BY f.next_poll_at, f.id LIMIT ?2",
        is_due("f.next_poll_at")
    ))?;
    let rows = stmt.query_map(
        params![now, i64::try_from(limit).unwrap_or(i64::MAX)],
        due_feed_from_row,
    )?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

/// Makes a feed due now, as a person's request to refresh it. For a sender of their mailbox that
/// is the mailbox. Returns the subscription, or `None` if the user has no such one.
pub fn request_refresh(
    tx: &mut WriteTx<'_>,
    user_id: Uuid,
    subscription_id: Uuid,
    now: Millis,
) -> Result<Option<crate::api::types::Subscription>> {
    let feed: Option<(i64, bool)> = tx
        .conn()
        .query_row(
            "SELECT f.id, f.mailbox_id IS NOT NULL FROM subscriptions s
             JOIN feeds f ON f.id = s.feed_id
             WHERE s.id = ?1 AND s.user_id = ?2 AND s.deleted_at IS NULL",
            params![subscription_id.to_string(), user_id.to_string()],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    let Some((feed, is_newsletter)) = feed else {
        return Ok(None);
    };
    if is_newsletter {
        super::mailboxes::request_check(tx, user_id, now)?;
    } else {
        tx.conn().execute(
            "UPDATE feeds SET next_poll_at = ?2 WHERE id = ?1",
            params![feed, now],
        )?;
    }
    super::subscriptions::get_subscription(tx.conn(), user_id, subscription_id)
}

/// What one poll found, worked out away from the database.
#[derive(Debug)]
pub enum PollResult {
    Fetched {
        title: Option<String>,
        site_url: Option<String>,
        etag: Option<String>,
        last_modified: Option<String>,
        entries: Vec<PreparedEntry>,
        /// The feed's permanent new address, if the answer came from there.
        moved_to: Option<NewAddress>,
        /// The ones in the `PollBasis`. Someone who followed after that is still owed a full read.
        new_followers: Vec<String>,
        next_poll_at: Millis,
    },
    NotModified {
        etag: Option<String>,
        last_modified: Option<String>,
        next_poll_at: Millis,
    },
    Failed {
        message: String,
        next_poll_at: Millis,
    },
    /// The site says the feed is gone for good.
    Gone { message: String },
}

#[derive(Debug)]
pub struct NewAddress {
    pub url: String,
    /// Of everything the new address sent. Whoever runs the old one can name any address as the new
    /// one, so nothing else that came from the old one counts as the new one's.
    pub guids: HashSet<String>,
}

#[derive(PartialEq, Eq)]
struct FeedView {
    url: String,
    title: String,
    site_url: Option<String>,
    problem: Option<String>,
}

fn feed_view(conn: &Connection, id: i64) -> Result<Option<FeedView>> {
    Ok(conn
        .query_row(
            "SELECT url, title, site_url, failures, last_error FROM feeds WHERE id = ?1",
            [id],
            |row| {
                let failures: i64 = row.get(3)?;
                let last_error: Option<String> = row.get(4)?;
                Ok(FeedView {
                    url: row.get(0)?,
                    title: row.get(1)?,
                    site_url: row.get(2)?,
                    problem: if failures >= 3 { last_error } else { None },
                })
            },
        )
        .optional()?)
}

pub(super) fn live_subscribers(conn: &Connection, feed_id: i64) -> Result<Vec<(Uuid, Uuid)>> {
    let mut stmt = conn.prepare_cached(
        "SELECT id, user_id FROM subscriptions WHERE feed_id = ?1 AND deleted_at IS NULL ORDER BY created_at, id",
    )?;
    let rows = stmt.query_map([feed_id], |row| {
        let sub: String = row.get(0)?;
        let user: String = row.get(1)?;
        Ok((sub, user))
    })?;
    let mut out = Vec::new();
    for row in rows {
        let (sub, user) = row?;
        if let (Ok(sub), Ok(user)) = (Uuid::parse_str(&sub), Uuid::parse_str(&user)) {
            out.push((sub, user));
        }
    }
    Ok(out)
}

/// Applies one poll in one transaction: the feed's own state, its entries, and every
/// subscriber's documents. A subscription whose visible state changed gets a new revision.
pub fn apply_poll(
    tx: &mut WriteTx<'_>,
    feed_id: i64,
    result: PollResult,
    now: Millis,
) -> Result<()> {
    let Some(before) = feed_view(tx.conn(), feed_id)? else {
        return Ok(());
    };
    let moved_to = match &result {
        PollResult::Fetched {
            moved_to: Some(new),
            entries,
            ..
        } if new.url != before.url => Some(relocate_feed(tx, feed_id, new, entries, now)?),
        _ => None,
    };
    let feed_id = moved_to.unwrap_or(feed_id);
    let Some(view_before) = feed_view(tx.conn(), feed_id)? else {
        return Ok(());
    };
    match result {
        PollResult::Fetched {
            title,
            site_url,
            etag,
            last_modified,
            entries,
            new_followers: read_for,
            next_poll_at,
            ..
        } => {
            ingest_entries(tx, feed_id, &entries, now)?;
            tx.conn().execute(
                "UPDATE feeds SET title = COALESCE(?2, title), site_url = COALESCE(?3, site_url),
                    etag = ?4, last_modified = ?5, next_poll_at = ?6, last_polled_at = ?7,
                    failures = 0, last_error = NULL WHERE id = ?1",
                params![
                    feed_id,
                    title,
                    site_url,
                    etag,
                    last_modified,
                    next_poll_at,
                    now
                ],
            )?;
            // This was compared with the entries of the old address, not with these.
            let read_for = if moved_to.is_some() {
                Vec::new()
            } else {
                read_for
            };
            settle_new_followers(tx, &read_for)?;
            if !new_followers(tx.conn(), feed_id)?.is_empty() {
                // Two feeds that keep moving to each other must not be read without a pause.
                let next_poll_at = if moved_to.is_some() {
                    next_poll_at
                } else {
                    now
                };
                tx.conn().execute(
                    "UPDATE feeds SET etag = NULL, last_modified = NULL, next_poll_at = ?2 WHERE id = ?1",
                    params![feed_id, next_poll_at],
                )?;
            }
        }
        PollResult::NotModified {
            etag,
            last_modified,
            next_poll_at,
        } => {
            // Someone can follow while the request is under way. That clears the validators to get
            // the whole feed, so this answer to the old ones must not bring them back.
            let current = tx.conn().execute(
                "UPDATE feeds SET etag = COALESCE(?2, etag), last_modified = COALESCE(?3, last_modified)
                 WHERE id = ?1 AND (etag IS NOT NULL OR last_modified IS NOT NULL)",
                params![feed_id, etag, last_modified],
            )? > 0;
            tx.conn().execute(
                "UPDATE feeds SET next_poll_at = ?2, last_polled_at = ?3, failures = 0,
                    last_error = NULL WHERE id = ?1",
                params![feed_id, next_poll_at, now],
            )?;
            if current {
                let settled = new_followers(tx.conn(), feed_id)?;
                settle_new_followers(tx, &settled)?;
            }
        }
        PollResult::Failed {
            message,
            next_poll_at,
        } => {
            tx.conn().execute(
                "UPDATE feeds SET failures = failures + 1, last_error = ?2, next_poll_at = ?3,
                    last_polled_at = ?4 WHERE id = ?1",
                params![feed_id, message, next_poll_at, now],
            )?;
        }
        PollResult::Gone { message } => {
            tx.conn().execute(
                "UPDATE feeds SET failures = MAX(?4, failures + 1), last_error = ?2, next_poll_at = ?3,
                    last_polled_at = ?5 WHERE id = ?1",
                params![feed_id, message, NEVER, 3, now],
            )?;
        }
    }
    if let Some(after) = feed_view(tx.conn(), feed_id)?
        && after != view_before
    {
        bump_subscriptions(tx, feed_id)?;
    }
    Ok(())
}

fn settle_new_followers(tx: &mut WriteTx<'_>, subscriptions: &[String]) -> Result<()> {
    let mut stmt = tx
        .conn()
        .prepare("DELETE FROM new_followers WHERE subscription_id = ?1")?;
    for subscription in subscriptions {
        stmt.execute([subscription])?;
    }
    Ok(())
}

/// Gives every live subscription of the feed a new revision, so its change reaches clients.
pub(super) fn bump_subscriptions(tx: &mut WriteTx<'_>, feed_id: i64) -> Result<()> {
    for (sub, user) in live_subscribers(tx.conn(), feed_id)? {
        let user = user.to_string();
        let rev = tx.bump(&user)?.get();
        tx.conn().execute(
            "UPDATE subscriptions SET rev = ?2 WHERE id = ?1",
            params![sub.to_string(), rev],
        )?;
    }
    Ok(())
}

/// A feed moved for good. Its subscribers go to the feed at the new address, which is returned.
fn relocate_feed(
    tx: &mut WriteTx<'_>,
    old: i64,
    new: &NewAddress,
    changed: &[PreparedEntry],
    now: Millis,
) -> Result<i64> {
    let target = upsert_feed(tx, &new.url, &new.url, None, now)?;
    move_entries(tx, old, target, &new.guids, changed, now)?;
    for (sub, user) in live_subscribers(tx.conn(), old)? {
        let user_text = user.to_string();
        let sub_text = sub.to_string();
        let existing: Option<String> = tx
            .conn()
            .query_row(
                "SELECT id FROM subscriptions WHERE user_id = ?1 AND feed_id = ?2 AND deleted_at IS NULL",
                params![user_text, target],
                |row| row.get(0),
            )
            .optional()?;
        match existing {
            Some(keep) => {
                let docs: Vec<String> = {
                    let mut stmt = tx.conn().prepare(
                        "SELECT id FROM documents WHERE subscription_id = ?1 AND deleted_at IS NULL",
                    )?;
                    stmt.query_map([&sub_text], |row| row.get(0))?
                        .collect::<std::result::Result<_, _>>()?
                };
                for doc in docs {
                    let rev = tx.bump(&user_text)?.get();
                    tx.conn().execute(
                        "UPDATE documents SET subscription_id = ?2, rev = ?3 WHERE id = ?1",
                        params![doc, keep, rev],
                    )?;
                }
                let rev = tx.bump(&user_text)?.get();
                tx.conn().execute(
                    "UPDATE subscriptions SET deleted_at = ?2, rev = ?3 WHERE id = ?1",
                    params![sub_text, now, rev],
                )?;
            }
            None => {
                let rev = tx.bump(&user_text)?.get();
                tx.conn().execute(
                    "UPDATE subscriptions SET feed_id = ?2, rev = ?3 WHERE id = ?1",
                    params![sub_text, target, rev],
                )?;
                fan_out_existing(tx, target, user, sub, now)?;
            }
        }
    }
    tx.conn().execute(
        "UPDATE feeds SET next_poll_at = ?2 WHERE id = ?1",
        params![old, NEVER],
    )?;
    Ok(target)
}

/// Gives `target` the entries of `old` that it sent itself, so that a document keeps its entry and
/// no poll makes it again. Where `target` has the entry already, the documents move to that one.
/// The next poll finds the others known too, so whoever follows `target` gets them here. The text
/// of the ones that `changed` is not `target`'s, and the poll that is under way replaces it.
fn move_entries(
    tx: &mut WriteTx<'_>,
    old: i64,
    target: i64,
    guids: &HashSet<String>,
    changed: &[PreparedEntry],
    now: Millis,
) -> Result<()> {
    let moving: Vec<(String, String, i64)> = {
        let mut stmt = tx.conn().prepare(
            "SELECT d.id, d.user_id, theirs.id FROM documents d
             JOIN feed_entries ours ON ours.id = d.feed_entry_id
             JOIN feed_entries theirs ON theirs.feed_id = ?2 AND theirs.guid = ours.guid
             WHERE ours.feed_id = ?1 AND d.released = 0
               AND NOT EXISTS (SELECT 1 FROM documents have
                               WHERE have.user_id = d.user_id AND have.feed_entry_id = theirs.id
                                 AND have.released = 0)",
        )?;
        stmt.query_map([old, target], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?))
        })?
        .collect::<std::result::Result<_, _>>()?
    };
    for (doc, user, entry) in moving {
        let rev = tx.bump(&user)?.get();
        tx.conn().execute(
            "UPDATE documents SET feed_entry_id = ?2, rev = ?3 WHERE id = ?1",
            params![doc, entry, rev],
        )?;
        stop_waiting_for_the_old_entry(tx, &user, &doc, entry)?;
    }
    let empty = empty_content(tx, now)?;
    for (sub, user) in live_subscribers(tx.conn(), target)? {
        let since: Millis = tx.conn().query_row(
            "SELECT created_at FROM subscriptions WHERE id = ?1",
            [sub.to_string()],
            |row| row.get(0),
        )?;
        let mut news = stored_entries(tx.conn(), old, empty, since, Some(target), None)?;
        news.retain(|stored| guids.contains(&stored.entry.guid));
        news.truncate(NEW_SUBSCRIBER_ENTRIES);
        give_entries(tx, user, sub, &news, now)?;
    }
    let mut unread = tx
        .conn()
        .prepare("UPDATE feed_entries SET fingerprint = x'' WHERE feed_id = ?1 AND guid = ?2")?;
    for entry in changed {
        unread.execute(params![old, entry.guid])?;
    }
    let mut give = tx.conn().prepare(
        "UPDATE feed_entries SET feed_id = ?2 WHERE feed_id = ?1 AND guid = ?3
           AND NOT EXISTS (SELECT 1 FROM feed_entries WHERE feed_id = ?2 AND guid = ?3)",
    )?;
    for guid in guids {
        give.execute(params![old, target, guid])?;
    }
    Ok(())
}

/// A document that waited for the page of the entry it had would wait forever if nothing fetches
/// one for the entry it has now. It shows what that one has instead, if that is more.
fn stop_waiting_for_the_old_entry(
    tx: &mut WriteTx<'_>,
    user: &str,
    doc: &str,
    entry_id: i64,
) -> Result<()> {
    let found: Option<(i64, i64, String, i64)> = tx
        .conn()
        .query_row(
            "SELECT d.content_id, c.id, c.text, c.word_count
             FROM documents d
             JOIN feed_entries e ON e.id = ?2
             JOIN contents c ON c.id = e.content_id
             WHERE d.id = ?1 AND d.deleted_at IS NULL AND d.content_state = 'pending'
               AND NOT EXISTS (SELECT 1 FROM page_fetches p
                               WHERE p.feed_entry_id = e.id OR p.document_id = d.id)",
            params![doc, entry_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
        )
        .optional()?;
    let Some((shown, stored, text, word_count)) = found else {
        return Ok(());
    };
    set_state(tx, user, doc, ContentState::Ready)?;
    if text.chars().count() <= super::contents::text_len(tx.conn(), shown)?
        || body_is_highlighted(tx.conn(), doc)?
    {
        return Ok(());
    }
    let rev = tx.bump(user)?.get();
    tx.conn().execute(
        "UPDATE documents SET content_id = ?2, word_count = ?3, rev = ?4 WHERE id = ?1",
        params![doc, stored, word_count, rev],
    )?;
    place_highlights(tx, user, doc, stored, &text)
}

struct Known {
    entry_id: i64,
    fingerprint: Vec<u8>,
}

fn known_entry(conn: &Connection, feed_id: i64, guid: &str) -> Result<Option<Known>> {
    Ok(conn
        .prepare_cached(
            "SELECT id, fingerprint FROM feed_entries WHERE feed_id = ?1 AND guid = ?2",
        )?
        .query_row(params![feed_id, guid], |row| {
            Ok(Known {
                entry_id: row.get(0)?,
                fingerprint: row.get(1)?,
            })
        })
        .optional()?)
}

fn has_entries(conn: &Connection, feed_id: i64) -> Result<bool> {
    Ok(conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM feed_entries WHERE feed_id = ?1)",
        [feed_id],
        |row| row.get(0),
    )?)
}

pub(super) fn insert_entry(
    tx: &mut WriteTx<'_>,
    feed_id: i64,
    entry: &PreparedEntry,
    content_id: i64,
    now: Millis,
) -> Result<i64> {
    tx.conn().execute(
        "INSERT INTO feed_entries
            (feed_id, guid, fingerprint, url, title, author, image_url, excerpt, published_at,
             content_id, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
        params![
            feed_id,
            entry.guid,
            entry.fingerprint,
            entry.url,
            entry.title,
            entry.author,
            entry.image_url,
            entry.excerpt,
            entry.published_at,
            content_id,
            now
        ],
    )?;
    Ok(tx.conn().last_insert_rowid())
}

/// The new row has a new id, so a fetch of the entry's earlier address that is still running
/// finds its own gone.
fn queue_entry_page(tx: &mut WriteTx<'_>, entry_id: i64, url: &str, now: Millis) -> Result<()> {
    tx.conn().execute(
        "INSERT INTO page_fetches (feed_entry_id, url, next_attempt_at) VALUES (?1, ?2, ?3)",
        params![entry_id, url, now],
    )?;
    Ok(())
}

pub(super) fn new_content(entry: &PreparedEntry) -> NewContent<'_> {
    NewContent {
        title: &entry.title,
        html: &entry.html,
        text: &entry.text,
        word_count: entry.word_count,
    }
}

/// Whether a highlight is anchored to the body this document shows, so that it must stay.
pub(super) fn body_is_highlighted(conn: &Connection, document_id: &str) -> Result<bool> {
    Ok(conn
        .query_row(
            "SELECT 1 FROM highlights h
             JOIN documents d ON d.id = h.document_id AND d.content_id = h.content_id
             WHERE h.document_id = ?1 AND h.deleted_at IS NULL LIMIT 1",
            [document_id],
            |_| Ok(()),
        )
        .optional()?
        .is_some())
}

struct Follower {
    subscription: Uuid,
    user: Uuid,
    /// How many older entries this person is still owed, if they followed since the last poll.
    room: Option<usize>,
}

fn followers(conn: &Connection, feed_id: i64) -> Result<Vec<Follower>> {
    let mut out = Vec::new();
    for (subscription, user) in live_subscribers(conn, feed_id)? {
        let room: Option<i64> = conn
            .query_row(
                "SELECT room FROM new_followers WHERE subscription_id = ?1",
                [subscription.to_string()],
                |row| row.get(0),
            )
            .optional()?;
        out.push(Follower {
            subscription,
            user,
            room: room.map(|room| usize::try_from(room).unwrap_or(0)),
        });
    }
    Ok(out)
}

/// Whether the person has this entry, or deleted it.
pub(super) fn entry_is_taken(conn: &Connection, user: Uuid, entry_id: i64) -> Result<bool> {
    Ok(conn
        .query_row(
            "SELECT 1 FROM documents WHERE user_id = ?1 AND feed_entry_id = ?2 AND released = 0",
            params![user.to_string(), entry_id],
            |_| Ok(()),
        )
        .optional()?
        .is_some())
}

fn entry_is_shown(conn: &Connection, entry_id: i64) -> Result<bool> {
    Ok(conn
        .query_row(
            "SELECT 1 FROM documents WHERE feed_entry_id = ?1 AND deleted_at IS NULL LIMIT 1",
            [entry_id],
            |_| Ok(()),
        )
        .optional()?
        .is_some())
}

/// An entry a poll brought that some follower may not have yet.
struct Arrival<'a> {
    entry_id: i64,
    content_id: i64,
    entry: &'a PreparedEntry,
    /// It was known, and only its body had been cleaned up. Only new followers are owed it.
    old: bool,
}

fn ingest_entries(
    tx: &mut WriteTx<'_>,
    feed_id: i64,
    entries: &[PreparedEntry],
    now: Millis,
) -> Result<()> {
    let first_read = !has_entries(tx.conn(), feed_id)?;
    let mut followers = followers(tx.conn(), feed_id)?;
    let mut seen_guids = HashSet::new();
    let mut arrivals: Vec<Arrival<'_>> = Vec::new();
    for entry in entries {
        if !seen_guids.insert(entry.guid.as_str()) {
            continue;
        }
        match known_entry(tx.conn(), feed_id, &entry.guid)? {
            None => {
                let content_id = insert_content(tx, &new_content(entry), now)?;
                let entry_id = insert_entry(tx, feed_id, entry, content_id, now)?;
                arrivals.push(Arrival {
                    entry_id,
                    content_id,
                    entry,
                    old: false,
                });
            }
            Some(old) if old.fingerprint != entry.fingerprint => {
                let refilled = old.fingerprint.is_empty();
                if !refilled && keeps_fetched_page(tx.conn(), old.entry_id, entry)? {
                    tx.conn().execute(
                        "UPDATE feed_entries SET fingerprint = ?2, title = ?3, author = ?4,
                            image_url = ?5, published_at = ?6 WHERE id = ?1",
                        params![
                            old.entry_id,
                            entry.fingerprint,
                            entry.title,
                            entry.author,
                            entry.image_url,
                            entry.published_at
                        ],
                    )?;
                    refresh_metadata(tx, old.entry_id, entry)?;
                    continue;
                }
                let content_id = insert_content(tx, &new_content(entry), now)?;
                tx.conn().execute(
                    "UPDATE feed_entries SET fingerprint = ?2, url = ?3, title = ?4, author = ?5,
                        image_url = ?6, excerpt = ?7, published_at = ?8, content_id = ?9 WHERE id = ?1",
                    params![
                        old.entry_id,
                        entry.fingerprint,
                        entry.url,
                        entry.title,
                        entry.author,
                        entry.image_url,
                        entry.excerpt,
                        entry.published_at,
                        content_id
                    ],
                )?;
                refresh_documents(tx, old.entry_id, content_id, entry)?;
                if !refilled || entry_is_shown(tx.conn(), old.entry_id)? {
                    queue_if_teaser(tx, old.entry_id, entry, now)?;
                }
                if refilled {
                    arrivals.push(Arrival {
                        entry_id: old.entry_id,
                        content_id,
                        entry,
                        old: true,
                    });
                }
            }
            Some(_) => {}
        }
    }
    arrivals.sort_by_key(|arrival| std::cmp::Reverse(arrival.entry.published_at.unwrap_or(now)));
    for (rank, arrival) in arrivals.iter().enumerate() {
        let Arrival {
            entry_id,
            content_id,
            entry,
            old,
        } = *arrival;
        // A feed is read once before the person who asked for it follows it.
        let mut wanted = followers.is_empty() && rank < NEW_SUBSCRIBER_ENTRIES;
        for follower in &mut followers {
            let owed = match &mut follower.room {
                Some(room) if old || first_read => Some(room),
                None if old => continue,
                _ => None,
            };
            if owed.as_ref().is_some_and(|room| **room == 0)
                || entry_is_taken(tx.conn(), follower.user, entry_id)?
            {
                continue;
            }
            insert_entry_document(
                tx,
                follower.user,
                follower.subscription,
                entry_id,
                content_id,
                entry,
                now,
            )?;
            wanted = true;
            if let Some(room) = owed {
                *room -= 1;
            }
        }
        if wanted {
            queue_if_teaser(tx, entry_id, entry, now)?;
        }
    }
    Ok(())
}

/// A corrected headline, author or image reaches every subscriber's document, highlighted or
/// not. A document's revision changes only if something it shows changed.
fn refresh_metadata(tx: &mut WriteTx<'_>, entry_id: i64, entry: &PreparedEntry) -> Result<()> {
    let stale: Vec<(String, String)> = {
        let mut stmt = tx.conn().prepare(
            "SELECT id, user_id FROM documents
             WHERE feed_entry_id = ?1 AND deleted_at IS NULL
               AND (title IS NOT ?2 OR author IS NOT COALESCE(?3, author)
                    OR image_url IS NOT COALESCE(?4, image_url))",
        )?;
        stmt.query_map(
            params![entry_id, entry.title, entry.author, entry.image_url],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?
        .collect::<std::result::Result<_, _>>()?
    };
    for (doc, user) in stale {
        let rev = tx.bump(&user)?.get();
        tx.conn().execute(
            "UPDATE documents SET title = ?2, author = COALESCE(?3, author),
                image_url = COALESCE(?4, image_url), rev = ?5 WHERE id = ?1",
            params![doc, entry.title, entry.author, entry.image_url, rev],
        )?;
    }
    Ok(())
}

/// A teaser that changed under the same address, such as one that shows a score, must not
/// replace a page that was fetched: the stored body has more text than the teaser can.
fn keeps_fetched_page(conn: &Connection, entry_id: i64, entry: &PreparedEntry) -> Result<bool> {
    // An entry without any text is one whose body the parser could not read.
    if !entry.teaser && !entry.text.is_empty() {
        return Ok(false);
    }
    let (url, content_id): (Option<String>, i64) = conn.query_row(
        "SELECT url, content_id FROM feed_entries WHERE id = ?1",
        [entry_id],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    if url != entry.url {
        return Ok(false);
    }
    let stored = super::contents::text_len(conn, content_id)?;
    Ok(stored > entry.text.chars().count())
}

/// Fetches the page of an entry that has only a teaser. A page that was still to come for what the
/// entry was before is not fetched any more.
fn queue_if_teaser(
    tx: &mut WriteTx<'_>,
    entry_id: i64,
    entry: &PreparedEntry,
    now: Millis,
) -> Result<()> {
    tx.conn().execute(
        "DELETE FROM page_fetches WHERE feed_entry_id = ?1",
        [entry_id],
    )?;
    if entry.teaser
        && let Some(url) = &entry.url
    {
        queue_entry_page(tx, entry_id, url, now)?;
    }
    Ok(())
}

pub(super) fn insert_entry_document(
    tx: &mut WriteTx<'_>,
    user: Uuid,
    subscription: Uuid,
    entry_id: i64,
    content_id: i64,
    entry: &PreparedEntry,
    now: Millis,
) -> Result<()> {
    let queued = entry.teaser && entry.url.is_some();
    let (sender, rules): (Option<String>, Option<String>) = tx
        .conn()
        .prepare_cached(
            "SELECT CASE WHEN f.mailbox_id IS NOT NULL THEN f.title END, r.rules
             FROM feed_entries e JOIN feeds f ON f.id = e.feed_id
             LEFT JOIN feed_rules r ON r.user_id = ?2 WHERE e.id = ?1",
        )?
        .query_row(params![entry_id, user.to_string()], |row| {
            Ok((row.get(0)?, row.get(1)?))
        })?;
    let actions = super::feed_rules::actions(rules.as_deref(), subscription, entry)?;
    insert_document(
        tx,
        &NewDocument {
            id: Uuid::now_v7(),
            user_id: user,
            kind: DocumentKind::Article,
            source: if sender.is_some() {
                DocumentSource::Newsletter
            } else {
                DocumentSource::Feed
            },
            external_id: None,
            subscription_id: Some(subscription),
            feed_entry_id: Some(entry_id),
            url: entry.url.as_deref(),
            title: &entry.title,
            author: entry.author.as_deref(),
            site_name: sender.as_deref(),
            image_url: entry.image_url.as_deref(),
            excerpt: &entry.excerpt,
            word_count: entry.word_count,
            published_at: entry.published_at,
            content_id,
            content_state: if queued {
                ContentState::Pending
            } else {
                ContentState::Ready
            },
            own_body: false,
            location: actions.location.unwrap_or(Location::Feed),
            seen: actions.seen,
            tags: &actions.tags,
            sort_at: entry.published_at.map_or(now, |at| at.min(now)),
            clock: 0,
        },
        now,
    )
}

/// A changed entry gives each subscriber's document the new body, unless the person has
/// highlighted the old one or sent it themselves. Whether it was seen does not change.
fn refresh_documents(
    tx: &mut WriteTx<'_>,
    entry_id: i64,
    content_id: i64,
    entry: &PreparedEntry,
) -> Result<()> {
    let docs: Vec<(String, String, bool)> = {
        let mut stmt = tx.conn().prepare(
            "SELECT id, user_id, content_state = 'pending' AND NOT EXISTS (
                 SELECT 1 FROM page_fetches p WHERE p.document_id = documents.id
             ) FROM documents
             WHERE feed_entry_id = ?1 AND deleted_at IS NULL AND own_body = 0",
        )?;
        stmt.query_map([entry_id], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?))
        })?
        .collect::<std::result::Result<_, _>>()?
    };
    let state = if entry.teaser && entry.url.is_some() {
        ContentState::Pending
    } else {
        ContentState::Ready
    };
    for (doc, user, awaiting_entry) in docs {
        if body_is_highlighted(tx.conn(), &doc)? {
            if awaiting_entry && state == ContentState::Ready {
                set_state(tx, &user, &doc, state)?;
            }
            continue;
        }
        let rev = tx.bump(&user)?.get();
        tx.conn().execute(
            "UPDATE documents SET content_id = ?2, title = ?3, author = ?4, image_url = ?5,
                excerpt = ?6, word_count = ?7, published_at = ?8, url = ?9, content_state = ?10,
                rev = ?11 WHERE id = ?1 AND user_id = ?12",
            params![
                doc,
                content_id,
                entry.title,
                entry.author,
                entry.image_url,
                entry.excerpt,
                entry.word_count,
                entry.published_at,
                entry.url,
                state.as_str(),
                rev,
                user
            ],
        )?;
        // A teaser gives way to its page, which places them.
        if state == ContentState::Ready {
            place_highlights(tx, &user, &doc, content_id, &entry.text)?;
        }
    }
    Ok(())
}

/// Asks the next poll to bring back the bodies that were cleaned up, for a new follower.
fn refill_old_entries(tx: &mut WriteTx<'_>, feed_id: i64, empty: i64, now: Millis) -> Result<()> {
    let emptied = tx.conn().execute(
        "UPDATE feed_entries SET fingerprint = x'' WHERE feed_id = ?1 AND +content_id = ?2",
        [feed_id, empty],
    )?;
    if emptied > 0 {
        tx.conn().execute(
            "UPDATE feeds SET etag = NULL, last_modified = NULL, next_poll_at = MIN(next_poll_at, ?2)
             WHERE id = ?1",
            params![feed_id, now],
        )?;
    }
    Ok(())
}

/// An entry with a body, ready to become someone's document.
pub(super) struct Stored {
    pub(super) id: i64,
    pub(super) content_id: i64,
    pub(super) entry: PreparedEntry,
}

/// The most recent entries of `feed_id`, at most `limit`, that still have a body and were stored
/// since `since`.
/// With `unknown_to`, only the ones that feed does not have.
pub(super) fn stored_entries(
    conn: &Connection,
    feed_id: i64,
    empty: i64,
    since: Millis,
    unknown_to: Option<i64>,
    limit: Option<usize>,
) -> Result<Vec<Stored>> {
    let mut stmt = conn.prepare(
        "SELECT e.id, e.content_id, e.guid, e.url, e.title, e.author, e.image_url, e.excerpt,
                e.published_at, c.word_count,
                EXISTS (SELECT 1 FROM page_fetches p WHERE p.feed_entry_id = e.id)
         FROM feed_entries e JOIN contents c ON c.id = e.content_id
         WHERE e.feed_id = ?1 AND e.content_id <> ?2 AND e.created_at >= ?3
           AND NOT EXISTS (SELECT 1 FROM feed_entries t WHERE t.feed_id = ?4 AND t.guid = e.guid)
         ORDER BY COALESCE(e.published_at, e.created_at) DESC, e.created_at DESC, e.id LIMIT ?5",
    )?;
    let limit = limit.map_or(-1, |limit| i64::try_from(limit).unwrap_or(-1));
    let rows = stmt.query_map(params![feed_id, empty, since, unknown_to, limit], |row| {
        Ok(Stored {
            id: row.get(0)?,
            content_id: row.get(1)?,
            entry: PreparedEntry {
                guid: row.get(2)?,
                fingerprint: Vec::new(),
                url: row.get(3)?,
                title: row.get(4)?,
                author: row.get(5)?,
                image_url: row.get(6)?,
                excerpt: row.get(7)?,
                published_at: row.get(8)?,
                html: String::new(),
                text: String::new(),
                word_count: row.get(9)?,
                teaser: row.get(10)?,
            },
        })
    })?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

/// Gives a follower these entries, leaving out ones the person already has under another address
/// or has deleted. Returns how many they got.
fn give_entries(
    tx: &mut WriteTx<'_>,
    user: Uuid,
    subscription: Uuid,
    entries: &[Stored],
    now: Millis,
) -> Result<usize> {
    let user_text = user.to_string();
    let mut have: HashSet<String> = HashSet::new();
    let urls: Vec<&str> = entries
        .iter()
        .filter_map(|stored| stored.entry.url.as_deref())
        .collect();
    if !urls.is_empty() {
        let marks = vec!["?"; urls.len()].join(",");
        let mut stmt = tx.conn().prepare(&format!(
            "SELECT url FROM documents WHERE user_id = ?1 AND released = 0
               AND source <> 'newsletter' AND url IN ({marks})"
        ))?;
        let mut values: Vec<&dyn rusqlite::ToSql> = vec![&user_text];
        values.extend(urls.iter().map(|url| url as &dyn rusqlite::ToSql));
        let found = stmt.query_map(values.as_slice(), |row| row.get::<_, String>(0))?;
        for url in found {
            have.insert(url?);
        }
    }
    let mut given = 0;
    for Stored {
        id,
        content_id,
        entry,
    } in entries
    {
        if entry_is_taken(tx.conn(), user, *id)?
            || entry.url.as_ref().is_some_and(|url| have.contains(url))
        {
            continue;
        }
        insert_entry_document(tx, user, subscription, *id, *content_id, entry, now)?;
        given += 1;
    }
    Ok(given)
}

/// Gives a new subscriber the feed's most recent entries. What is missing they are owed by the
/// next poll.
pub fn fan_out_existing(
    tx: &mut WriteTx<'_>,
    feed_id: i64,
    user: Uuid,
    subscription: Uuid,
    now: Millis,
) -> Result<()> {
    let empty = empty_content(tx, now)?;
    refill_old_entries(tx, feed_id, empty, now)?;
    let entries = stored_entries(
        tx.conn(),
        feed_id,
        empty,
        0,
        None,
        Some(NEW_SUBSCRIBER_ENTRIES),
    )?;
    let given = give_entries(tx, user, subscription, &entries, now)?;
    tx.conn().execute(
        "INSERT OR REPLACE INTO new_followers (subscription_id, room) VALUES (?1, ?2)",
        params![
            subscription.to_string(),
            i64::try_from(NEW_SUBSCRIBER_ENTRIES.saturating_sub(given)).unwrap_or_default()
        ],
    )?;
    Ok(())
}

#[cfg(feature = "test-support")]
pub struct NewFeedEntry<'a> {
    pub feed_id: i64,
    pub guid: &'a str,
    pub url: Option<&'a str>,
    pub title: &'a str,
    pub excerpt: &'a str,
    pub published_at: Option<Millis>,
    pub content_id: i64,
}

/// Seeds an entry without the poll that would make it, for tests and the benchmark.
#[cfg(feature = "test-support")]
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
