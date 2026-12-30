use rusqlite::types::Value;
use rusqlite::{Connection, OptionalExtension, params, params_from_iter};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use super::EditTime;
use super::contents::{document_content_id, text_of};
use super::documents::{add_tags, last_writer_wins, restore_document};
use super::tags::{TagChange, Target};
use super::text::{Binds, Keyset, Page, Text, enum_col, tags_col, tags_json, uuid_col};
use super::tx::WriteTx;
use crate::anchoring;
use crate::api::types::{Anchor, Highlight, HighlightColor, HighlightSource, Millis};
use crate::api::validate;
use crate::error::{Error, Result};

/// The columns `highlight_from_row` reads, in order.
pub(super) const HIGHLIGHT_COLUMNS: &str = "h.id, h.document_id, h.source, h.quote, h.note, \
     h.color, h.tags, h.content_id, h.anchor_start, h.anchor_end, h.anchor_prefix, \
     h.anchor_suffix, h.position, h.highlighted_at, h.reviewed_at, h.review_interval_days";

pub(super) fn highlight_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Highlight> {
    let content_id: Option<i64> = row.get(7)?;
    let start: Option<i64> = row.get(8)?;
    let end: Option<i64> = row.get(9)?;
    let anchor = match (content_id, start, end) {
        (Some(content_id), Some(start), Some(end)) => Some(Anchor {
            content_id,
            start,
            end,
            prefix: row.get::<_, Option<String>>(10)?.unwrap_or_default(),
            suffix: row.get::<_, Option<String>>(11)?.unwrap_or_default(),
        }),
        _ => None,
    };
    Ok(Highlight {
        id: uuid_col(row, 0)?,
        document_id: uuid_col(row, 1)?,
        source: enum_col(row, 2)?,
        quote: row.get(3)?,
        note: row.get(4)?,
        color: enum_col(row, 5)?,
        tags: tags_col(row, 6)?,
        anchor,
        position: row.get(12)?,
        highlighted_at: row.get(13)?,
        reviewed_at: row.get(14)?,
        review_interval_days: row.get(15)?,
    })
}

pub fn get_highlight(conn: &Connection, user_id: Uuid, id: Uuid) -> Result<Option<Highlight>> {
    Ok(conn
        .query_row(
            &format!(
                "SELECT {HIGHLIGHT_COLUMNS} FROM highlights h
                 WHERE h.id = ?1 AND h.user_id = ?2 AND h.deleted_at IS NULL"
            ),
            params![id.to_string(), user_id.to_string()],
            highlight_from_row,
        )
        .optional()?)
}

#[derive(Debug, Default, Clone)]
pub struct HighlightFilter {
    pub document_id: Option<Uuid>,
    pub tag: Option<String>,
    pub before: Option<Keyset>,
}

pub fn list_highlights_query(
    user_id: Uuid,
    filter: &HighlightFilter,
    limit: usize,
) -> (String, Vec<Value>) {
    let mut binds = Binds::default();
    let user = binds.push(user_id.to_string());
    let mut sql = format!(
        "SELECT {HIGHLIGHT_COLUMNS} FROM highlights h WHERE h.user_id = {user} AND h.deleted_at IS NULL"
    );
    if let Some(id) = filter.document_id {
        sql += &format!(" AND h.document_id = {}", binds.push(id.to_string()));
    }
    if let Some(tag) = &filter.tag {
        sql += &format!(
            " AND EXISTS (SELECT 1 FROM json_each(h.tags) WHERE value = {})",
            binds.push(tag.clone())
        );
    }
    if let Some(before) = &filter.before {
        let at = binds.push(before.at);
        let id = binds.push(before.id.clone());
        sql += &format!(" AND (h.highlighted_at, h.id) < ({at}, {id})");
    }
    sql += &format!(
        " ORDER BY h.highlighted_at DESC, h.id DESC LIMIT {}",
        binds.push(i64::try_from(limit + 1).unwrap_or(i64::MAX))
    );
    (sql, binds.0)
}

