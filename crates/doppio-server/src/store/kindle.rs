//! Books and highlights that a client read from a Kindle notebook.

use rusqlite::{Connection, OptionalExtension, params};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use super::contents::{NewContent, empty_content, insert_content};
use super::documents::{NewDocument, get_document, insert_document};
use super::highlights::{NewHighlight, get_highlight, merge_note};
use super::text::{Text, enum_col, opt_uuid_col, tags_json};
use super::tx::WriteTx;
use crate::api::types::{
    ContentState, Document, DocumentKind, DocumentSource, HighlightColor, HighlightSource,
    KindleBook, KindleBookResult, KindleHighlight, Location, Millis,
};
use crate::error::{Error, Result};

const ID_TIME_BITS: u32 = 48;

/// The largest `offset` of a highlight that fits in its id.
pub const MAX_KINDLE_OFFSET: i64 = (1 << ID_TIME_BITS) - 1;

pub struct KindleBookInput {
    pub user: Uuid,
    pub asin: String,
    pub title: String,
    pub author: Option<String>,
    /// A path on this server.
    pub cover: Option<String>,
    pub marker: Option<String>,
    pub at: Millis,
    pub highlights: Vec<KindleHighlight>,
}

/// The same thing in Kindle always gets the same id, so a book that is read again after an older
/// backup was restored finds the rows that a device gave back. It is a UUIDv7 with the place in
/// the book where the time goes, so the ids of a book's highlights sort in reading order.
fn kindle_id(user: Uuid, name: &str, offset: i64) -> Uuid {
    let digest = Sha256::new()
        .chain_update(user.as_bytes())
        .chain_update(name.as_bytes())
        .finalize();
    let mut random = [0u8; 10];
    random.copy_from_slice(&digest[..10]);
    let place = u64::try_from(offset.clamp(0, MAX_KINDLE_OFFSET)).unwrap_or(0);
    uuid::Builder::from_unix_timestamp_millis(place, &random).into_uuid()
}

pub fn list_kindle_books(conn: &Connection, user_id: Uuid) -> Result<Vec<KindleBook>> {
    let mut stmt = conn.prepare_cached(
        "SELECT d.external_id, iif(d.deleted_at IS NULL, d.id, NULL), b.marker, b.read_at
         FROM documents d
         LEFT JOIN kindle_books b ON b.user_id = d.user_id AND b.asin = d.external_id
         WHERE d.user_id = ?1 AND d.source = 'kindle' AND d.external_id IS NOT NULL
         ORDER BY d.external_id",
    )?;
    let books = stmt
        .query_map([user_id.to_string()], |row| {
            Ok(KindleBook {
                asin: row.get(0)?,
                document_id: opt_uuid_col(row, 1)?,
                marker: row.get(2)?,
                read_at: row.get(3)?,
            })
        })?
        .collect::<std::result::Result<_, _>>()?;
    Ok(books)
}

/// Adds what is new and applies what changed in Kindle. Whatever `input` leaves out stays as it is,
/// and whatever the person deleted here stays deleted.
pub fn sync_kindle_book(
    tx: &mut WriteTx<'_>,
    input: &KindleBookInput,
    now: Millis,
) -> Result<KindleBookResult> {
    let mut result = KindleBookResult {
        document: None,
        added: 0,
        updated: 0,
        unchanged: 0,
        deleted: 0,
    };
    let Some(document) = put_book(tx, input, now)? else {
        result.deleted = i64::try_from(input.highlights.len()).unwrap_or(i64::MAX);
        return Ok(result);
    };
    for highlight in &input.highlights {
        *match put_kindle_highlight(tx, input, document, highlight)? {
            Outcome::Added => &mut result.added,
            Outcome::Updated => &mut result.updated,
            Outcome::Unchanged => &mut result.unchanged,
            Outcome::Deleted => &mut result.deleted,
        } += 1;
    }
    if let Some(marker) = &input.marker {
        tx.conn().execute(
            "INSERT INTO kindle_books (user_id, asin, marker, read_at) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT (user_id, asin) DO UPDATE SET marker = ?3, read_at = ?4",
            params![input.user.to_string(), input.asin, marker, now],
        )?;
    }
    result.document = get_document(tx.conn(), input.user, document)?;
    Ok(result)
}

