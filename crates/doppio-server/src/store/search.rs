use rusqlite::{Connection, params};
use uuid::Uuid;

use super::documents::{DOCUMENT_COLUMNS, document_from_row};
use super::highlights::{HIGHLIGHT_COLUMNS, highlight_from_row};
use crate::api::types::{SearchHit, SnippetPart};
use crate::error::Result;

/// Ranking looks at this many of the newest matching bodies. A word in most of a large library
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

// CROSS JOIN pins the order: matches first, then their rows. Left to itself the planner walks every
// document of the user and builds a temporary index over the matches.
fn document_sql() -> String {
    format!(
        "SELECT {DOCUMENT_COLUMNS},
            snippet(contents_fts, -1, char(1), char(2), '…', 24),
            top.rank
         FROM (
            SELECT candidate.rid, candidate.rank FROM (
                SELECT rowid AS rid, bm25(contents_fts, 8.0, 1.0) AS rank
                FROM contents_fts WHERE contents_fts MATCH ?1
                ORDER BY rowid DESC LIMIT {RANKED_CANDIDATES}
            ) candidate
            CROSS JOIN documents d ON d.content_id = candidate.rid
            WHERE d.user_id = ?2 AND d.deleted_at IS NULL
            ORDER BY candidate.rank LIMIT ?3
         ) top
         JOIN contents_fts ON contents_fts.rowid = top.rid
         JOIN documents d ON d.content_id = top.rid AND d.user_id = ?2 AND d.deleted_at IS NULL
         WHERE contents_fts MATCH ?1
         ORDER BY top.rank"
    )
}

fn highlight_sql() -> String {
    format!(
        "SELECT {HIGHLIGHT_COLUMNS}, doc.title,
            snippet(highlights_fts, -1, char(1), char(2), '…', 24),
            top.rank
         FROM (
            SELECT candidate.rid, candidate.rank FROM (
                SELECT rowid AS rid, bm25(highlights_fts, 2.0, 1.0) AS rank
                FROM highlights_fts WHERE highlights_fts MATCH ?1
                ORDER BY rowid DESC LIMIT {RANKED_CANDIDATES}
            ) candidate
            CROSS JOIN highlights h ON h.seq = candidate.rid
            WHERE h.user_id = ?2 AND h.deleted_at IS NULL
            ORDER BY candidate.rank LIMIT ?3
         ) top
         JOIN highlights_fts ON highlights_fts.rowid = top.rid
         JOIN highlights h ON h.seq = top.rid
         JOIN documents doc ON doc.id = h.document_id
         WHERE highlights_fts MATCH ?1
         ORDER BY top.rank"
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
    limit: usize,
) -> Result<Vec<SearchHit>> {
    let Some(query) = fts_query(input) else {
        return Ok(Vec::new());
    };
    let user = user_id.to_string();
    let limit = i64::try_from(limit).unwrap_or(i64::MAX);

    let mut ranked: Vec<(f64, SearchHit)> = Vec::new();
    let mut stmt = conn.prepare_cached(&document_sql())?;
    let rows = stmt.query_map(params![query, user, limit], |row| {
        let hit = SearchHit::Document {
            document: document_from_row(row)?,
            snippet: snippet_parts(&row.get::<_, String>(19)?),
        };
        Ok((row.get::<_, f64>(20)?, hit))
    })?;
    for row in rows {
        ranked.push(row?);
    }
    let mut stmt = conn.prepare_cached(&highlight_sql())?;
    let rows = stmt.query_map(params![query, user, limit], |row| {
        let hit = SearchHit::Highlight {
            highlight: highlight_from_row(row)?,
            document_title: row.get(14)?,
            snippet: snippet_parts(&row.get::<_, String>(15)?),
        };
        Ok((row.get::<_, f64>(16)?, hit))
    })?;
    for row in rows {
        ranked.push(row?);
    }
    ranked.sort_by(|a, b| a.0.total_cmp(&b.0));
    ranked.truncate(usize::try_from(limit).unwrap_or(usize::MAX));
    Ok(ranked.into_iter().map(|(_, hit)| hit).collect())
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
