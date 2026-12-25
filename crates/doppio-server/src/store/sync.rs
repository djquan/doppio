use rusqlite::{Connection, Row, Statement, params};
use uuid::Uuid;

use super::documents::{DOCUMENT_COLUMNS, document_from_row};
use super::highlights::{HIGHLIGHT_COLUMNS, highlight_from_row};
use super::subscriptions::{SUBSCRIPTION_COLUMNS, subscription_from_row};
use super::text::uuid_col;
use crate::api::types::{Change, Millis, SyncPage};
use crate::error::{Error, Result};

type Revved = (i64, Change);

/// The statements, one per synced table. Each reads its table in `rev` order from its index, and
/// leaves out the deletions up to `?3`.
pub fn sync_queries() -> [String; 3] {
    let wanted = |alias: &str| format!(" AND ({alias}.deleted_at IS NULL OR {alias}.rev > ?3)");
    [
        format!(
            "SELECT {DOCUMENT_COLUMNS}, d.deleted_at, d.rev FROM documents d
             WHERE d.user_id = ?1 AND d.rev > ?2{} ORDER BY d.rev",
            wanted("d")
        ),
        format!(
            "SELECT {HIGHLIGHT_COLUMNS}, h.deleted_at, h.rev FROM highlights h
             WHERE h.user_id = ?1 AND h.rev > ?2{} ORDER BY h.rev",
            wanted("h")
        ),
        format!(
            "SELECT {SUBSCRIPTION_COLUMNS}, s.deleted_at, s.rev
             FROM subscriptions s JOIN feeds f ON f.id = s.feed_id
             WHERE s.user_id = ?1 AND s.rev > ?2{} ORDER BY s.rev",
            wanted("s")
        ),
    ]
}

fn changes<'s>(
    stmt: &'s mut Statement<'_>,
    args: [&dyn rusqlite::ToSql; 3],
    read: fn(&Row<'_>, bool) -> rusqlite::Result<Change>,
) -> rusqlite::Result<impl Iterator<Item = rusqlite::Result<Revved>> + 's> {
    stmt.query_map(args, move |row| {
        let deleted: Option<Millis> = row.get("deleted_at")?;
        Ok((row.get("rev")?, read(row, deleted.is_some())?))
    })
}

/// Rows of one user with a revision after `cursor`, oldest first. Deletions up to `bootstrap_rev`
/// are left out: whoever began with nothing at that revision never had the rows.
pub fn sync_page(
    conn: &Connection,
    user_id: Uuid,
    cursor: i64,
    bootstrap_rev: Option<i64>,
    limit: usize,
) -> Result<SyncPage> {
    let user = user_id.to_string();
    let current: i64 = conn.query_row("SELECT rev FROM users WHERE id = ?1", [&user], |row| {
        row.get(0)
    })?;
    let skipped: bool = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM revision_gaps
                        WHERE user_id = ?1 AND after < ?2 AND until > ?2)",
        params![user, cursor],
        |row| row.get(0),
    )?;
    if cursor > current || skipped {
        return Err(Error::cursor_gone());
    }
    let never_had = if cursor == 0 {
        current
    } else {
        bootstrap_rev.unwrap_or(0)
    };
    let [documents, highlights, subscriptions] = sync_queries();

    let mut documents = conn.prepare_cached(&documents)?;
    let mut highlights = conn.prepare_cached(&highlights)?;
    let mut subscriptions = conn.prepare_cached(&subscriptions)?;
    let args: [&dyn rusqlite::ToSql; 3] = [&user, &cursor, &never_had];
    let documents = changes(&mut documents, args, |row, deleted| {
        Ok(if deleted {
            Change::DocumentDeleted {
                id: uuid_col(row, 0)?,
            }
        } else {
            Change::Document {
                document: document_from_row(row)?,
            }
        })
    })?;
    let highlights = changes(&mut highlights, args, |row, deleted| {
        Ok(if deleted {
            Change::HighlightDeleted {
                id: uuid_col(row, 0)?,
            }
        } else {
            Change::Highlight {
                highlight: highlight_from_row(row)?,
            }
        })
    })?;
    let subscriptions = changes(&mut subscriptions, args, |row, deleted| {
        Ok(if deleted {
            Change::SubscriptionDeleted {
                id: uuid_col(row, 0)?,
            }
        } else {
            Change::Subscription {
                subscription: subscription_from_row(row)?,
            }
        })
    })?;

    // Keep one row from each index. Only the index that supplied the oldest row advances.
    let mut pending = Vec::with_capacity(3);
    for mut rows in [documents, highlights, subscriptions] {
        if let Some((rev, change)) = rows.next().transpose()? {
            pending.push((rev, change, rows));
        }
    }
    let mut changes = Vec::new();
    let mut last = cursor;
    while changes.len() < limit {
        let Some((i, _)) = pending.iter().enumerate().min_by_key(|(_, (rev, ..))| *rev) else {
            break;
        };
        let (rev, change, mut rows) = pending.swap_remove(i);
        changes.push(change);
        last = rev;
        if let Some((rev, change)) = rows.next().transpose()? {
            pending.push((rev, change, rows));
        }
    }
    let has_more = !pending.is_empty();
    Ok(SyncPage {
        changes,
        cursor: if has_more { last } else { current },
        has_more,
        rev: current,
    })
}
