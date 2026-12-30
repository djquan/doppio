use rusqlite::types::Value;
use rusqlite::{Connection, OptionalExtension, params, params_from_iter};
use uuid::Uuid;

use super::EditTime;
use super::highlights::delete_highlight_in;
use super::tags::{TagChange, Target};
use super::text::{
    Binds, Keyset, Page, Text, enum_col, opt_uuid_col, tags_col, tags_json, uuid_col,
};
use super::tx::WriteTx;
use crate::api::types::{
    ContentState, Document, DocumentKind, DocumentSource, Location, Millis, ReadingPosition,
};
use crate::api::validate;
use crate::error::{Error, Result};
use crate::files::original_address;

/// The columns `document_from_row` reads, in order.
pub(super) const DOCUMENT_COLUMNS: &str = "d.id, d.kind, d.source, d.subscription_id, d.url, \
     d.title, d.author, d.site_name, d.image_url, d.excerpt, d.word_count, d.published_at, \
     d.content_id, d.content_state, d.location, d.seen, d.progress, d.tags, d.sort_at, \
     CASE WHEN d.progress > 0 THEN d.progress_at END, \
     CASE WHEN d.position_content_id = d.content_id THEN d.position_offset END";

/// SQL for a live document `d` that came from a feed and that its person never kept in any way. Only
/// these may go when the feed or time does.
pub(super) const UNTOUCHED_IN_FEED: &str = "d.deleted_at IS NULL AND d.location = 'feed'
    AND d.tags = '[]'
    AND NOT EXISTS (SELECT 1 FROM highlights h
                    WHERE h.document_id = d.id AND h.deleted_at IS NULL)";

pub(super) fn document_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Document> {
    let content_id = row.get(12)?;
    Ok(Document {
        id: uuid_col(row, 0)?,
        kind: enum_col(row, 1)?,
        source: enum_col(row, 2)?,
        subscription_id: opt_uuid_col(row, 3)?,
        url: row.get(4)?,
        title: row.get(5)?,
        author: row.get(6)?,
        site_name: row.get(7)?,
        image_url: row.get(8)?,
        excerpt: row.get(9)?,
        word_count: row.get(10)?,
        published_at: row.get(11)?,
        content_id,
        content_state: enum_col(row, 13)?,
        location: enum_col(row, 14)?,
        seen: row.get(15)?,
        progress: row.get(16)?,
        tags: tags_col(row, 17)?,
        sort_at: row.get(18)?,
        progress_at: row.get(19)?,
        reading_position: row
            .get::<_, Option<i32>>(20)?
            .map(|offset| ReadingPosition { content_id, offset }),
    })
}

pub fn get_document(conn: &Connection, user_id: Uuid, id: Uuid) -> Result<Option<Document>> {
    read_document(conn, user_id, id, DOCUMENT_COLUMNS)
}

pub(super) fn read_document(
    conn: &Connection,
    user_id: Uuid,
    id: Uuid,
    columns: &str,
) -> Result<Option<Document>> {
    Ok(conn
        .query_row(
            &format!(
                "SELECT {columns} FROM documents d
                 WHERE d.id = ?1 AND d.user_id = ?2 AND d.deleted_at IS NULL"
            ),
            params![id.to_string(), user_id.to_string()],
            document_from_row,
        )
        .optional()?)
}

#[derive(Debug, Default, Clone)]
pub struct DocumentFilter {
    pub location: Option<Location>,
    pub subscription_id: Option<Uuid>,
    pub source: Option<DocumentSource>,
    pub tag: Option<String>,
    pub seen: Option<bool>,
    pub before: Option<Keyset>,
}

