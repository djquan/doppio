use rusqlite::{Connection, params};
use uuid::Uuid;

use super::documents::{DOCUMENT_COLUMNS, document_from_row};
use super::highlights::{HIGHLIGHT_COLUMNS, highlight_from_row};
use super::subscriptions::{SUBSCRIPTION_COLUMNS, subscription_from_row};
use super::text::uuid_col;
use crate::api::types::{Change, Millis, SyncPage};
use crate::error::{Error, Result};

type Revved = (i64, Change);

/// The statements, one per synced table. Each reads its table in `rev` order from its index, and
/// leaves out the deletions up to `?4`.
pub fn sync_queries() -> [String; 3] {
    let wanted = |alias: &str| format!(" AND ({alias}.deleted_at IS NULL OR {alias}.rev > ?4)");
    [
        format!(
            "SELECT {DOCUMENT_COLUMNS}, d.deleted_at, d.rev FROM documents d
             WHERE d.user_id = ?1 AND d.rev > ?2{} ORDER BY d.rev LIMIT ?3",
            wanted("d")
        ),
        format!(
            "SELECT {HIGHLIGHT_COLUMNS}, h.deleted_at, h.rev FROM highlights h
             WHERE h.user_id = ?1 AND h.rev > ?2{} ORDER BY h.rev LIMIT ?3",
            wanted("h")
        ),
        format!(
            "SELECT {SUBSCRIPTION_COLUMNS}, s.deleted_at, s.rev
             FROM subscriptions s JOIN feeds f ON f.id = s.feed_id
             WHERE s.user_id = ?1 AND s.rev > ?2{} ORDER BY s.rev LIMIT ?3",
            wanted("s")
        ),
    ]
}

fn changes(
    conn: &Connection,
    sql: &str,
    args: [&dyn rusqlite::ToSql; 4],
    width: usize,
    read: impl Fn(&rusqlite::Row<'_>, bool) -> rusqlite::Result<Change>,
) -> Result<Vec<Revved>> {
    let mut stmt = conn.prepare_cached(sql)?;
    let rows = stmt.query_map(args, |row| {
        let deleted: Option<Millis> = row.get(width)?;
        let rev: i64 = row.get(width + 1)?;
        Ok((rev, read(row, deleted.is_some())?))
    })?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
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
    let fetch = i64::try_from(limit + 1).unwrap_or(i64::MAX);
    let never_had = if cursor == 0 {
        current
    } else {
        bootstrap_rev.unwrap_or(0)
    };
    let [documents, highlights, subscriptions] = sync_queries();

    let args: [&dyn rusqlite::ToSql; 4] = [&user, &cursor, &fetch, &never_had];
    let mut all = changes(conn, &documents, args, 19, |row, deleted| {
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
    all.extend(changes(conn, &highlights, args, 14, |row, deleted| {
        Ok(if deleted {
            Change::HighlightDeleted {
                id: uuid_col(row, 0)?,
            }
        } else {
            Change::Highlight {
                highlight: highlight_from_row(row)?,
            }
        })
    })?);
    all.extend(changes(conn, &subscriptions, args, 8, |row, deleted| {
        Ok(if deleted {
            Change::SubscriptionDeleted {
                id: uuid_col(row, 0)?,
            }
        } else {
            Change::Subscription {
                subscription: subscription_from_row(row)?,
            }
        })
    })?);
    all.sort_by_key(|(rev, _)| *rev);

    let has_more = all.len() > limit;
    all.truncate(limit);
    let cursor = match (has_more, all.last()) {
        (true, Some((rev, _))) => *rev,
        _ => current,
    };
    Ok(SyncPage {
        changes: all.into_iter().map(|(_, change)| change).collect(),
        cursor,
        has_more,
        rev: current,
    })
}