/// The id of the book's document, made or brought up to date. `None` if the person deleted it.
fn put_book(tx: &mut WriteTx<'_>, input: &KindleBookInput, now: Millis) -> Result<Option<Uuid>> {
    let user = input.user.to_string();
    let new_id = kindle_id(input.user, &input.asin, 0);
    let known = tx
        .conn()
        .query_row(
            "SELECT id, deleted_at IS NOT NULL, title, author, image_url, content_id,
                    external_id IS NULL
             FROM documents
             WHERE user_id = ?1 AND (id = ?3 OR (source = 'kindle' AND external_id = ?2))",
            params![user, input.asin, new_id.to_string()],
            |row| {
                Ok((
                    super::text::uuid_col(row, 0)?,
                    row.get::<_, bool>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, Option<String>>(3)?,
                    row.get::<_, Option<String>>(4)?,
                    row.get::<_, i64>(5)?,
                    row.get::<_, bool>(6)?,
                ))
            },
        )
        .optional()?;
    let Some((id, deleted, title, author, cover, content, returned)) = known else {
        let book = NewBook {
            id: new_id,
            user: input.user,
            asin: Some(&input.asin),
            title: &input.title,
            author: input.author.as_deref(),
            cover: input.cover.as_deref(),
            tags: &[],
            at: input.at,
        };
        insert_book(tx, &book, now)?;
        return Ok(Some(new_id));
    };
    if deleted {
        return Ok(None);
    }
    let new_author = input.author.as_ref().or(author.as_ref());
    let new_cover = input.cover.as_ref().or(cover.as_ref());
    let renamed = title != input.title || new_author != author.as_ref();
    let unsearchable = content == empty_content(tx, now)?;
    if renamed || unsearchable || returned || new_cover != cover.as_ref() {
        let content_id = if renamed || unsearchable {
            searchable(tx, &input.title, new_author.map(String::as_str), now)?
        } else {
            content
        };
        let rev = tx.bump(&user)?.get();
        tx.conn().execute(
            "UPDATE documents SET title = ?2, author = ?3, image_url = ?4, content_id = ?5, rev = ?6,
                external_id = ?7
             WHERE id = ?1",
            params![
                id.to_string(),
                input.title,
                new_author,
                new_cover,
                content_id,
                rev,
                input.asin
            ],
        )?;
    }
    Ok(Some(id))
}

struct NewBook<'a> {
    id: Uuid,
    user: Uuid,
    asin: Option<&'a str>,
    title: &'a str,
    author: Option<&'a str>,
    cover: Option<&'a str>,
    tags: &'a [String],
    at: Millis,
}

fn insert_book(tx: &mut WriteTx<'_>, book: &NewBook<'_>, now: Millis) -> Result<()> {
    let content_id = searchable(tx, book.title, book.author, now)?;
    insert_document(
        tx,
        &NewDocument {
            id: book.id,
            user_id: book.user,
            kind: DocumentKind::Book,
            source: DocumentSource::Kindle,
            external_id: book.asin,
            subscription_id: None,
            feed_entry_id: None,
            url: None,
            title: book.title,
            author: book.author,
            site_name: None,
            image_url: book.cover,
            excerpt: "",
            word_count: 0,
            published_at: None,
            content_id,
            content_state: ContentState::None,
            own_body: false,
            location: Location::Archive,
            seen: false,
            tags: book.tags,
            sort_at: book.at,
            clock: book.at,
        },
        now,
    )
}

pub struct ReturnedBook {
    pub id: Uuid,
    pub user: Uuid,
    pub title: String,
    pub author: Option<String>,
    pub tags: Vec<String>,
    pub at: Millis,
}

