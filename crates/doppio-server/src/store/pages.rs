//! Pages still to fetch, and what a fetch does to the documents that wait for it.

use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::contents::{NewContent, insert_content, text_len};
use super::documents::{DOCUMENT_COLUMNS, document_from_row};
use super::feeds::{body_is_highlighted, is_due};
use super::files::{FileBody, hash_of, set_file};
use super::highlights::place_highlights;
use super::text::Text;
use super::tx::WriteTx;
use crate::api::types::{ContentState, Document, DocumentKind, Millis};
use crate::error::{Error, Result};
use crate::files::original_address;

#[derive(Debug, Clone)]
pub struct PageJob {
    pub id: i64,
    pub document_id: Option<Uuid>,
    pub feed_entry_id: Option<i64>,
    pub url: String,
    pub attempts: i64,
}

pub fn due_page_fetches(conn: &Connection, now: Millis, limit: usize) -> Result<Vec<PageJob>> {
    let mut stmt = conn.prepare_cached(&format!(
        "SELECT id, document_id, feed_entry_id, url, attempts FROM page_fetches
         WHERE {} ORDER BY next_attempt_at, id LIMIT ?2",
        is_due("next_attempt_at")
    ))?;
    let rows = stmt.query_map(
        params![now, i64::try_from(limit).unwrap_or(i64::MAX)],
        |row| {
            let document: Option<String> = row.get(1)?;
            Ok(PageJob {
                id: row.get(0)?,
                document_id: document.and_then(|id| Uuid::parse_str(&id).ok()),
                feed_entry_id: row.get(2)?,
                url: row.get(3)?,
                attempts: row.get(4)?,
            })
        },
    )?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

/// Queues the page of a document, or queues it again with a fresh count of attempts.
pub fn queue_document_page(
    tx: &mut WriteTx<'_>,
    document_id: Uuid,
    url: &str,
    now: Millis,
) -> Result<()> {
    tx.conn().execute(
        "INSERT INTO page_fetches (document_id, url, next_attempt_at) VALUES (?1, ?2, ?3)
         ON CONFLICT (document_id) DO UPDATE SET url = excluded.url, attempts = 0,
            next_attempt_at = excluded.next_attempt_at",
        params![document_id.to_string(), url, now],
    )?;
    Ok(())
}

/// A person asked to try a page again, or to read a file again. The body stays readable while it is fetched.
pub fn request_refetch(
    tx: &mut WriteTx<'_>,
    user_id: Uuid,
    id: Uuid,
    now: Millis,
) -> Result<Document> {
    let url: Option<Option<String>> = tx
        .conn()
        .query_row(
            "SELECT CASE WHEN source <> 'newsletter' THEN url END FROM documents
             WHERE id = ?1 AND user_id = ?2 AND deleted_at IS NULL",
            params![id.to_string(), user_id.to_string()],
            |row| row.get(0),
        )
        .optional()?;
    let url = match url.ok_or_else(Error::not_found)? {
        Some(url) => url,
        None => hash_of(tx.conn(), &id.to_string())?
            .map(|hash| original_address(&hash))
            .ok_or_else(|| Error::invalid("this document has no page to fetch"))?,
    };
    queue_document_page(tx, id, &url, now)?;
    set_state(
        tx,
        &user_id.to_string(),
        &id.to_string(),
        ContentState::Pending,
    )?;
    tx.conn()
        .query_row(
            &format!("SELECT {DOCUMENT_COLUMNS} FROM documents d WHERE d.id = ?1"),
            [id.to_string()],
            document_from_row,
        )
        .map_err(Error::from)
}

/// A readable page, as the extractor made it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PageBody {
    pub title: Option<String>,
    pub author: Option<String>,
    pub site_name: Option<String>,
    pub image_url: Option<String>,
    pub published_at: Option<Millis>,
    pub excerpt: String,
    pub html: String,
    pub text: String,
    pub word_count: i64,
}

#[derive(Debug)]
pub enum PageOutcome {
    Fetched(PageBody),
    /// The address leads to a PDF or an EPUB.
    File(Box<FileBody>),
    /// The page is not worth trying again. The body stays as it was, empty if it never had one,
    /// and the client says so.
    Failed,
    Retry {
        attempts: i64,
        next_attempt_at: Millis,
    },
}