/// The list query and its values. Only the filters in use appear, so each can use its index.
pub fn list_documents_query(
    user_id: Uuid,
    filter: &DocumentFilter,
    limit: usize,
) -> (String, Vec<Value>) {
    let mut binds = Binds::default();
    let user = binds.push(user_id.to_string());
    let mut sql = format!(
        "SELECT {DOCUMENT_COLUMNS} FROM documents d WHERE d.user_id = {user} AND d.deleted_at IS NULL"
    );
    if let Some(location) = filter.location {
        sql += &format!(
            " AND d.location = {}",
            binds.push(location.as_str().to_owned())
        );
    }
    if let Some(id) = filter.subscription_id {
        sql += &format!(" AND d.subscription_id = {}", binds.push(id.to_string()));
    }
    if let Some(source) = filter.source {
        sql += &format!(" AND d.source = {}", binds.push(source.as_str().to_owned()));
    }
    if let Some(seen) = filter.seen {
        sql += &format!(" AND d.seen = {}", binds.push(i64::from(seen)));
    }
    if let Some(tag) = &filter.tag {
        sql += &format!(
            " AND EXISTS (SELECT 1 FROM json_each(d.tags) WHERE value = {})",
            binds.push(tag.clone())
        );
    }
    if let Some(before) = &filter.before {
        let at = binds.push(before.at);
        let id = binds.push(before.id.clone());
        sql += &format!(" AND (d.sort_at, d.id) < ({at}, {id})");
    }
    sql += &format!(
        " ORDER BY d.sort_at DESC, d.id DESC LIMIT {}",
        binds.push(i64::try_from(limit + 1).unwrap_or(i64::MAX))
    );
    (sql, binds.0)
}

pub fn list_documents(
    conn: &Connection,
    user_id: Uuid,
    filter: &DocumentFilter,
    limit: usize,
) -> Result<Page<Document>> {
    let (sql, binds) = list_documents_query(user_id, filter, limit);
    let mut stmt = conn.prepare_cached(&sql)?;
    let mut items = stmt
        .query_map(params_from_iter(binds), document_from_row)?
        .collect::<std::result::Result<Vec<_>, _>>()?;
    let next = if items.len() > limit {
        items.truncate(limit);
        items.last().map(|doc| Keyset {
            at: doc.sort_at,
            id: doc.id.to_string(),
        })
    } else {
        None
    };
    Ok(Page { items, next })
}

/// What a poller or an import knows about a document it makes. The clocks start at 0, so
/// anything a person does beats the defaults.
pub struct NewDocument<'a> {
    pub id: Uuid,
    pub user_id: Uuid,
    pub kind: DocumentKind,
    pub source: DocumentSource,
    pub external_id: Option<&'a str>,
    pub subscription_id: Option<Uuid>,
    pub feed_entry_id: Option<i64>,
    pub url: Option<&'a str>,
    pub title: &'a str,
    pub author: Option<&'a str>,
    pub site_name: Option<&'a str>,
    pub image_url: Option<&'a str>,
    pub excerpt: &'a str,
    pub word_count: i64,
    pub published_at: Option<Millis>,
    pub content_id: i64,
    pub content_state: ContentState,
    /// Whether the person sent the body themselves.
    pub own_body: bool,
    pub location: Location,
    pub seen: bool,
    pub tags: &'a [String],
    pub sort_at: Millis,
    /// The initial clock for the location, seen status and tags.
    pub clock: Millis,
}