/// Takes back a book that a device still has, after an older backup was restored. The next read of
/// the notebook knows it by its id. If the notebook was read first, the book takes only the tags, and
/// only when nobody changed them there. The boolean says whether it was missing.
/// An id that is someone else's, or was deleted, is not found.
pub fn return_book(
    tx: &mut WriteTx<'_>,
    book: &ReturnedBook,
    now: Millis,
) -> Result<(Document, bool)> {
    let known: bool = tx.conn().query_row(
        "SELECT EXISTS (SELECT 1 FROM documents WHERE id = ?1)",
        [book.id.to_string()],
        |row| row.get(0),
    )?;
    if !known {
        let new = NewBook {
            id: book.id,
            user: book.user,
            asin: None,
            title: &book.title,
            author: book.author.as_deref(),
            cover: None,
            tags: &book.tags,
            at: book.at,
        };
        insert_book(tx, &new, now)?;
    } else if !book.tags.is_empty() {
        let user = book.user.to_string();
        let untouched: bool = tx.conn().query_row(
            "SELECT EXISTS (SELECT 1 FROM documents
                WHERE id = ?1 AND user_id = ?2 AND source = 'kindle' AND deleted_at IS NULL
                    AND tags = '[]' AND tags_at = progress_at)",
            params![book.id.to_string(), user],
            |row| row.get(0),
        )?;
        if untouched {
            let rev = tx.bump(&user)?.get();
            tx.conn().execute(
                "UPDATE documents SET tags = ?2, rev = ?3 WHERE id = ?1",
                params![book.id.to_string(), tags_json(&book.tags), rev],
            )?;
        }
    }
    let document = get_document(tx.conn(), book.user, book.id)?.ok_or_else(Error::not_found)?;
    Ok((document, !known))
}

/// A body with no text, whose title makes search find the book by its title and author.
fn searchable(tx: &mut WriteTx<'_>, title: &str, author: Option<&str>, now: Millis) -> Result<i64> {
    let title = [Some(title), author]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" ");
    let content = NewContent {
        title: &title,
        html: "",
        text: "",
        word_count: 0,
    };
    insert_content(tx, &content, now)
}

enum Outcome {
    Added,
    Updated,
    Unchanged,
    Deleted,
}

#[derive(PartialEq)]
struct Stored {
    quote: String,
    note: String,
    color: HighlightColor,
    position: Option<i64>,
    source: HighlightSource,
    external_id: Option<String>,
    kindle_note: Option<String>,
    /// Nobody here picked the color. Kindle's own colors have no time.
    color_is_kindles: bool,
}

fn put_kindle_highlight(
    tx: &mut WriteTx<'_>,
    input: &KindleBookInput,
    document: Uuid,
    incoming: &KindleHighlight,
) -> Result<Outcome> {
    let user = input.user.to_string();
    let name = format!("{}:{}", input.asin, incoming.external_id);
    let new_id = kindle_id(input.user, &name, incoming.offset);
    let known = tx
        .conn()
        .query_row(
            "SELECT quote, note, color, position, source, external_id, kindle_note, color_at = 0,
                    deleted_at IS NOT NULL, id
             FROM highlights
             WHERE user_id = ?2 AND (id = ?1 OR (source = 'kindle' AND external_id = ?3))",
            params![new_id.to_string(), user, name],
            |row| {
                let stored = Stored {
                    quote: row.get(0)?,
                    note: row.get(1)?,
                    color: enum_col(row, 2)?,
                    position: row.get(3)?,
                    source: enum_col(row, 4)?,
                    external_id: row.get(5)?,
                    kindle_note: row.get(6)?,
                    color_is_kindles: row.get(7)?,
                };
                Ok((stored, row.get::<_, bool>(8)?, row.get::<_, String>(9)?))
            },
        )
        .optional()?;
    let Some((stored, deleted, id)) = known else {
        let rev = tx.bump(&user)?.get();
        tx.conn().execute(
            "INSERT INTO highlights
               (id, user_id, document_id, source, external_id, quote, note, color, tags, position,
                highlighted_at, note_at, color_at, tags_at, kindle_note, rev)
             VALUES (?1, ?2, ?3, 'kindle', ?4, ?5, ?6, ?7, '[]', ?8, ?9, ?9, 0, ?9, ?6, ?10)",
            params![
                new_id.to_string(),
                user,
                document.to_string(),
                name,
                incoming.quote,
                incoming.note,
                incoming.color.unwrap_or(HighlightColor::Yellow).as_str(),
                incoming.position,
                input.at,
                rev
            ],
        )?;
        return Ok(Outcome::Added);
    };
    if deleted {
        return Ok(Outcome::Deleted);
    }
    let merged = merge(&stored, incoming, name);
    if merged == stored {
        return Ok(Outcome::Unchanged);
    }
    let rev = tx.bump(&user)?.get();
    tx.conn().execute(
        "UPDATE highlights SET quote = ?2, note = ?3, color = ?4, position = ?5, source = ?6,
            external_id = ?7, kindle_note = ?8, rev = ?9
         WHERE id = ?1",
        params![
            id,
            merged.quote,
            merged.note,
            merged.color.as_str(),
            merged.position,
            merged.source.as_str(),
            merged.external_id,
            merged.kindle_note,
            rev
        ],
    )?;
    Ok(Outcome::Updated)
}

