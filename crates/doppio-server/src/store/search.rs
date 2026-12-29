use rusqlite::{Connection, params};
use uuid::Uuid;

use super::documents::{DOCUMENT_COLUMNS, document_from_row};
use super::highlights::{HIGHLIGHT_COLUMNS, highlight_from_row};
use crate::api::types::{SearchHit, SearchScope, SnippetPart};
use crate::error::Result;

/// Ranking looks at this many of the person's newest matches. A word in most of a large library
/// would otherwise score every document, and the newest are what a reader wants first.
const RANKED_CANDIDATES: i64 = 5000;
const MIN_PREFIX_CHARS: usize = 2;
const MAX_WORDS: usize = 12;
const MAX_WORD_LEN: usize = 64;
/// SQLite counts words, and a stranger's page may hold a word of any length.
const MAX_PART_CHARS: usize = 300;
const MATCH_START: char = '\u{1}';
const MATCH_END: char = '\u{2}';

/// An FTS5 query from whatever a person typed. Only letters and digits survive, each word is
/// quoted, and the last one matches as a prefix once it has two characters, so nothing typed can
/// be FTS syntax.
pub fn fts_query(input: &str) -> Option<String> {
    let words: Vec<String> = input
        .split(|ch: char| !ch.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .take(MAX_WORDS)
        .map(|word| word.chars().take(MAX_WORD_LEN).collect())
        .collect();
    let last = words.len().checked_sub(1)?;
    Some(
        words
            .iter()
            .enumerate()
            .map(|(index, word)| {
                let prefix = index == last && word.chars().count() >= MIN_PREFIX_CHARS;
                let star = if prefix { "*" } else { "" };
                format!("\"{word}\"{star}")
            })
            .collect::<Vec<_>>()
            .join(" "),
    )
}

// An equality lookup on the FTS rowid repeats the whole prefix search for each result.
// The unary + keeps SQLite from turning IN into those lookups. Scan the matching range
// once, making snippets only for the winning ids. Both materialized sets have at most 50
// rows, so the same hint on their join avoids building a temporary index.
fn snippets(index: &str) -> String {
    format!(
        "snippets AS MATERIALIZED (
            SELECT rowid AS source, snippet({index}, -1, char(1), char(2), '…', 24) AS snippet
            FROM {index}
            WHERE {index} MATCH ?1
              AND rowid BETWEEN (SELECT min(source) FROM top) AND (SELECT max(source) FROM top)
              AND +rowid IN (SELECT source FROM top)
         )"
    )
}

// CROSS JOIN keeps the FTS matches first so the planner does not walk the person's whole library.
// The content index includes the document rowid. Only the winners need the full document.
fn document_sql() -> String {
    format!(
        "WITH top AS MATERIALIZED (
            SELECT * FROM (
                SELECT mine.rowid AS doc_rowid, contents_fts.rowid AS source, bm25(contents_fts, 8.0, 1.0) AS rank
                FROM contents_fts CROSS JOIN documents mine ON mine.content_id = contents_fts.rowid
                WHERE contents_fts MATCH ?1 AND mine.user_id = ?2 AND mine.deleted_at IS NULL
                ORDER BY contents_fts.rowid DESC LIMIT {RANKED_CANDIDATES}
            ) ORDER BY rank LIMIT ?3
         ), {}
         SELECT {DOCUMENT_COLUMNS}, snippets.snippet, top.rank
         FROM top JOIN documents d ON d.rowid = top.doc_rowid AND d.user_id = ?2
         CROSS JOIN snippets ON +snippets.source = +top.source
         WHERE top.rank <= ?4
         ORDER BY top.rank",
        snippets("contents_fts")
    )
}

fn highlight_sql() -> String {
    format!(
        "WITH top AS MATERIALIZED (
            SELECT * FROM (
                SELECT mine.seq AS source, bm25(highlights_fts, 2.0, 1.0) AS rank
                FROM highlights_fts CROSS JOIN highlights mine ON mine.seq = highlights_fts.rowid
                WHERE highlights_fts MATCH ?1 AND mine.user_id = ?2 AND mine.deleted_at IS NULL
                ORDER BY highlights_fts.rowid DESC LIMIT {RANKED_CANDIDATES}
            ) ORDER BY rank LIMIT ?3
         ), {}
         SELECT {HIGHLIGHT_COLUMNS}, doc.title AS document_title, snippets.snippet, top.rank
         FROM top JOIN highlights h ON h.seq = top.source AND h.user_id = ?2
         JOIN documents doc ON doc.id = h.document_id AND doc.user_id = ?2
         CROSS JOIN snippets ON +snippets.source = +top.source
         ORDER BY top.rank",
        snippets("highlights_fts")
    )
}

/// The statements `search` runs, with the columns filled in.
pub fn search_queries() -> [String; 2] {
    [document_sql(), highlight_sql()]
}