pub fn insert_document(tx: &mut WriteTx<'_>, doc: &NewDocument<'_>, now: Millis) -> Result<()> {
    let rev = tx.bump(&doc.user_id.to_string())?.get();
    // A save does not set a reading place. Kindle imports use the initial clock
    // to tell whether anyone has edited the book's tags.
    let progress_at = if doc.source == DocumentSource::Kindle {
        doc.clock
    } else {
        0
    };
    tx.conn().execute(
        "INSERT INTO documents
           (id, user_id, kind, source, external_id, subscription_id, feed_entry_id, url, title,
            author, site_name, image_url, excerpt, word_count, published_at, content_id,
            content_state, location, location_at, seen, seen_at, progress, progress_at, tags,
            tags_at, sort_at, created_at, rev, own_body)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18,
                 ?19, ?20, ?19, 0, ?26, ?21, ?19, ?22, ?23, ?24, ?25)",
        params![
            doc.id.to_string(),
            doc.user_id.to_string(),
            doc.kind.as_str(),
            doc.source.as_str(),
            doc.external_id,
            doc.subscription_id.map(|id| id.to_string()),
            doc.feed_entry_id,
            doc.url,
            doc.title,
            doc.author,
            doc.site_name,
            doc.image_url,
            doc.excerpt,
            doc.word_count,
            doc.published_at,
            doc.content_id,
            doc.content_state.as_str(),
            doc.location.as_str(),
            doc.clock,
            doc.seen,
            tags_json(doc.tags),
            doc.sort_at,
            now,
            rev,
            doc.own_body,
            progress_at,
        ],
    )?;
    Ok(())
}

/// What a person changed. Each field that is `Some` is a write at `at`.
#[derive(Debug, Clone)]
pub struct DocumentChange {
    pub location: Option<Location>,
    pub seen: Option<bool>,
    pub progress: Option<f64>,
    pub reading_position: Option<ReadingPosition>,
    pub tags: Option<TagChange>,
    pub at: EditTime,
}

struct Clocks {
    location: Location,
    location_at: Millis,
    seen: bool,
    seen_at: Millis,
    progress: f64,
    progress_at: Millis,
    content_id: i64,
    position_offset: Option<i32>,
    position_since: Option<Millis>,
    article: bool,
    tags: Vec<String>,
    tags_at: Millis,
}

fn clocks(conn: &Connection, user_id: &str, id: &str) -> Result<Option<Clocks>> {
    Ok(conn
        .prepare_cached(
            "SELECT location, location_at, seen, seen_at, progress, progress_at, tags, tags_at,
                    content_id, CASE WHEN position_content_id = content_id THEN position_offset END,
                    position_since, kind = 'article'
             FROM documents WHERE id = ?1 AND user_id = ?2 AND deleted_at IS NULL",
        )?
        .query_row(params![id, user_id], |row| {
            Ok(Clocks {
                location: enum_col(row, 0)?,
                location_at: row.get(1)?,
                seen: row.get(2)?,
                seen_at: row.get(3)?,
                progress: row.get(4)?,
                progress_at: row.get(5)?,
                tags: tags_col(row, 6)?,
                tags_at: row.get(7)?,
                content_id: row.get(8)?,
                position_offset: row.get(9)?,
                position_since: row.get(10)?,
                article: row.get(11)?,
            })
        })
        .optional()?)
}

struct ReadingPeaks<'a> {
    db: &'a Connection,
    user: &'a str,
    id: &'a str,
}

