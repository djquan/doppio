//! Saving a page, following a feed, and importing a subscription list.

use rusqlite::{OptionalExtension, params};
use uuid::Uuid;

use super::contents::{NewContent, empty_content, insert_content};
use super::documents::{DocumentChange, NewDocument, change_document, insert_document};
use super::feeds::body_is_highlighted;
use super::feeds::{fan_out_existing, upsert_feed};
use super::files::{FileBody, document_with, hash_of, set_file};
use super::pages::{BodyFrom, PageBody, queue_document_page, replace_body, set_state};
use super::subscriptions::{NewSubscription, get_subscription, insert_subscription};
use super::text::Text;
use super::tx::WriteTx;
use crate::api::types::{
    ContentState, Document, DocumentKind, DocumentSource, Location, Millis, Subscription,
};
use crate::error::{Error, Result};
use crate::files::original_address;

pub struct SaveInput {
    pub id: Uuid,
    pub user: Uuid,
    /// Normalized.
    pub url: String,
    pub title: Option<String>,
    pub location: Location,
    pub tags: Vec<String>,
    pub at: Millis,
    /// The page as a client sent it, already extracted. Without it the page is fetched later.
    pub body: Option<PageBody>,
    /// Whether `body` may take the place of one that a client sent before.
    pub replace: bool,
}

