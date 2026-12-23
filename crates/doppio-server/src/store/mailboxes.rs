//! The mailbox a person's newsletters arrive in. Each sender is a feed that belongs to it.

use std::collections::HashSet;

use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::contents::{empty_content, insert_content};
use super::feeds::{
    NEVER, PreparedEntry, bump_subscriptions, entry_is_taken, feed_id_by_url, insert_entry,
    insert_entry_document, is_due, live_subscribers, new_content, stored_entries,
};
use super::subscriptions::{NewSubscription, get_subscription, insert_subscription};
use super::text::uuid_col;
use super::tx::WriteTx;
use crate::api::types::{Millis, MutedSender, Subscription};
use crate::error::{Error, Result};

/// After this many refused sign-ins in a row the provider is not asked again, because it may lock
/// the account.
pub const MAX_REFUSALS: i64 = 3;
/// How many checks in a row may fail at one mail before it can be left out.
const MAX_STUCK: i64 = 3;

/// Where to sign in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Account {
    pub host: String,
    pub port: u16,
    pub username: String,
    pub folder: String,
}

/// An account that is connected. `id` is new each time the person connects.
#[derive(Debug, Clone)]
pub struct MailConnection {
    pub id: Uuid,
    pub account: Account,
}

#[derive(Debug, Clone)]
pub struct MailboxRow {
    pub connection: Option<MailConnection>,
    pub next_check_at: Millis,
    pub last_checked_at: Option<Millis>,
    pub failures: i64,
    pub last_error: Option<String>,
}

/// How far the mails of a folder were read. A server that numbers them anew changes `validity`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cursor {
    pub validity: u32,
    pub last_uid: u32,
}

#[derive(Debug, Clone)]
pub struct DueMailbox {
    pub connection: MailConnection,
    pub cursor: Option<Cursor>,
    pub failures: i64,
    /// A mail that so many checks failed at that it can be left out.
    pub stuck: Option<u32>,
}

/// A mail as the parser prepared it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PreparedMail {
    /// The sender's address in lowercase, empty if the mail does not say.
    pub sender: String,
    pub sender_name: Option<String>,
    pub entry: PreparedEntry,
}

const CONNECTION_COLUMNS: &str = "connection_id, host, port, username, folder";

fn connection_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<MailConnection> {
    Ok(MailConnection {
        id: uuid_col(row, 0)?,
        account: Account {
            host: row.get(1)?,
            port: row.get(2)?,
            username: row.get(3)?,
            folder: row.get(4)?,
        },
    })
}

pub fn get_mailbox(conn: &Connection, user: Uuid) -> Result<Option<MailboxRow>> {
    Ok(conn
        .query_row(
            &format!(
                "SELECT {CONNECTION_COLUMNS}, next_check_at, last_checked_at, failures, last_error
                 FROM mailboxes WHERE user_id = ?1"
            ),
            [user.to_string()],
            |row| {
                let connected: Option<String> = row.get(0)?;
                Ok(MailboxRow {
                    connection: connected.map(|_| connection_from_row(row)).transpose()?,
                    next_check_at: row.get(5)?,
                    last_checked_at: row.get(6)?,
                    failures: row.get(7)?,
                    last_error: row.get(8)?,
                })
            },
        )
        .optional()?)
}