impl ReadingPeaks<'_> {
    fn furthest_from(&self, at: Millis) -> Result<Option<f64>> {
        Ok(self
            .db
            .prepare_cached(
                "SELECT progress FROM reading_peaks
                 WHERE user_id = ?1 AND document_id = ?2 AND at >= ?3
                   AND progress IS NOT NULL ORDER BY at LIMIT 1",
            )?
            .query_row(params![self.user, self.id, at], |row| row.get(0))
            .optional()?)
    }

    // A delayed reset is always the first row. It fences off even earlier retries.
    fn already_reset(&self, at: Millis) -> Result<bool> {
        Ok(self
            .db
            .prepare_cached(
                "SELECT progress IS NULL AND at >= ?3 FROM reading_peaks
                 WHERE user_id = ?1 AND document_id = ?2 ORDER BY at LIMIT 1",
            )?
            .query_row(params![self.user, self.id, at], |row| row.get(0))
            .optional()?
            .unwrap_or(false))
    }

    fn insert(&self, at: Millis, progress: Option<f64>) -> Result<()> {
        self.db
            .prepare_cached(
                "INSERT INTO reading_peaks (user_id, document_id, at, progress)
                 VALUES (?1, ?2, ?3, ?4)",
            )?
            .execute(params![self.user, self.id, at, progress])?;
        Ok(())
    }

    fn forget_through(&self, at: Millis) -> Result<()> {
        self.db
            .prepare_cached(
                "DELETE FROM reading_peaks WHERE user_id = ?1 AND document_id = ?2 AND at <= ?3",
            )?
            .execute(params![self.user, self.id, at])?;
        Ok(())
    }

    // A later, equal or higher reading outlives every reset that could leave this one in play.
    fn remember(&self, at: Millis, progress: f64) -> Result<()> {
        if self
            .furthest_from(at)?
            .is_some_and(|later| later >= progress)
        {
            return Ok(());
        }
        self.db
            .prepare_cached(
                "DELETE FROM reading_peaks
                 WHERE user_id = ?1 AND document_id = ?2 AND at <= ?3 AND progress <= ?4",
            )?
            .execute(params![self.user, self.id, at, progress])?;
        self.insert(at, Some(progress))
    }
}

impl Clocks {
    fn read_to(
        &mut self,
        peaks: ReadingPeaks<'_>,
        change: &DocumentChange,
        at: Millis,
    ) -> Result<bool> {
        let Some(progress) = change.progress else {
            return Ok(false);
        };
        let position = change.reading_position;
        if position.is_some_and(|p| p.content_id != self.content_id) {
            return Ok(false);
        }
        let active = self.article && self.position_offset.is_some() && self.progress > 0.0;
        let since = self
            .position_since
            .filter(|_| active)
            .unwrap_or(self.progress_at);
        if at <= since || (at <= self.progress_at && peaks.already_reset(at)?) {
            return Ok(false);
        }
        let precise = self.article && position.is_some() && progress > 0.0;
        let offset = position.map(|p| p.offset);
        if precise {
            peaks.remember(at, progress)?;
            if at <= self.progress_at {
                let tie = at == self.progress_at && offset > self.position_offset;
                if tie {
                    self.position_offset = offset;
                }
                let further = progress > self.progress;
                self.progress = self.progress.max(progress);
                return Ok(further || tie);
            }
            self.progress = if active {
                self.progress.max(progress)
            } else {
                progress
            };
            self.position_since = Some(since);
        } else {
            if active {
                peaks.forget_through(at)?;
                // A reset can arrive after the next reading has already started.
                if at < self.progress_at {
                    let remaining = peaks.furthest_from(at)?.unwrap_or(self.progress);
                    if remaining == self.progress {
                        peaks.insert(at, None)?;
                        return Ok(false);
                    }
                    self.progress = remaining;
                    self.position_since = Some(at);
                    return Ok(true);
                }
            }
            self.progress = progress;
            self.position_since = None;
        }
        self.progress_at = at;
        self.position_offset = offset;
        Ok(true)
    }
}

/// A field takes a value only from a write newer than its clock. Repeating a write, or
/// replaying an old one, changes nothing.
pub(super) fn last_writer_wins<T>(
    current: &mut T,
    clock: &mut Millis,
    incoming: Option<T>,
    at: Millis,
) -> bool {
    match incoming {
        Some(value) if at > *clock => {
            *current = value;
            *clock = at;
            true
        }
        _ => false,
    }
}