/// Before migration 7 a feed could stop fetching a teaser but leave the article waiting for it.
pub(super) fn finish_abandoned_fetches(tx: &mut WriteTx<'_>) -> Result<()> {
    let waiting: Vec<(String, String)> = {
        let mut stmt = tx.conn().prepare(
            "SELECT d.user_id, d.id FROM documents d
             WHERE d.deleted_at IS NULL AND d.source = 'feed' AND d.content_state = 'pending'
               AND NOT EXISTS (SELECT 1 FROM page_fetches p WHERE p.document_id = d.id)
               AND NOT EXISTS (SELECT 1 FROM page_fetches p WHERE p.feed_entry_id = d.feed_entry_id)",
        )?;
        stmt.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect::<std::result::Result<_, _>>()?
    };
    for (user, doc) in waiting {
        set_state(tx, &user, &doc, ContentState::Ready)?;
    }
    Ok(())
}

pub(super) fn set_state(
    tx: &mut WriteTx<'_>,
    user: &str,
    doc: &str,
    state: ContentState,
) -> Result<()> {
    let current: Option<String> = tx
        .conn()
        .query_row(
            "SELECT content_state FROM documents WHERE id = ?1 AND user_id = ?2 AND deleted_at IS NULL",
            [doc, user],
            |row| row.get(0),
        )
        .optional()?;
    if current.is_none_or(|current| current == state.as_str()) {
        return Ok(());
    }
    let rev = tx.bump(user)?.get();
    tx.conn().execute(
        "UPDATE documents SET content_state = ?2, rev = ?3 WHERE id = ?1 AND user_id = ?4",
        params![doc, state.as_str(), rev, user],
    )?;
    Ok(())
}

/// Who a body is from.
pub(super) enum BodyFrom<'a> {
    Web,
    /// The person sent the page as they see it.
    Person,
    File(&'a FileBody),
}

pub(super) fn replace_body(
    tx: &mut WriteTx<'_>,
    user: &str,
    doc: &str,
    content_id: i64,
    body: &PageBody,
    replace_title: Option<&str>,
    from: BodyFrom<'_>,
) -> Result<()> {
    let (own, file) = match from {
        BodyFrom::Web => (false, None),
        BodyFrom::Person => (true, None),
        BodyFrom::File(file) => (true, Some(file)),
    };
    let was_file = hash_of(tx.conn(), doc)?.is_some();
    let kind = match file {
        Some(file) => Some(file.document_kind()),
        None => was_file.then_some(DocumentKind::Article),
    };
    let rev = tx.bump(user)?.get();
    tx.conn().execute(
        "UPDATE documents SET content_id = ?2, excerpt = ?3, word_count = ?4,
            author = COALESCE(?5, author), site_name = COALESCE(?6, site_name),
            image_url = COALESCE(?7, image_url), published_at = COALESCE(?8, published_at),
            title = COALESCE(?9, title), content_state = 'ready', rev = ?10,
            own_body = ?11, kind = COALESCE(?12, kind) WHERE id = ?1",
        params![
            doc,
            content_id,
            body.excerpt,
            body.word_count,
            body.author,
            body.site_name,
            body.image_url,
            body.published_at,
            replace_title,
            rev,
            own,
            kind.map(Text::as_str)
        ],
    )?;
    set_file(tx, doc, content_id, file)?;
    place_highlights(tx, user, doc, content_id, &body.text)
}

fn finish_job(tx: &mut WriteTx<'_>, job: &PageJob) -> Result<()> {
    tx.conn()
        .execute("DELETE FROM page_fetches WHERE id = ?1", [job.id])?;
    Ok(())
}

fn new_content<'a>(title: &'a str, body: &'a PageBody) -> NewContent<'a> {
    NewContent {
        title,
        html: &body.html,
        text: &body.text,
        word_count: body.word_count,
    }
}