/// Senders the person does not want to see, by name.
pub fn muted_senders(conn: &Connection, user: Uuid) -> Result<Vec<MutedSender>> {
    let mut stmt = conn.prepare(
        "SELECT f.url, f.title FROM feeds f JOIN mailboxes m ON m.id = f.mailbox_id
         WHERE m.user_id = ?1
           AND NOT EXISTS (SELECT 1 FROM subscriptions s
                           WHERE s.feed_id = f.id AND s.deleted_at IS NULL)
         ORDER BY lower(f.title), f.id",
    )?;
    let rows = stmt.query_map([user.to_string()], |row| {
        let url: String = row.get(0)?;
        Ok(MutedSender {
            address: url
                .split_once('/')
                .map_or_else(String::new, |(_, address)| address.to_owned()),
            name: row.get(1)?,
        })
    })?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

/// Stores an account that was just signed in to, and makes its first check due. If it is the
/// same folder of the same account, reading goes on where it was. The password must be stored
/// under `connection.id` before this commits.
pub fn connect_mailbox(
    tx: &mut WriteTx<'_>,
    user: Uuid,
    connection: &MailConnection,
    now: Millis,
) -> Result<()> {
    let problem = problem_of(tx.conn(), user)?;
    let MailConnection { id, account } = connection;
    let same_folder = get_mailbox(tx.conn(), user)?
        .and_then(|mailbox| mailbox.connection)
        .is_some_and(|had| {
            had.account.host == account.host
                && had.account.username == account.username
                && had.account.folder == account.folder
        });
    tx.conn().execute(
        "INSERT INTO mailboxes
            (id, user_id, connection_id, host, port, username, folder, next_check_at, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?8)
         ON CONFLICT (user_id) DO UPDATE SET connection_id = excluded.connection_id,
            host = excluded.host, port = excluded.port, username = excluded.username,
            folder = excluded.folder, next_check_at = excluded.next_check_at, failures = 0,
            refusals = 0, last_error = NULL, stuck_uid = NULL, stuck_count = 0",
        params![
            Uuid::now_v7().to_string(),
            user.to_string(),
            id.to_string(),
            account.host,
            account.port,
            account.username,
            account.folder,
            now
        ],
    )?;
    if !same_folder {
        tx.conn().execute(
            "UPDATE mailboxes SET uid_validity = NULL, last_uid = NULL, last_checked_at = NULL
             WHERE user_id = ?1",
            [user.to_string()],
        )?;
    }
    announce(tx, user, problem)
}

/// Forgets the account. The senders and their mails stay.
pub fn disconnect_mailbox(tx: &mut WriteTx<'_>, user: Uuid) -> Result<()> {
    let problem = problem_of(tx.conn(), user)?;
    tx.conn().execute(
        "UPDATE mailboxes SET connection_id = NULL, host = NULL, port = NULL, username = NULL,
            folder = NULL, uid_validity = NULL, last_uid = NULL, stuck_uid = NULL,
            stuck_count = 0, next_check_at = ?2, last_checked_at = NULL, failures = 0,
            refusals = 0, last_error = NULL
         WHERE user_id = ?1",
        params![user.to_string(), NEVER],
    )?;
    announce(tx, user, problem)
}

/// Makes the mailbox due now. False if it is not connected or was stopped.
pub fn request_check(tx: &mut WriteTx<'_>, user: Uuid, now: Millis) -> Result<bool> {
    Ok(tx.conn().execute(
        "UPDATE mailboxes SET next_check_at = MIN(next_check_at, ?2)
         WHERE user_id = ?1 AND connection_id IS NOT NULL AND next_check_at <> ?3",
        params![user.to_string(), now, NEVER],
    )? > 0)
}

pub fn due_mailboxes(conn: &Connection, now: Millis, limit: usize) -> Result<Vec<DueMailbox>> {
    let mut stmt = conn.prepare_cached(&format!(
        "SELECT {CONNECTION_COLUMNS}, uid_validity, last_uid, failures,
                CASE WHEN stuck_count >= {MAX_STUCK} THEN stuck_uid END FROM mailboxes
         WHERE connection_id IS NOT NULL AND {}
         ORDER BY next_check_at, id LIMIT ?2",
        is_due("next_check_at")
    ))?;
    let rows = stmt.query_map(
        params![now, i64::try_from(limit).unwrap_or(i64::MAX)],
        |row| {
            let validity: Option<u32> = row.get(5)?;
            let last_uid: Option<u32> = row.get(6)?;
            Ok(DueMailbox {
                connection: connection_from_row(row)?,
                cursor: validity
                    .zip(last_uid)
                    .map(|(validity, last_uid)| Cursor { validity, last_uid }),
                failures: row.get(7)?,
                stuck: row.get(8)?,
            })
        },
    )?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

/// The connections there are. A password file for any other is left over.
pub fn mail_connections(conn: &Connection) -> Result<HashSet<Uuid>> {
    let mut stmt =
        conn.prepare("SELECT connection_id FROM mailboxes WHERE connection_id IS NOT NULL")?;
    let rows = stmt.query_map([], |row| uuid_col(row, 0))?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

/// The mailbox and its owner, unless the person has changed the connection since.
fn current(conn: &Connection, connection: Uuid) -> Result<Option<(String, Uuid)>> {
    Ok(conn
        .query_row(
            "SELECT id, user_id FROM mailboxes WHERE connection_id = ?1",
            [connection.to_string()],
            |row| Ok((row.get(0)?, uuid_col(row, 1)?)),
        )
        .optional()?)
}

/// Starts reading a folder at `cursor`: the first time, or after the server numbered its mails
/// anew.
pub fn begin_folder(tx: &mut WriteTx<'_>, connection: Uuid, cursor: Cursor) -> Result<()> {
    tx.conn().execute(
        "UPDATE mailboxes SET uid_validity = ?2, last_uid = ?3, stuck_uid = NULL, stuck_count = 0
         WHERE connection_id = ?1",
        params![connection.to_string(), cursor.validity, cursor.last_uid],
    )?;
    Ok(())
}

/// Stores the mail numbered `uid` and moves the cursor past it. Without a mail it was left out.
/// False if the person has changed the connection since, and then nothing is stored.
pub fn store_mail(
    tx: &mut WriteTx<'_>,
    connection: Uuid,
    uid: u32,
    mail: Option<&PreparedMail>,
    now: Millis,
) -> Result<bool> {
    let Some((mailbox, user)) = current(tx.conn(), connection)? else {
        return Ok(false);
    };
    if let Some(mail) = mail {
        deliver(tx, &mailbox, user, mail, now)?;
    }
    tx.conn().execute(
        "UPDATE mailboxes SET last_uid = ?2, stuck_uid = NULL, stuck_count = 0
         WHERE connection_id = ?1",
        params![connection.to_string(), uid],
    )?;
    Ok(true)
}

fn sender_url(mailbox: &str, address: &str) -> String {
    format!("mail:{mailbox}/{address}")
}

fn deliver(
    tx: &mut WriteTx<'_>,
    mailbox: &str,
    user: Uuid,
    mail: &PreparedMail,
    now: Millis,
) -> Result<()> {
    let name = mail.sender_name.as_deref();
    let url = sender_url(mailbox, &mail.sender);
    let (feed, subscription) = match feed_id_by_url(tx.conn(), &url)? {
        Some(feed) => {
            let Some(&(subscription, _)) = live_subscribers(tx.conn(), feed)?.first() else {
                return Ok(());
            };
            let renamed = tx.conn().execute(
                "UPDATE feeds SET title = ?2 WHERE id = ?1 AND title <> ?2",
                params![feed, name],
            )?;
            if renamed > 0 {
                bump_subscriptions(tx, feed)?;
            }
            (feed, subscription)
        }
        None => {
            let unnamed = if mail.sender.is_empty() {
                "Unknown sender"
            } else {
                &mail.sender
            };
            tx.conn().execute(
                "INSERT INTO feeds (url, title, next_poll_at, mailbox_id) VALUES (?1, ?2, ?3, ?4)",
                params![url, name.unwrap_or(unnamed), NEVER, mailbox],
            )?;
            let feed = tx.conn().last_insert_rowid();
            let subscription = Uuid::now_v7();
            insert_subscription(
                tx,
                &NewSubscription {
                    id: subscription,
                    user_id: user,
                    feed_id: feed,
                    title: None,
                    folder: None,
                },
                now,
            )?;
            (feed, subscription)
        }
    };
    let known: bool = tx.conn().query_row(
        "SELECT EXISTS (SELECT 1 FROM feed_entries WHERE feed_id = ?1 AND guid = ?2)",
        params![feed, mail.entry.guid],
        |row| row.get(0),
    )?;
    if known {
        return Ok(());
    }
    let content = insert_content(tx, &new_content(&mail.entry), now)?;
    let entry = insert_entry(tx, feed, &mail.entry, content, now)?;
    insert_entry_document(tx, user, subscription, entry, content, &mail.entry, now)
}

/// How a check ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CheckEnd {
    Read {
        next_check_at: Millis,
    },
    /// Try again later. `at` is the mail it failed at, if it was one. With `progressed` it
    /// stored others before, so it is not one more failure in a row.
    Failed {
        message: &'static str,
        next_check_at: Millis,
        at: Option<u32>,
        progressed: bool,
    },
    /// The name or the password is not accepted.
    Refused {
        next_check_at: Millis,
    },
    /// No use trying before the person does something.
    Stopped {
        message: &'static str,
    },
}

pub fn finish_check(
    tx: &mut WriteTx<'_>,
    connection: Uuid,
    end: &CheckEnd,
    now: Millis,
) -> Result<()> {
    let Some((_, user)) = current(tx.conn(), connection)? else {
        return Ok(());
    };
    let problem = problem_of(tx.conn(), user)?;
    let id = connection.to_string();
    match end {
        CheckEnd::Read { next_check_at } => {
            tx.conn().execute(
                "UPDATE mailboxes SET next_check_at = ?2, last_checked_at = ?3, failures = 0,
                    refusals = 0, last_error = NULL WHERE connection_id = ?1",
                params![id, next_check_at, now],
            )?;
        }
        CheckEnd::Failed {
            message,
            next_check_at,
            at,
            progressed,
        } => {
            tx.conn().execute(
                "UPDATE mailboxes SET next_check_at = ?2, last_checked_at = ?3, last_error = ?4,
                    failures = CASE WHEN ?6 THEN 1 ELSE failures + 1 END,
                    stuck_count = CASE WHEN ?5 IS NULL THEN stuck_count
                                       WHEN stuck_uid IS ?5 THEN stuck_count + 1 ELSE 1 END,
                    stuck_uid = COALESCE(?5, stuck_uid)
                 WHERE connection_id = ?1",
                params![id, next_check_at, now, message, at, progressed],
            )?;
        }
        CheckEnd::Refused { next_check_at } => {
            tx.conn().execute(
                "UPDATE mailboxes SET refusals = refusals + 1, failures = failures + 1,
                    last_checked_at = ?3,
                    next_check_at = CASE WHEN refusals + 1 >= ?4 THEN ?5 ELSE ?2 END,
                    last_error = CASE WHEN refusals + 1 >= ?4 THEN ?6 ELSE ?7 END
                 WHERE connection_id = ?1",
                params![
                    id,
                    next_check_at,
                    now,
                    MAX_REFUSALS,
                    NEVER,
                    "The mail provider refused the name or the app password three times, so Doppio stopped trying. Enter the app password again.",
                    "The mail provider refused the name or the app password. Doppio will try again.",
                ],
            )?;
        }
        CheckEnd::Stopped { message } => {
            tx.conn().execute(
                "UPDATE mailboxes SET next_check_at = ?2, last_checked_at = ?3, last_error = ?4,
                    failures = MAX(3, failures + 1) WHERE connection_id = ?1",
                params![id, NEVER, now, message],
            )?;
        }
    }
    announce(tx, user, problem)
}

/// What the subscriptions of this person's senders say is wrong.
fn problem_of(conn: &Connection, user: Uuid) -> Result<Option<String>> {
    Ok(conn
        .query_row(
            "SELECT last_error FROM mailboxes WHERE user_id = ?1 AND failures >= 3",
            [user.to_string()],
            |row| row.get(0),
        )
        .optional()?
        .flatten())
}

/// Gives the senders a new revision if what they show has changed since `before`.
fn announce(tx: &mut WriteTx<'_>, user: Uuid, before: Option<String>) -> Result<()> {
    if problem_of(tx.conn(), user)? == before {
        return Ok(());
    }
    let feeds: Vec<i64> = {
        let mut stmt = tx.conn().prepare(
            "SELECT f.id FROM feeds f JOIN mailboxes m ON m.id = f.mailbox_id WHERE m.user_id = ?1",
        )?;
        stmt.query_map([user.to_string()], |row| row.get(0))?
            .collect::<std::result::Result<_, _>>()?
    };
    for feed in feeds {
        bump_subscriptions(tx, feed)?;
    }
    Ok(())
}

/// Shows a muted sender again, under the name and in the folder it had, with the mails that are
/// still stored. One that is not muted stays as it is.
pub fn unmute_sender(
    tx: &mut WriteTx<'_>,
    user: Uuid,
    address: &str,
    now: Millis,
) -> Result<Subscription> {
    let mailbox: String = tx
        .conn()
        .query_row(
            "SELECT id FROM mailboxes WHERE user_id = ?1",
            [user.to_string()],
            |row| row.get(0),
        )
        .optional()?
        .ok_or_else(Error::not_found)?;
    let feed =
        feed_id_by_url(tx.conn(), &sender_url(&mailbox, address))?.ok_or_else(Error::not_found)?;
    if let Some(&(id, _)) = live_subscribers(tx.conn(), feed)?.first() {
        return get_subscription(tx.conn(), user, id)?.ok_or_else(Error::not_found);
    }
    let (title, folder): (Option<String>, Option<String>) = tx
        .conn()
        .query_row(
            "SELECT title, folder FROM subscriptions WHERE feed_id = ?1 AND user_id = ?2
             ORDER BY deleted_at DESC, id DESC LIMIT 1",
            params![feed, user.to_string()],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?
        .unwrap_or_default();
    let id = Uuid::now_v7();
    insert_subscription(
        tx,
        &NewSubscription {
            id,
            user_id: user,
            feed_id: feed,
            title: title.as_deref(),
            folder: folder.as_deref(),
        },
        now,
    )?;
    let empty = empty_content(tx, now)?;
    for stored in stored_entries(tx.conn(), feed, empty, 0, None, None)? {
        if !entry_is_taken(tx.conn(), user, stored.id)? {
            insert_entry_document(
                tx,
                user,
                id,
                stored.id,
                stored.content_id,
                &stored.entry,
                now,
            )?;
        }
    }
    get_subscription(tx.conn(), user, id)?.ok_or_else(Error::not_found)
}