/// Applies `change` to one of the user's documents and returns the result.
pub fn change_document(
    tx: &mut WriteTx<'_>,
    user_id: Uuid,
    id: Uuid,
    change: DocumentChange,
) -> Result<Document> {
    let (user, doc_id) = (user_id.to_string(), id.to_string());
    let mut state = clocks(tx.conn(), &user, &doc_id)?.ok_or_else(Error::not_found)?;
    let time = |field, floor| change.at.resolve(tx, &user, &doc_id, field, floor);
    let mut changed = false;
    if change.location.is_some() {
        let at = time("document.location", state.location_at)?;
        changed |= last_writer_wins(
            &mut state.location,
            &mut state.location_at,
            change.location,
            at,
        );
    }
    if change.seen.is_some() {
        let at = time("document.seen", state.seen_at)?;
        changed |= last_writer_wins(&mut state.seen, &mut state.seen_at, change.seen, at);
    }
    if change.progress.is_some() {
        let floor = state.position_since.unwrap_or(state.progress_at);
        let peaks = ReadingPeaks {
            db: tx.conn(),
            user: &user,
            id: &doc_id,
        };
        changed |= state.read_to(peaks, &change, time("document.progress", floor)?)?;
    }
    if let Some(edit) = change.tags {
        let at = time("document.tags", state.tags_at)?;
        changed |= edit.apply(
            tx,
            &user,
            Target::Document(id),
            &mut state.tags,
            &mut state.tags_at,
            at,
        )?;
    }
    if changed {
        write_clocks(tx, &user, &doc_id, &state)?;
    }
    get_document(tx.conn(), user_id, id)?.ok_or_else(Error::not_found)
}

/// What someone asks for in words: put these there, add this tag. It is worked out here, against
/// what is stored, and not on a copy that may be old.
#[derive(Debug, Default, Clone)]
pub struct DocumentEdit {
    pub location: Option<Location>,
    pub seen: Option<bool>,
    pub add_tags: Vec<String>,
    pub remove_tags: Vec<String>,
}

/// Applies `edit` now, after whatever was done before. What is so already is not written, so
/// asking again changes nothing.
pub fn edit_document(
    tx: &mut WriteTx<'_>,
    user_id: Uuid,
    id: Uuid,
    edit: &DocumentEdit,
    now: Millis,
) -> Result<Document> {
    let state = clocks(tx.conn(), &user_id.to_string(), &id.to_string())?;
    let state = state.ok_or_else(Error::not_found)?;
    let kept = state
        .tags
        .iter()
        .filter(|tag| !edit.remove_tags.contains(tag));
    let tags = add_tags(kept, &edit.add_tags)?;
    let last = state.location_at.max(state.seen_at).max(state.tags_at);
    let change = DocumentChange {
        location: edit.location.filter(|location| *location != state.location),
        seen: edit.seen.filter(|seen| *seen != state.seen),
        progress: None,
        reading_position: None,
        tags: (tags != state.tags).then_some(TagChange::Replace(tags)),
        at: EditTime::server(now.max(last + 1)),
    };
    change_document(tx, user_id, id, change)
}

pub(super) fn add_tags<'a>(
    tags: impl Iterator<Item = &'a String>,
    more: &'a [String],
) -> Result<Vec<String>> {
    validate::tags(tags.chain(more).cloned().collect())
}

fn write_clocks(tx: &mut WriteTx<'_>, user: &str, id: &str, state: &Clocks) -> Result<()> {
    let rev = tx.bump(user)?.get();
    tx.conn()
        .prepare_cached(
            "UPDATE documents SET location = ?2, location_at = ?3, seen = ?4, seen_at = ?5,
            progress = ?6, progress_at = ?7, tags = ?8, tags_at = ?9, rev = ?10,
            position_content_id = CASE WHEN ?12 IS NOT NULL THEN content_id END, position_offset = ?12,
            position_since = ?13
         WHERE id = ?1 AND user_id = ?11",
        )?
        .execute(params![
            id,
            state.location.as_str(),
            state.location_at,
            state.seen,
            state.seen_at,
            state.progress,
            state.progress_at,
            tags_json(&state.tags),
            state.tags_at,
            rev,
            user,
            state.position_offset,
            state.position_since
        ])?;
    Ok(())
}