pub fn list_highlights(
    conn: &Connection,
    user_id: Uuid,
    filter: &HighlightFilter,
    limit: usize,
) -> Result<Page<Highlight>> {
    let (sql, binds) = list_highlights_query(user_id, filter, limit);
    let mut stmt = conn.prepare_cached(&sql)?;
    let mut items = stmt
        .query_map(params_from_iter(binds), highlight_from_row)?
        .collect::<std::result::Result<Vec<_>, _>>()?;
    let next = if items.len() > limit {
        items.truncate(limit);
        items.last().map(|h| Keyset {
            at: h.highlighted_at,
            id: h.id.to_string(),
        })
    } else {
        None
    };
    Ok(Page { items, next })
}

pub struct NewHighlight {
    pub id: Uuid,
    pub document_id: Uuid,
    pub source: HighlightSource,
    pub external_id: Option<String>,
    pub quote: String,
    pub anchor: Option<Anchor>,
    pub position: Option<i64>,
    pub note: String,
    pub color: HighlightColor,
    pub tags: Vec<String>,
    pub at: Millis,
}

/// Creates a highlight, or returns the one this id already made. The boolean says which.
/// One that a Kindle made again after a restore takes what the device still has of the person's.
/// An id that is someone else's, or was deleted, is not found. A deleted document comes back:
/// the highlight may have been made offline, before the device heard of the deletion.
pub fn put_highlight(
    tx: &mut WriteTx<'_>,
    user_id: Uuid,
    new: NewHighlight,
    now: Millis,
) -> Result<(Highlight, bool)> {
    let user = user_id.to_string();
    let existing: Option<(String, Option<Millis>)> = tx
        .conn()
        .query_row(
            "SELECT user_id, deleted_at FROM highlights WHERE id = ?1",
            [new.id.to_string()],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    match existing {
        Some((owner, None)) if owner == user => {
            super::kindle::take_back(tx, user_id, &new)?;
            let highlight =
                get_highlight(tx.conn(), user_id, new.id)?.ok_or_else(Error::not_found)?;
            return Ok((highlight, false));
        }
        Some(_) => return Err(Error::not_found()),
        None => {}
    }

    let (document_id, content_id) = match document_content_id(tx.conn(), user_id, new.document_id)?
    {
        Some(content) => (new.document_id, content),
        None => {
            let live = restore_document(tx, user_id, new.document_id, now)?;
            let content = document_content_id(tx.conn(), user_id, live)?;
            (live, content.ok_or_else(Error::not_found)?)
        }
    };

    let blank = new.quote.trim().is_empty();
    if blank && !is_from_kindle(tx.conn(), document_id)? {
        return Err(Error::invalid("the quote is empty"));
    }

    let given = new
        .anchor
        .unwrap_or_else(|| somewhere_in(content_id, String::new(), String::new()));
    let anchor = text_of(tx.conn(), content_id)?
        .filter(|_| !blank)
        .and_then(|text| anchoring::resolve(&text, content_id, &new.quote, &given));
    let around = anchor.as_ref().unwrap_or(&given);

    let rev = tx.bump(&user)?.get();
    tx.conn().execute(
        "INSERT INTO highlights
           (id, user_id, document_id, source, external_id, quote, note, color, tags, content_id,
            anchor_start, anchor_end, anchor_prefix, anchor_suffix, position, highlighted_at,
            note_at, color_at, tags_at, rev)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16,
                 ?16, ?16, ?16, ?17)",
        params![
            new.id.to_string(),
            user,
            document_id.to_string(),
            new.source.as_str(),
            new.external_id,
            new.quote,
            new.note,
            new.color.as_str(),
            tags_json(&new.tags),
            anchor.as_ref().map(|a| a.content_id),
            anchor.as_ref().map(|a| a.start),
            anchor.as_ref().map(|a| a.end),
            around.prefix,
            around.suffix,
            new.position,
            new.at,
            rev,
        ],
    )?;
    let highlight = get_highlight(tx.conn(), user_id, new.id)?.ok_or_else(Error::not_found)?;
    Ok((highlight, true))
}

