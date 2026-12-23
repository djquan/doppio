use rusqlite::{Connection, OptionalExtension, params};
use uuid::Uuid;

use super::documents::delete_document_in;
use super::text::uuid_col;
use super::tx::WriteTx;
use crate::api::types::{Millis, Subscription, SubscriptionKind};
use crate::error::{Error, Result};

/// The columns `subscription_from_row` reads, in order.
pub(super) const SUBSCRIPTION_COLUMNS: &str =
    "s.id, f.url, f.site_url, COALESCE(s.title, f.title), \
     s.folder, CASE WHEN f.mailbox_id IS NULL
          THEN CASE WHEN f.failures >= 3 THEN f.last_error END
          ELSE (SELECT m.last_error FROM mailboxes m WHERE m.id = f.mailbox_id AND m.failures >= 3)
     END, s.created_at, f.mailbox_id IS NOT NULL";

pub(super) fn subscription_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Subscription> {
    Ok(Subscription {
        id: uuid_col(row, 0)?,
        feed_url: row.get(1)?,
        site_url: row.get(2)?,
        title: row.get(3)?,
        folder: row.get(4)?,
        problem: row.get(5)?,
        created_at: row.get(6)?,
        kind: if row.get(7)? {
            SubscriptionKind::Newsletter
        } else {
            SubscriptionKind::Feed
        },
    })
}

pub fn get_subscription(
    conn: &Connection,
    user_id: Uuid,
    id: Uuid,
) -> Result<Option<Subscription>> {
    Ok(conn
        .query_row(
            &format!(
                "SELECT {SUBSCRIPTION_COLUMNS} FROM subscriptions s JOIN feeds f ON f.id = s.feed_id
                 WHERE s.id = ?1 AND s.user_id = ?2 AND s.deleted_at IS NULL"
            ),
            params![id.to_string(), user_id.to_string()],
            subscription_from_row,
        )
        .optional()?)
}

pub fn list_subscriptions(conn: &Connection, user_id: Uuid) -> Result<Vec<Subscription>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {SUBSCRIPTION_COLUMNS} FROM subscriptions s JOIN feeds f ON f.id = s.feed_id
         WHERE s.user_id = ?1 AND s.deleted_at IS NULL
         ORDER BY lower(COALESCE(s.title, f.title)), s.id"
    ))?;
    let rows = stmt.query_map([user_id.to_string()], subscription_from_row)?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

pub struct NewSubscription<'a> {
    pub id: Uuid,
    pub user_id: Uuid,
    pub feed_id: i64,
    pub title: Option<&'a str>,
    pub folder: Option<&'a str>,
}

pub fn insert_subscription(
    tx: &mut WriteTx<'_>,
    new: &NewSubscription<'_>,
    now: Millis,
) -> Result<()> {
    wake_dormant_feed(tx, new.feed_id, now)?;
    let rev = tx.bump(&new.user_id.to_string())?.get();
    tx.conn().execute(
        "INSERT INTO subscriptions (id, user_id, feed_id, title, folder, created_at, rev)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![
            new.id.to_string(),
            new.user_id.to_string(),
            new.feed_id,
            new.title,
            new.folder,
            now,
            rev
        ],
    )?;
    Ok(())
}

/// A feed nobody followed has not been polled for a while, and one that went away is marked
/// never to be polled. A new follower makes either due at once. A feed polled in this same
/// moment, as when the follower caused the first fetch, is left alone, and so is a sender of a
/// mailbox.
fn wake_dormant_feed(tx: &mut WriteTx<'_>, feed_id: i64, now: Millis) -> Result<()> {
    let woken = tx.conn().execute(
        "UPDATE feeds SET next_poll_at = ?2, failures = 0, last_error = NULL
         WHERE id = ?1 AND mailbox_id IS NULL AND (next_poll_at = ?3
            OR (COALESCE(last_polled_at, 0) < ?2
                AND NOT EXISTS (SELECT 1 FROM subscriptions s
                                WHERE s.feed_id = ?1 AND s.deleted_at IS NULL)))",
        params![feed_id, now, super::feeds::NEVER],
    )?;
    if woken > 0 {
        super::feeds::bump_subscriptions(tx, feed_id)?;
    }
    Ok(())
}