/// Saves a page, or returns the document that already is that page. The boolean says which.
/// An id that is someone else's, or was deleted, is not found.
pub fn save_document(
    tx: &mut WriteTx<'_>,
    input: SaveInput,
    now: Millis,
) -> Result<(Document, bool)> {
    let user = input.user.to_string();
    let by_id: Option<(String, Option<Millis>)> = tx
        .conn()
        .query_row(
            "SELECT user_id, deleted_at FROM documents WHERE id = ?1",
            [input.id.to_string()],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    match by_id {
        Some((owner, None)) if owner == user => {
            adopt_body(tx, &input, input.id, now)?;
            return Ok((existing(tx, input.user, input.id)?, false));
        }
        Some(_) => return Err(Error::not_found()),
        None => {}
    }

    // The address in a mail is only what its sender wrote. The mail is not that page.
    let same_page: Option<(String, String)> = tx
        .conn()
        .query_row(
            "SELECT id, location FROM documents
             WHERE user_id = ?1 AND url = ?2 AND deleted_at IS NULL
               AND source <> 'newsletter' ORDER BY created_at, id LIMIT 1",
            params![user, input.url],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    if let Some((id, location)) = same_page {
        let id = Uuid::parse_str(&id).map_err(|_| Error::internal("a stored id is not a uuid"))?;
        adopt_body(tx, &input, id, now)?;
        let tags = (!input.tags.is_empty()).then(|| input.tags.clone());
        let here = take_out_of_feed(
            tx,
            input.user,
            id,
            &location,
            input.location,
            tags,
            input.at,
        )?;
        return Ok((here, false));
    }

    let title = input
        .title
        .clone()
        .filter(|title| !title.is_empty())
        .or_else(|| input.body.as_ref().and_then(|body| body.title.clone()))
        .unwrap_or_else(|| input.url.clone());
    let (content_id, state, body) = match &input.body {
        Some(body) => (
            insert_content(
                tx,
                &NewContent {
                    title: &title,
                    html: &body.html,
                    text: &body.text,
                    word_count: body.word_count,
                },
                now,
            )?,
            ContentState::Ready,
            Some(body),
        ),
        None => (empty_content(tx, now)?, ContentState::Pending, None),
    };
    insert_document(
        tx,
        &NewDocument {
            id: input.id,
            user_id: input.user,
            kind: DocumentKind::Article,
            source: DocumentSource::Saved,
            external_id: None,
            subscription_id: None,
            feed_entry_id: None,
            url: Some(&input.url),
            title: &title,
            author: body.and_then(|b| b.author.as_deref()),
            site_name: body.and_then(|b| b.site_name.as_deref()),
            image_url: body.and_then(|b| b.image_url.as_deref()),
            excerpt: body.map_or("", |b| b.excerpt.as_str()),
            word_count: body.map_or(0, |b| b.word_count),
            published_at: body.and_then(|b| b.published_at),
            content_id,
            content_state: state,
            own_body: body.is_some(),
            location: input.location,
            seen: false,
            tags: &input.tags,
            sort_at: input.at,
            clock: input.at,
        },
        now,
    )?;
    if body.is_none() {
        queue_document_page(tx, input.id, &input.url, now)?;
    }
    Ok((existing(tx, input.user, input.id)?, true))
}

/// The person asked for a document they have. One that is still a feed item goes where they want it.
fn take_out_of_feed(
    tx: &mut WriteTx<'_>,
    user: Uuid,
    id: Uuid,
    from: &str,
    to: Location,
    tags: Option<Vec<String>>,
    at: Millis,
) -> Result<Document> {
    if from != Location::Feed.as_str() {
        return existing(tx, user, id);
    }
    let change = DocumentChange {
        location: Some(to),
        seen: None,
        progress: None,
        reading_position: None,
        tags: tags.map(super::TagChange::Replace),
        at: super::EditTime::server(at),
    };
    change_document(tx, user, id, change)
}

pub struct FileInput {
    pub id: Uuid,
    pub user: Uuid,
    pub location: Location,
    pub at: Millis,
    pub file: FileBody,
}

/// The document that a file goes to if the person has it already: the one with this id, or one
/// that was read from the same file. An id that is someone else's, or was deleted, is not found.
pub fn document_for_file(
    conn: &rusqlite::Connection,
    user: Uuid,
    id: Uuid,
    sha256: &str,
) -> Result<Option<Uuid>> {
    let by_id: Option<(String, Option<Millis>)> = conn
        .query_row(
            "SELECT user_id, deleted_at FROM documents WHERE id = ?1",
            [id.to_string()],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    match by_id {
        Some((owner, None)) if owner == user.to_string() => Ok(Some(id)),
        Some(_) => Err(Error::not_found()),
        None => document_with(conn, &user.to_string(), sha256)?
            .map(|id| {
                Uuid::parse_str(&id).map_err(|_| Error::internal("a stored id is not a uuid"))
            })
            .transpose(),
    }
}

/// Returns the document a file went to, and takes it out of the feed. If the document has lost its
/// body, or never got one from this file, the file is read for it.
pub fn reuse_document(
    tx: &mut WriteTx<'_>,
    user: Uuid,
    id: Uuid,
    location: Location,
    at: Millis,
    sha256: &str,
    now: Millis,
) -> Result<Document> {
    let known = existing(tx, user, id)?;
    let whole = known.content_state == ContentState::Ready;
    if !whole && hash_of(tx.conn(), &id.to_string())?.as_deref() == Some(sha256) {
        queue_document_page(tx, id, &original_address(sha256), now)?;
        set_state(
            tx,
            &user.to_string(),
            &id.to_string(),
            ContentState::Pending,
        )?;
    }
    take_out_of_feed(tx, user, id, known.location.as_str(), location, None, at)
}

/// Saves a file, or returns the document that already is that file. The boolean says which.
pub fn save_file(tx: &mut WriteTx<'_>, input: FileInput, now: Millis) -> Result<(Document, bool)> {
    let FileInput {
        id,
        user,
        location,
        at,
        file,
    } = input;
    if let Some(known) = document_for_file(tx.conn(), user, id, &file.file.sha256)? {
        let sha256 = &file.file.sha256;
        let document = reuse_document(tx, user, known, location, at, sha256, now)?;
        return Ok((document, false));
    }
    let body = &file.body;
    let title = body.title.as_deref().unwrap_or("Untitled");
    let content_id = insert_content(
        tx,
        &NewContent {
            title,
            html: &body.html,
            text: &body.text,
            word_count: body.word_count,
        },
        now,
    )?;
    insert_document(
        tx,
        &NewDocument {
            id,
            user_id: user,
            kind: file.document_kind(),
            source: DocumentSource::File,
            external_id: None,
            subscription_id: None,
            feed_entry_id: None,
            url: None,
            title,
            author: body.author.as_deref(),
            site_name: body.site_name.as_deref(),
            image_url: body.image_url.as_deref(),
            excerpt: &body.excerpt,
            word_count: body.word_count,
            published_at: body.published_at,
            content_id,
            content_state: ContentState::Ready,
            own_body: true,
            location,
            seen: false,
            tags: &[],
            sort_at: at,
            clock: at,
        },
        now,
    )?;
    set_file(tx, &id.to_string(), content_id, Some(&file))?;
    Ok((existing(tx, user, id)?, true))
}

fn existing(tx: &mut WriteTx<'_>, user: Uuid, id: Uuid) -> Result<Document> {
    super::documents::get_document(tx.conn(), user, id)?.ok_or_else(Error::not_found)
}

/// Follows a feed, or returns the subscription the person already has to it. The boolean says
/// which. A new subscriber gets the feed's most recent entries.
pub fn follow_feed(
    tx: &mut WriteTx<'_>,
    user: Uuid,
    id: Uuid,
    feed_id: i64,
    title: Option<&str>,
    folder: Option<&str>,
    now: Millis,
) -> Result<(Subscription, bool)> {
    let by_id: Option<(String, Option<Millis>)> = tx
        .conn()
        .query_row(
            "SELECT user_id, deleted_at FROM subscriptions WHERE id = ?1",
            [id.to_string()],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    match by_id {
        Some((owner, None)) if owner == user.to_string() => {
            let found = get_subscription(tx.conn(), user, id)?.ok_or_else(Error::not_found)?;
            return Ok((found, false));
        }
        Some(_) => return Err(Error::not_found()),
        None => {}
    }
    let same_feed: Option<String> = tx
        .conn()
        .query_row(
            "SELECT id FROM subscriptions WHERE user_id = ?1 AND feed_id = ?2 AND deleted_at IS NULL",
            params![user.to_string(), feed_id],
            |row| row.get(0),
        )
        .optional()?;
    if let Some(same) = same_feed {
        let same =
            Uuid::parse_str(&same).map_err(|_| Error::internal("a stored id is not a uuid"))?;
        let found = get_subscription(tx.conn(), user, same)?.ok_or_else(Error::not_found)?;
        return Ok((found, false));
    }
    insert_subscription(
        tx,
        &NewSubscription {
            id,
            user_id: user,
            feed_id,
            title,
            folder,
        },
        now,
    )?;
    fan_out_existing(tx, feed_id, user, id, now)?;
    let made = get_subscription(tx.conn(), user, id)?.ok_or_else(Error::not_found)?;
    Ok((made, true))
}

pub struct ImportedFeed {
    pub url: String,
    pub title: Option<String>,
    pub folder: Option<String>,
}

/// Follows every feed in the list. The names are the person's own: a feed is shared, so nothing
/// from the file is stored on it. Nothing is fetched here: a new feed is due at once and the
/// poller picks it up. Returns how many were added and how many were already followed.
pub fn import_feeds(
    tx: &mut WriteTx<'_>,
    user: Uuid,
    feeds: &[ImportedFeed],
    now: Millis,
) -> Result<(i64, i64)> {
    let (mut added, mut already) = (0, 0);
    for feed in feeds {
        let feed_id = upsert_feed(tx, &feed.url, &feed.url, None, now)?;
        let followed: bool = tx
            .conn()
            .query_row(
                "SELECT 1 FROM subscriptions WHERE user_id = ?1 AND feed_id = ?2 AND deleted_at IS NULL",
                params![user.to_string(), feed_id],
                |_| Ok(()),
            )
            .optional()?
            .is_some();
        if followed {
            already += 1;
            continue;
        }
        let id = Uuid::now_v7();
        insert_subscription(
            tx,
            &NewSubscription {
                id,
                user_id: user,
                feed_id,
                title: feed.title.as_deref(),
                folder: feed.folder.as_deref(),
            },
            now,
        )?;
        fan_out_existing(tx, feed_id, user, id, now)?;
        added += 1;
    }
    Ok((added, already))
}

/// The page as the person sees it, which the client sent, becomes the body of a document they
/// already have. This is how a browser extension replaces the login page that the server got. What
/// a person sent before only goes when they ask, because this time they may be the one who is
/// signed out. A body that a highlight is anchored to stays.
fn adopt_body(tx: &mut WriteTx<'_>, input: &SaveInput, id: Uuid, now: Millis) -> Result<()> {
    let Some(body) = &input.body else {
        return Ok(());
    };
    let id_text = id.to_string();
    let found: Option<(String, String, String, String, bool)> = tx
        .conn()
        .query_row(
            "SELECT d.content_state, d.title, d.source, c.html, d.own_body FROM documents d
             JOIN contents c ON c.id = d.content_id WHERE d.id = ?1",
            [&id_text],
            |row| {
                Ok((
                    row.get(0)?,
                    row.get(1)?,
                    row.get(2)?,
                    row.get(3)?,
                    row.get(4)?,
                ))
            },
        )
        .optional()?;
    let Some((state, current_title, source, current_html, sent_before)) = found else {
        return Ok(());
    };
    if source == DocumentSource::Newsletter.as_str() {
        return if input.replace {
            Err(Error::conflict("a newsletter keeps the text that was sent"))
        } else {
            Ok(())
        };
    }
    let again = state == "ready" && current_html == body.html;
    if state == "none" || again || (sent_before && !input.replace) {
        return Ok(());
    }
    if body_is_highlighted(tx.conn(), &id_text)? {
        return if input.replace {
            Err(Error::conflict(
                "a highlight is in the text that is saved, so that text stays",
            ))
        } else {
            Ok(())
        };
    }
    let title = input
        .title
        .clone()
        .filter(|title| !title.is_empty())
        .or_else(|| body.title.clone());
    // A feed names its own articles. A page fetched without a login may be called "Sign in".
    let new_title = title.filter(|_| source == "saved" || current_title == input.url);
    let content = insert_content(
        tx,
        &NewContent {
            title: new_title.as_deref().unwrap_or(&current_title),
            html: &body.html,
            text: &body.text,
            word_count: body.word_count,
        },
        now,
    )?;
    let user = input.user.to_string();
    replace_body(
        tx,
        &user,
        &id_text,
        content,
        body,
        new_title.as_deref(),
        BodyFrom::Person,
    )?;
    tx.conn().execute(
        "DELETE FROM page_fetches WHERE document_id = ?1",
        [&id_text],
    )?;
    Ok(())
}

/// The fetch state of this person's document `id`, or the one saved at `url`.
pub fn saved_state(
    conn: &rusqlite::Connection,
    user: Uuid,
    id: Uuid,
    url: &str,
) -> Result<Option<ContentState>> {
    let state: Option<String> = conn
        .query_row(
            "SELECT content_state FROM documents
             WHERE user_id = ?1 AND deleted_at IS NULL
               AND (id = ?2 OR (url = ?3 AND source <> 'newsletter')) LIMIT 1",
            params![user.to_string(), id.to_string(), url],
            |row| row.get(0),
        )
        .optional()?;
    Ok(state.map(|state| match state.as_str() {
        "pending" => ContentState::Pending,
        "failed" => ContentState::Failed,
        "none" => ContentState::None,
        _ => ContentState::Ready,
    }))
}