fn is_from_kindle(conn: &Connection, document_id: Uuid) -> Result<bool> {
    Ok(conn.query_row(
        "SELECT source = 'kindle' FROM documents WHERE id = ?1",
        [document_id.to_string()],
        |row| row.get(0),
    )?)
}

/// Where to look for a quote when only the words around it are known, if that.
fn somewhere_in(content_id: i64, prefix: String, suffix: String) -> Anchor {
    Anchor {
        content_id,
        start: 0,
        end: 0,
        prefix,
        suffix,
    }
}

/// Anchors the document's unanchored highlights to a new body where their quote is in it.
pub(super) fn place_highlights(
    tx: &mut WriteTx<'_>,
    user: &str,
    document: &str,
    content_id: i64,
    text: &str,
) -> Result<()> {
    let loose: Vec<(String, String, Anchor)> = {
        let mut stmt = tx.conn().prepare(
            "SELECT id, quote, COALESCE(anchor_prefix, ''), COALESCE(anchor_suffix, '')
             FROM highlights
             WHERE document_id = ?1 AND deleted_at IS NULL AND content_id IS NULL",
        )?;
        stmt.query_map([document], |row| {
            let around = somewhere_in(content_id, row.get(2)?, row.get(3)?);
            Ok((row.get(0)?, row.get(1)?, around))
        })?
        .collect::<std::result::Result<_, _>>()?
    };
    for (id, quote, around) in loose {
        let Some(anchor) = anchoring::resolve(text, content_id, &quote, &around) else {
            continue;
        };
        let rev = tx.bump(user)?.get();
        tx.conn().execute(
            "UPDATE highlights SET content_id = ?2, anchor_start = ?3, anchor_end = ?4,
                anchor_prefix = ?5, anchor_suffix = ?6, rev = ?7 WHERE id = ?1",
            params![
                id,
                content_id,
                anchor.start,
                anchor.end,
                anchor.prefix,
                anchor.suffix,
                rev
            ],
        )?;
    }
    Ok(())
}

#[derive(Debug, Clone)]
pub struct HighlightChange {
    pub note: Option<String>,
    /// The note the edit started from. With it the note is merged, not decided by the clock.
    pub note_was: Option<String>,
    pub color: Option<HighlightColor>,
    pub tags: Option<TagChange>,
    pub reviewed_at: Option<Millis>,
    pub review_interval_days: Option<i64>,
    pub at: EditTime,
}

const GAP: &str = "\n\n";

// Another device may have appended its text before the first device retries.
fn contains_edit(stored: &str, edit: &str) -> bool {
    stored == edit
        || stored
            .strip_prefix(edit)
            .is_some_and(|rest| rest.starts_with(GAP))
        || stored
            .strip_suffix(edit)
            .is_some_and(|rest| rest.ends_with(GAP))
        || stored.contains(&format!("{GAP}{edit}{GAP}"))
}

/// The note to keep when `new`, typed over `was`, arrives and `stored` is here. Texts written
/// apart are both kept, the stored one first. `mergeNote` in the web app follows the same rule.
pub(super) fn merge_note(stored: &str, was: &str, new: &str) -> String {
    let before = |ending: &str| stored.strip_suffix(ending)?.strip_suffix(GAP);
    let join = |first: &str, second: &str| {
        let gap = if first.is_empty() || second.is_empty() {
            ""
        } else {
            GAP
        };
        format!("{first}{gap}{second}")
    };
    if stored == was {
        return new.to_owned();
    }
    if new == was || (!new.is_empty() && contains_edit(stored, new)) {
        return stored.to_owned();
    }
    match before(was) {
        Some(theirs) if !was.is_empty() => join(theirs, new),
        _ => join(stored, new),
    }
}