/// Applies the outcome of a fetch and removes the job when it is over, in one transaction. A
/// job that is gone by now was dropped because the person sent the page, so nothing happens.
pub fn apply_page(
    tx: &mut WriteTx<'_>,
    job: &PageJob,
    outcome: PageOutcome,
    now: Millis,
) -> Result<()> {
    let wanted: bool = tx.conn().query_row(
        "SELECT EXISTS (SELECT 1 FROM page_fetches WHERE id = ?1)",
        [job.id],
        |row| row.get(0),
    )?;
    if !wanted {
        return Ok(());
    }
    if let PageOutcome::Retry {
        attempts,
        next_attempt_at,
    } = outcome
    {
        tx.conn().execute(
            "UPDATE page_fetches SET attempts = ?2, next_attempt_at = ?3 WHERE id = ?1",
            params![job.id, attempts, next_attempt_at],
        )?;
        return Ok(());
    }
    if let Some(doc) = job.document_id {
        apply_to_document(tx, doc, outcome, now)?;
    } else if let Some(entry) = job.feed_entry_id {
        apply_to_entry(tx, entry, outcome, now)?;
    }
    finish_job(tx, job)
}

fn apply_to_document(
    tx: &mut WriteTx<'_>,
    id: Uuid,
    outcome: PageOutcome,
    now: Millis,
) -> Result<()> {
    let id_text = id.to_string();
    let row: Option<(String, String, Option<String>)> = tx
        .conn()
        .query_row(
            "SELECT user_id, title, url FROM documents WHERE id = ?1 AND deleted_at IS NULL",
            [&id_text],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()?;
    let Some((user, title, url)) = row else {
        return Ok(());
    };
    let highlighted = body_is_highlighted(tx.conn(), &id_text)?;
    let placeholder = title.is_empty() || url.as_deref() == Some(title.as_str());
    let mut show = |body: &PageBody, from: BodyFrom<'_>| {
        let new_title = placeholder.then_some(body.title.as_deref()).flatten();
        let content = insert_content(tx, &new_content(new_title.unwrap_or(&title), body), now)?;
        replace_body(tx, &user, &id_text, content, body, new_title, from)
    };
    match outcome {
        PageOutcome::Fetched(body) if !highlighted => show(&body, BodyFrom::Web)?,
        PageOutcome::File(file) if !highlighted => show(&file.body, BodyFrom::File(&file))?,
        PageOutcome::Fetched(_) | PageOutcome::File(_) => {
            set_state(tx, &user, &id_text, ContentState::Ready)?;
        }
        PageOutcome::Failed => set_state(tx, &user, &id_text, ContentState::Failed)?,
        PageOutcome::Retry { .. } => {}
    }
    Ok(())
}

fn apply_to_entry(
    tx: &mut WriteTx<'_>,
    entry: i64,
    outcome: PageOutcome,
    now: Millis,
) -> Result<()> {
    let current: Option<(i64, String)> = tx
        .conn()
        .query_row(
            "SELECT content_id, title FROM feed_entries WHERE id = ?1",
            [entry],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    let Some((content_id, title)) = current else {
        return Ok(());
    };
    let docs: Vec<(String, String, String)> = {
        let mut stmt = tx.conn().prepare(
            "SELECT id, user_id, content_state FROM documents
             WHERE feed_entry_id = ?1 AND deleted_at IS NULL AND own_body = 0",
        )?;
        stmt.query_map([entry], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
            .collect::<std::result::Result<_, _>>()?
    };
    match outcome {
        PageOutcome::Fetched(body) => {
            let better = body.text.chars().count() > text_len(tx.conn(), content_id)?;
            let new_content_id = if better {
                let id = insert_content(tx, &new_content(&title, &body), now)?;
                tx.conn().execute(
                    "UPDATE feed_entries SET content_id = ?2, excerpt = ?3,
                        author = COALESCE(?4, author), image_url = COALESCE(?5, image_url)
                     WHERE id = ?1",
                    params![entry, id, body.excerpt, body.author, body.image_url],
                )?;
                Some(id)
            } else {
                None
            };
            for (doc, user, _) in docs {
                match new_content_id {
                    Some(content) if !body_is_highlighted(tx.conn(), &doc)? => {
                        replace_body(tx, &user, &doc, content, &body, None, BodyFrom::Web)?;
                    }
                    _ => set_state(tx, &user, &doc, ContentState::Ready)?,
                }
            }
        }
        // Only the page of a document is looked at for a file.
        PageOutcome::Failed | PageOutcome::File(_) => {
            for (doc, user, state) in docs {
                if state == ContentState::Pending.as_str() {
                    set_state(tx, &user, &doc, ContentState::Failed)?;
                }
            }
        }
        PageOutcome::Retry { .. } => {}
    }
    Ok(())
}