/// After an older backup was restored, the notebook can be read before a device gives back what the
/// person did to a highlight. Each of note, color and tags is taken as long as nobody touched it
/// since Kindle made the row. A second device with older ones then changes nothing.
pub(super) fn take_back(tx: &mut WriteTx<'_>, user: Uuid, given: &NewHighlight) -> Result<()> {
    let id = given.id.to_string();
    let untouched: Option<(bool, bool, bool)> = tx
        .conn()
        .query_row(
            "SELECT note IS kindle_note AND note_at = highlighted_at, color_at = 0,
                    tags = '[]' AND tags_at = highlighted_at
             FROM highlights WHERE id = ?1 AND source = 'kindle'",
            [&id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()?;
    let Some((note, color, tags)) = untouched else {
        return Ok(());
    };
    let known = get_highlight(tx.conn(), user, given.id)?.ok_or_else(Error::not_found)?;
    let note = note && !given.note.trim().is_empty() && given.note != known.note;
    let color = color && given.color != known.color;
    let tags = tags && !given.tags.is_empty();
    if !(note || color || tags) {
        return Ok(());
    }
    let rev = tx.bump(&user.to_string())?.get();
    tx.conn().execute(
        "UPDATE highlights SET note = iif(?2, ?3, note), color = iif(?4, ?5, color),
            color_at = iif(?4, max(highlighted_at, 1), color_at), tags = iif(?6, ?7, tags),
            rev = ?8
         WHERE id = ?1",
        params![
            id,
            note,
            given.note,
            color,
            given.color.as_str(),
            tags,
            tags_json(&given.tags),
            rev
        ],
    )?;
    Ok(())
}

/// Takes from Kindle what changed there since it was last read. A page that shows less than before
/// takes nothing away, because it may only have loaded badly.
fn merge(stored: &Stored, incoming: &KindleHighlight, name: String) -> Stored {
    let shorter = incoming.quote.chars().count() < stored.quote.chars().count();
    let cut = incoming.quote.trim().is_empty() || (incoming.truncated && shorter);
    let quote = if cut { &stored.quote } else { &incoming.quote };

    let (note, kindle_note) = match &stored.kindle_note {
        _ if incoming.note.trim().is_empty() => (stored.note.clone(), stored.kindle_note.clone()),
        Some(last) if *last == incoming.note => (stored.note.clone(), Some(last.clone())),
        None if !stored.note.is_empty() => (stored.note.clone(), Some(incoming.note.clone())),
        last => {
            let was = last.as_deref().unwrap_or_default();
            let note = merge_note(&stored.note, was, &incoming.note);
            (note, Some(incoming.note.clone()))
        }
    };
    let color = match incoming.color {
        Some(new) if stored.color_is_kindles => new,
        _ => stored.color,
    };
    Stored {
        quote: quote.clone(),
        note,
        color,
        position: incoming.position.or(stored.position),
        source: HighlightSource::Kindle,
        external_id: Some(name),
        kindle_note,
        color_is_kindles: stored.color_is_kindles,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_id_is_the_same_every_time_differs_between_people_and_sorts_by_place_in_the_book() {
        let (alice, bob) = (Uuid::now_v7(), Uuid::now_v7());
        assert_eq!(kindle_id(alice, "B0:h", 7), kindle_id(alice, "B0:h", 7));
        assert_ne!(kindle_id(alice, "B0:h", 7), kindle_id(bob, "B0:h", 7));
        assert_eq!(kindle_id(alice, "B0:h", 7).get_version_num(), 7);
        let places = [0, 9, 10, 255, 256, 70_000, MAX_KINDLE_OFFSET];
        let ids: Vec<String> = places
            .iter()
            .map(|place| kindle_id(alice, &format!("B0:{place}"), *place).to_string())
            .collect();
        assert!(ids.is_sorted(), "{ids:?}");
    }
}