/// A correction can remove all evidence of an earlier contribution from the text.
/// Clients without a separate note edit ID retry the same starting text, edit and raw time.
fn first_note_edit(
    db: &Connection,
    user: &str,
    id: &str,
    at: EditTime,
    was: &str,
    new: &str,
) -> Result<bool> {
    let Some(raw) = at.client else {
        return Ok(true);
    };
    let edit = Sha256::new()
        .chain_update(id.as_bytes())
        .chain_update(raw.to_be_bytes())
        .chain_update((was.len() as u64).to_be_bytes())
        .chain_update(was.as_bytes())
        .chain_update(new.as_bytes())
        .finalize();
    let added = db
        .prepare_cached(
            "INSERT INTO note_edits (user_id, highlight_id, edit_id)
         VALUES (?1, ?2, ?3) ON CONFLICT DO NOTHING",
        )?
        .execute(params![user, id, &edit[..]])?;
    Ok(added != 0)
}

/// The same request can return after the server clock has caught up. Keep its
/// original timestamp until the normal latest-review check rejects it.
fn new_review(
    db: &Connection,
    user: &str,
    id: &str,
    previous: Option<Millis>,
    offered: Option<Millis>,
) -> Result<Option<Millis>> {
    let Some(raw) = offered.filter(|&t| Some(t) > previous) else {
        return Ok(None);
    };
    let at = validate::clamp_at(raw);
    let retry = if raw > at {
        db.execute(
            "INSERT INTO early_reviews (user_id, highlight_id, client_at)
             VALUES (?1, ?2, ?3) ON CONFLICT DO NOTHING",
            params![user, id, raw],
        )? == 0
    } else {
        db.query_row(
            "SELECT EXISTS(SELECT 1 FROM early_reviews
             WHERE user_id = ?1 AND highlight_id = ?2 AND client_at = ?3)",
            params![user, id, raw],
            |row| row.get(0),
        )?
    };
    if retry || Some(at) <= previous {
        return Ok(None);
    }
    db.execute(
        "DELETE FROM early_reviews WHERE user_id = ?1 AND highlight_id = ?2 AND client_at <= ?3",
        params![user, id, at],
    )?;
    Ok(Some(at))
}