/// Renames or refiles. `None` leaves a field alone and an empty string clears it.
pub fn change_subscription(
    tx: &mut WriteTx<'_>,
    user_id: Uuid,
    id: Uuid,
    title: Option<&str>,
    folder: Option<&str>,
) -> Result<Subscription> {
    let (user, id_text) = (user_id.to_string(), id.to_string());
    let (mut new_title, mut new_folder): (Option<String>, Option<String>) = tx
        .conn()
        .query_row(
            "SELECT title, folder FROM subscriptions
             WHERE id = ?1 AND user_id = ?2 AND deleted_at IS NULL",
            params![id_text, user],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?
        .ok_or_else(Error::not_found)?;
    let before = (new_title.clone(), new_folder.clone());
    if let Some(title) = title {
        new_title = Some(title.to_owned()).filter(|t| !t.is_empty());
    }
    if let Some(folder) = folder {
        new_folder = Some(folder.to_owned()).filter(|f| !f.is_empty());
    }
    if before != (new_title.clone(), new_folder.clone()) {
        let rev = tx.bump(&user)?.get();
        tx.conn().execute(
            "UPDATE subscriptions SET title = ?2, folder = ?3, rev = ?4 WHERE id = ?1",
            params![id_text, new_title, new_folder, rev],
        )?;
    }
    get_subscription(tx.conn(), user_id, id)?.ok_or_else(Error::not_found)
}

/// Unfollows. Documents still in `feed` with no highlights and no tags go too, and the rest stay.
/// Unfollowing what is already unfollowed succeeds.
pub fn delete_subscription(
    tx: &mut WriteTx<'_>,
    user_id: Uuid,
    id: Uuid,
    now: Millis,
) -> Result<()> {
    let (user, id_text) = (user_id.to_string(), id.to_string());
    let deleted_at: Option<Option<Millis>> = tx
        .conn()
        .query_row(
            "SELECT deleted_at FROM subscriptions WHERE id = ?1 AND user_id = ?2",
            params![id_text, user],
            |row| row.get(0),
        )
        .optional()?;
    match deleted_at {
        None => return Err(Error::not_found()),
        Some(Some(_)) => return Ok(()),
        Some(None) => {}
    }
    let untouched: Vec<String> = {
        let mut stmt = tx.conn().prepare(
            "SELECT d.id FROM documents d
             WHERE d.user_id = ?1 AND d.subscription_id = ?2 AND d.deleted_at IS NULL
               AND d.location = 'feed' AND d.tags = '[]'
               AND NOT EXISTS (SELECT 1 FROM highlights h
                               WHERE h.document_id = d.id AND h.deleted_at IS NULL)",
        )?;
        stmt.query_map(params![user, id_text], |row| row.get(0))?
            .collect::<std::result::Result<_, _>>()?
    };
    for document in untouched {
        delete_document_in(tx, &user, &document, now, true)?;
    }
    let rev = tx.bump(&user)?.get();
    tx.conn().execute(
        "UPDATE subscriptions SET deleted_at = ?2, rev = ?3 WHERE id = ?1",
        params![id_text, now, rev],
    )?;
    Ok(())
}

pub fn owns_subscription(conn: &Connection, user_id: Uuid, id: Uuid) -> Result<bool> {
    Ok(get_subscription(conn, user_id, id)?.is_some())
}

/// Whether `id` names a subscription that is not this user's.
pub fn subscription_is_foreign(conn: &Connection, user_id: Uuid, id: Uuid) -> Result<bool> {
    Ok(conn
        .query_row(
            "SELECT 1 FROM subscriptions WHERE id = ?1 AND user_id <> ?2",
            params![id.to_string(), user_id.to_string()],
            |_| Ok(()),
        )
        .optional()?
        .is_some())
}