pub fn search(
    conn: &Connection,
    user_id: Uuid,
    input: &str,
    scope: Option<SearchScope>,
    limit: usize,
) -> Result<Vec<SearchHit>> {
    let Some(query) = fts_query(input) else {
        return Ok(Vec::new());
    };
    let user = user_id.to_string();
    let page = i64::try_from(limit).unwrap_or(i64::MAX);
    let highlights = if scope == Some(SearchScope::Articles) {
        Vec::new()
    } else {
        matching_highlights(conn, &query, &user, page)?
    };

    // A full page of better highlights can save the whole second pass over article text.
    // Lower ranks win. Keep tied documents first, as in the stable sort below.
    let cutoff = highlights
        .get(limit.saturating_sub(1))
        .map_or(f64::INFINITY, |hit| hit.0);
    let mut ranked = if scope == Some(SearchScope::Highlights) {
        Vec::new()
    } else {
        matching_documents(conn, &query, &user, page, cutoff)?
    };
    ranked.extend(highlights);
    ranked.sort_by(|a, b| a.0.total_cmp(&b.0));
    ranked.truncate(limit);
    Ok(ranked.into_iter().map(|(_, hit)| hit).collect())
}

fn matching_highlights(
    conn: &Connection,
    query: &str,
    user: &str,
    page: i64,
) -> rusqlite::Result<Vec<(f64, SearchHit)>> {
    let mut stmt = conn.prepare_cached(&highlight_sql())?;
    let rows = stmt.query_map(params![query, user, page], |row| {
        let hit = SearchHit::Highlight {
            highlight: highlight_from_row(row)?,
            document_title: row.get("document_title")?,
            snippet: snippet_parts(&row.get::<_, String>("snippet")?),
        };
        Ok((row.get::<_, f64>("rank")?, hit))
    })?;
    rows.collect()
}

fn matching_documents(
    conn: &Connection,
    query: &str,
    user: &str,
    page: i64,
    cutoff: f64,
) -> rusqlite::Result<Vec<(f64, SearchHit)>> {
    let mut stmt = conn.prepare_cached(&document_sql())?;
    let rows = stmt.query_map(params![query, user, page, cutoff], |row| {
        let hit = SearchHit::Document {
            document: document_from_row(row)?,
            snippet: snippet_parts(&row.get::<_, String>("snippet")?),
        };
        Ok((row.get::<_, f64>("rank")?, hit))
    })?;
    rows.collect()
}

/// Splits a snippet at the markers SQLite put around matches. No HTML is involved.
pub fn snippet_parts(snippet: &str) -> Vec<SnippetPart> {
    let mut parts = Vec::new();
    let mut text = String::new();
    let mut matched = false;
    let mut flush = |text: &mut String, matched: bool| {
        if !text.is_empty() {
            parts.push(SnippetPart {
                text: without_middle(std::mem::take(text)),
                matched,
            });
        }
    };
    for ch in snippet.chars() {
        match ch {
            MATCH_START => {
                flush(&mut text, matched);
                matched = true;
            }
            MATCH_END => {
                flush(&mut text, matched);
                matched = false;
            }
            _ => text.push(ch),
        }
    }
    flush(&mut text, matched);
    parts
}

/// Both ends of a long text stay, because a match is next to one of them.
fn without_middle(text: String) -> String {
    let count = text.chars().count();
    if count <= MAX_PART_CHARS {
        return text;
    }
    let half = MAX_PART_CHARS / 2;
    let start = text.chars().take(half);
    let end = text.chars().skip(count - half);
    start.chain(['…']).chain(end).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hostile_input_becomes_quoted_words() {
        assert_eq!(fts_query("foo bar").as_deref(), Some("\"foo\" \"bar\"*"));
        assert_eq!(fts_query("foo b").as_deref(), Some("\"foo\" \"b\""));
        assert_eq!(
            fts_query("\"unbalanced OR NEAR( title:x *").as_deref(),
            Some("\"unbalanced\" \"OR\" \"NEAR\" \"title\" \"x\"")
        );
        assert_eq!(fts_query("  -- ()* \" "), None);
        assert_eq!(fts_query(""), None);
    }

    #[test]
    fn words_and_their_count_are_capped() {
        let long = "a".repeat(500);
        let query = fts_query(&long).expect("a query");
        assert_eq!(query.len(), MAX_WORD_LEN + 3);
        let many = "w ".repeat(100);
        assert_eq!(
            fts_query(&many).expect("a query").matches('"').count(),
            MAX_WORDS * 2
        );
    }

    #[test]
    fn a_snippet_splits_into_matched_and_plain_parts() {
        let parts = snippet_parts("…the \u{1}cat\u{2} sat on \u{1}mat\u{2}");
        let shown: Vec<(&str, bool)> = parts.iter().map(|p| (p.text.as_str(), p.matched)).collect();
        assert_eq!(
            shown,
            [
                ("…the ", false),
                ("cat", true),
                (" sat on ", false),
                ("mat", true)
            ]
        );
    }

    #[test]
    fn a_long_word_keeps_only_the_ends_that_touch_a_match() {
        let word = format!("a{}z", "x".repeat(200_000));
        let parts = snippet_parts(&format!("{word} \u{1}cat\u{2} {word}"));
        let sizes: Vec<usize> = parts.iter().map(|p| p.text.chars().count()).collect();
        assert_eq!(sizes, [MAX_PART_CHARS + 1, 3, MAX_PART_CHARS + 1]);
        assert!(parts[0].text.starts_with('a') && parts[0].text.ends_with("xz "));
        assert!(parts[2].text.starts_with(" ax") && parts[2].text.ends_with('z'));
    }
}