/// Applies `change` to one of the user's highlights, each field by its own clock.
pub fn change_highlight(
    tx: &mut WriteTx<'_>,
    user_id: Uuid,
    id: Uuid,
    change: HighlightChange,
) -> Result<Highlight> {
    let (user, id_text) = (user_id.to_string(), id.to_string());
    let (mut note, mut note_at, mut color, mut color_at, mut tags, mut tags_at, reviewed_at) = tx
        .conn()
        .query_row(
            "SELECT note, note_at, color, color_at, tags, tags_at, reviewed_at FROM highlights
             WHERE id = ?1 AND user_id = ?2 AND deleted_at IS NULL",
            params![id_text, user],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, Millis>(1)?,
                    enum_col::<HighlightColor>(row, 2)?,
                    row.get::<_, Millis>(3)?,
                    tags_col(row, 4)?,
                    row.get::<_, Millis>(5)?,
                    row.get::<_, Option<Millis>>(6)?,
                ))
            },
        )
        .optional()?
        .ok_or_else(Error::not_found)?;
    let time = |field, floor| change.at.resolve(tx, &user, &id_text, field, floor);
    let mut changed = false;
    changed |= match (change.note, change.note_was) {
        (Some(new), Some(was))
            if new == was
                || !first_note_edit(tx.conn(), &user, &id_text, change.at, &was, &new)? =>
        {
            false
        }
        (Some(new), Some(was)) => {
            let merged = merge_note(&note, &was, &new);
            let differs = merged != note;
            if differs {
                note = merged;
                note_at = note_at.max(change.at.capped);
            }
            differs
        }
        (Some(new), None) => {
            let at = time("highlight.note", note_at)?;
            last_writer_wins(&mut note, &mut note_at, Some(new), at)
        }
        (None, _) => false,
    };
    if change.color.is_some() {
        let at = time("highlight.color", color_at)?;
        changed |= last_writer_wins(&mut color, &mut color_at, change.color, at);
    }
    if let Some(edit) = change.tags {
        let at = time("highlight.tags", tags_at)?;
        changed |= edit.apply(
            tx,
            &user,
            Target::Highlight(id),
            &mut tags,
            &mut tags_at,
            at,
        )?;
    }
    let review = new_review(tx.conn(), &user, &id_text, reviewed_at, change.reviewed_at)?;
    changed |= review.is_some();
    if changed {
        let rev = tx.bump(&user)?.get();
        tx.conn().execute(
            "UPDATE highlights SET note = ?2, note_at = ?3, color = ?4, color_at = ?5,
                tags = ?6, tags_at = ?7, reviewed_at = coalesce(?8, reviewed_at), rev = ?9,
                review_interval_days = CASE WHEN ?8 IS NULL THEN review_interval_days ELSE ?11 END
             WHERE id = ?1 AND user_id = ?10",
            params![
                id_text,
                note,
                note_at,
                color.as_str(),
                color_at,
                tags_json(&tags),
                tags_at,
                review,
                rev,
                user,
                change.review_interval_days,
            ],
        )?;
    }
    get_highlight(tx.conn(), user_id, id)?.ok_or_else(Error::not_found)
}

/// Adds a note and tags to one of the user's highlights now. What is there already is not added
/// again, but a note counts as there only if it is the last one.
pub fn annotate_highlight(
    tx: &mut WriteTx<'_>,
    user_id: Uuid,
    id: Uuid,
    note: &str,
    more_tags: &[String],
    now: Millis,
) -> Result<Highlight> {
    let (note_before, had, tags_at): (String, Vec<String>, Millis) = tx
        .conn()
        .query_row(
            "SELECT note, tags, tags_at FROM highlights
             WHERE id = ?1 AND user_id = ?2 AND deleted_at IS NULL",
            params![id.to_string(), user_id.to_string()],
            |row| Ok((row.get(0)?, tags_col(row, 1)?, row.get(2)?)),
        )
        .optional()?
        .ok_or_else(Error::not_found)?;
    let tags = add_tags(had.iter(), more_tags)?;
    let change = HighlightChange {
        note: (!note.is_empty()).then(|| note.to_owned()),
        note_was: Some(String::new()),
        color: None,
        tags: (tags != had).then_some(TagChange::Replace(tags)),
        reviewed_at: None,
        review_interval_days: None,
        at: EditTime::server(now.max(tags_at + 1)),
    };
    let highlight = change_highlight(tx, user_id, id, change)?;
    if highlight.note != note_before {
        // The person could not change a longer one.
        validate::text_at_most("the whole note", &highlight.note, validate::MAX_NOTE_CHARS)?;
    }
    Ok(highlight)
}