/// Marks documents seen or unseen. Ids that are not the user's are skipped.
/// The answer has no rows, so a document whose mark lost gets a new `rev`. The next sync then
/// brings the client what the server kept.
pub fn mark_seen(
    tx: &mut WriteTx<'_>,
    user_id: Uuid,
    ids: &[Uuid],
    seen: bool,
    at: EditTime,
) -> Result<()> {
    let user = user_id.to_string();
    for id in ids {
        let id = id.to_string();
        let Some(mut state) = clocks(tx.conn(), &user, &id)? else {
            continue;
        };
        let at = at.resolve(tx, &user, &id, "document.seen", state.seen_at)?;
        let won = last_writer_wins(&mut state.seen, &mut state.seen_at, Some(seen), at);
        if won || state.seen != seen {
            write_clocks(tx, &user, &id, &state)?;
        }
    }
    Ok(())
}

/// Deletes one of the user's documents and its highlights, each as a tombstone.
/// Deleting what is already deleted succeeds.
pub fn delete_document(tx: &mut WriteTx<'_>, user_id: Uuid, id: Uuid, now: Millis) -> Result<()> {
    let user = user_id.to_string();
    let deleted_at: Option<Option<Millis>> = tx
        .conn()
        .query_row(
            "SELECT deleted_at FROM documents WHERE id = ?1 AND user_id = ?2",
            params![id.to_string(), user],
            |row| row.get(0),
        )
        .optional()?;
    match deleted_at {
        None => Err(Error::not_found()),
        Some(Some(_)) => Ok(()),
        Some(None) => delete_document_in(tx, &user, &id.to_string(), now, false),
    }
}

/// Deletes a document and its highlights. With `release`, following the feed again can bring
/// the item back. After a person's own deletion it cannot.
pub(super) fn delete_document_in(
    tx: &mut WriteTx<'_>,
    user: &str,
    id: &str,
    now: Millis,
    release: bool,
) -> Result<()> {
    let highlights: Vec<String> = {
        let mut stmt = tx
            .conn()
            .prepare("SELECT id FROM highlights WHERE document_id = ?1 AND deleted_at IS NULL")?;
        stmt.query_map([id], |row| row.get(0))?
            .collect::<std::result::Result<_, _>>()?
    };
    for highlight in highlights {
        delete_highlight_in(tx, user, &highlight, now)?;
    }
    let empty = super::contents::empty_content(tx, now)?;
    let rev = tx.bump(user)?.get();
    tx.conn().execute(
        "UPDATE documents SET deleted_at = ?2, rev = ?3, content_id = ?4, released = ?5
         WHERE id = ?1",
        params![id, now, rev, empty, release],
    )?;
    Ok(())
}