/// Highlights words of an article, or adds to the highlight that is on them already. The boolean
/// says which. `None` if the article does not have these words. The article's own spelling of
/// them is kept.
pub fn highlight_words(
    tx: &mut WriteTx<'_>,
    user_id: Uuid,
    document_id: Uuid,
    words: &str,
    note: &str,
    tags: &[String],
    now: Millis,
) -> Result<Option<(Highlight, bool)>> {
    let content_id =
        document_content_id(tx.conn(), user_id, document_id)?.ok_or_else(Error::not_found)?;
    let text = text_of(tx.conn(), content_id)?.unwrap_or_default();
    let anywhere = somewhere_in(content_id, String::new(), String::new());
    let Some(anchor) = anchoring::resolve(&text, content_id, words, &anywhere) else {
        return Ok(None);
    };
    let quote = anchoring::quoted(&text, &anchor)
        .unwrap_or(words)
        .to_owned();
    let there: Option<String> = tx
        .conn()
        .query_row(
            "SELECT id FROM highlights
             WHERE document_id = ?1 AND user_id = ?2 AND deleted_at IS NULL
               AND (quote = ?3 OR (content_id = ?4 AND anchor_start = ?5 AND anchor_end = ?6))
             ORDER BY highlighted_at, id LIMIT 1",
            params![
                document_id.to_string(),
                user_id.to_string(),
                quote,
                content_id,
                anchor.start,
                anchor.end
            ],
            |row| row.get(0),
        )
        .optional()?;
    if let Some(id) = there {
        let id = Uuid::parse_str(&id).map_err(|_| Error::internal("a stored id is not a uuid"))?;
        let highlight = annotate_highlight(tx, user_id, id, note, tags, now)?;
        return Ok(Some((highlight, false)));
    }
    let new = NewHighlight {
        id: Uuid::now_v7(),
        document_id,
        source: HighlightSource::Doppio,
        external_id: None,
        quote,
        anchor: Some(anchor),
        position: None,
        note: note.to_owned(),
        color: HighlightColor::Yellow,
        tags: tags.to_vec(),
        at: now,
    };
    put_highlight(tx, user_id, new, now).map(Some)
}

/// Deletes one of the user's highlights as a tombstone. Deleting what is already gone succeeds.
pub fn delete_highlight(tx: &mut WriteTx<'_>, user_id: Uuid, id: Uuid, now: Millis) -> Result<()> {
    let deleted_at: Option<Option<Millis>> = tx
        .conn()
        .query_row(
            "SELECT deleted_at FROM highlights WHERE id = ?1 AND user_id = ?2",
            params![id.to_string(), user_id.to_string()],
            |row| row.get(0),
        )
        .optional()?;
    match deleted_at {
        None => Err(Error::not_found()),
        Some(Some(_)) => Ok(()),
        Some(None) => delete_highlight_in(tx, &user_id.to_string(), &id.to_string(), now),
    }
}

pub(super) fn delete_highlight_in(
    tx: &mut WriteTx<'_>,
    user: &str,
    id: &str,
    now: Millis,
) -> Result<()> {
    tx.conn().execute(
        "DELETE FROM note_edits WHERE user_id = ?1 AND highlight_id = ?2",
        params![user, id],
    )?;
    let rev = tx.bump(user)?.get();
    tx.conn().execute(
        "UPDATE highlights SET deleted_at = ?2, rev = ?3, quote = '', note = '', tags = '[]',
            content_id = NULL, anchor_start = NULL, anchor_end = NULL, anchor_prefix = NULL,
            anchor_suffix = NULL, kindle_note = NULL WHERE id = ?1 AND user_id = ?4",
        params![id, now, rev, user],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::merge_note;

    #[test]
    fn a_note_edit_replaces_what_it_started_from_and_nothing_else() {
        #[derive(serde::Deserialize)]
        struct Case {
            name: String,
            stored: String,
            was: String,
            typed: String,
            kept: String,
        }
        let cases: Vec<Case> =
            serde_json::from_str(include_str!("../../../../web/src/lib/note-cases.json"))
                .expect("shared note cases");
        assert!(!cases.is_empty());
        for Case {
            name,
            stored,
            was,
            typed,
            kept,
        } in cases
        {
            assert_eq!(merge_note(&stored, &was, &typed), kept, "{name}");
            assert_eq!(merge_note(&kept, &was, &typed), kept, "{name}, sent twice");
        }
    }

    #[test]
    fn a_merged_note_is_never_cut() {
        let (theirs, mine) = ("t".repeat(20_000), "m".repeat(20_000));
        assert_eq!(
            merge_note(&theirs, "", &mine),
            format!("{theirs}\n\n{mine}")
        );
    }
}