/// The live document a highlight on the deleted document `id` belongs to. That is the copy the
/// person has by now, from following the feed or saving the page again, or else `id` itself,
/// brought back with its body. A body that is gone is fetched again, unless it was a mail.
pub(super) fn restore_document(
    tx: &mut WriteTx<'_>,
    user_id: Uuid,
    id: Uuid,
    now: Millis,
) -> Result<Uuid> {
    let (user, id_text) = (user_id.to_string(), id.to_string());
    let (entry, url, source): (Option<i64>, Option<String>, DocumentSource) = tx
        .conn()
        .query_row(
            "SELECT feed_entry_id, url, source FROM documents
             WHERE id = ?1 AND user_id = ?2 AND deleted_at IS NOT NULL",
            params![id_text, user],
            |row| Ok((row.get(0)?, row.get(1)?, enum_col(row, 2)?)),
        )
        .optional()?
        .ok_or_else(Error::not_found)?;
    let file = super::files::hash_of(tx.conn(), &id_text)?;
    let copy: Option<String> = tx
        .conn()
        .query_row(
            "SELECT id FROM (
                SELECT id, created_at FROM documents
                WHERE user_id = ?1 AND feed_entry_id = ?2 AND released = 0 AND deleted_at IS NULL
                UNION
                SELECT id, created_at FROM documents
                WHERE user_id = ?1 AND url = ?3 AND deleted_at IS NULL
                  AND source <> 'newsletter' AND ?5 <> 'newsletter'
                UNION
                SELECT d.id, d.created_at FROM files f JOIN documents d ON d.id = f.document_id
                WHERE f.sha256 = ?4 AND d.user_id = ?1 AND d.deleted_at IS NULL
             ) ORDER BY created_at, id LIMIT 1",
            params![user, entry, url, file, source.as_str()],
            |row| row.get(0),
        )
        .optional()?;
    if let Some(copy) = copy {
        return Uuid::parse_str(&copy).map_err(|_| Error::internal("a stored id is not a uuid"));
    }

    // The person may have deleted a later copy. That one keeps the entry, so the feed does not
    // bring it back, and this one goes on without.
    let entry_is_held: bool = tx.conn().query_row(
        "SELECT EXISTS (SELECT 1 FROM documents
                        WHERE user_id = ?1 AND feed_entry_id = ?2 AND released = 0 AND id <> ?3)",
        params![user, entry, id_text],
        |row| row.get(0),
    )?;
    let linked_entry = entry.filter(|_| !entry_is_held);
    let empty = super::contents::empty_content(tx, now)?;
    let rev = tx.bump(&user)?.get();
    // A file opened from a feed needs its own text and page layout, even if the teaser is still here.
    if file.is_none() && entry.is_some() {
        let restored = tx.conn().execute(
            "UPDATE documents SET deleted_at = NULL, released = 0, own_body = 0,
                feed_entry_id = ?4, rev = ?5, content_id = e.content_id, word_count = c.word_count,
                title = e.title, url = e.url, author = e.author, image_url = e.image_url,
                excerpt = e.excerpt, published_at = e.published_at,
                content_state = CASE WHEN EXISTS (SELECT 1 FROM page_fetches p WHERE p.feed_entry_id = ?4)
                                     THEN 'pending' ELSE 'ready' END
             FROM feed_entries e JOIN contents c ON c.id = e.content_id
             WHERE documents.id = ?1 AND documents.user_id = ?2 AND e.id = ?3 AND e.content_id <> ?6",
            params![id_text, user, entry, linked_entry, rev, empty],
        )?;
        if restored > 0 {
            return Ok(id);
        }
    }
    let page = file.as_deref().map(original_address).or(url);
    let state = match page {
        Some(url) if source != DocumentSource::Newsletter => {
            super::pages::queue_document_page(tx, id, &url, now)?;
            ContentState::Pending
        }
        _ => ContentState::None,
    };
    tx.conn().execute(
        "UPDATE documents SET deleted_at = NULL, released = 0, own_body = ?6, content_id = ?2,
            content_state = ?3, rev = ?4, feed_entry_id = ?5 WHERE id = ?1 AND user_id = ?7",
        params![
            id_text,
            empty,
            state.as_str(),
            rev,
            linked_entry,
            file.is_some(),
            user
        ],
    )?;
    Ok(id)
}

/// The web address of a live document, whoever's it is.
pub fn document_address(conn: &Connection, id: Uuid) -> Result<Option<String>> {
    Ok(conn
        .query_row(
            "SELECT url FROM documents WHERE id = ?1 AND deleted_at IS NULL",
            [id.to_string()],
            |row| row.get(0),
        )
        .optional()?
        .flatten())
}

/// Whether `id` names a document, whoever's it is, that is not this user's.
pub fn document_is_foreign(conn: &Connection, user_id: Uuid, id: Uuid) -> Result<bool> {
    Ok(conn
        .query_row(
            "SELECT 1 FROM documents WHERE id = ?1 AND user_id <> ?2",
            params![id.to_string(), user_id.to_string()],
            |_| Ok(()),
        )
        .optional()?
        .is_some())
}
