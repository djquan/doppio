//! Finds where a highlight's quote sits in a body.
//!
//! The offsets a client sends are trusted only when the quote is exactly there. Otherwise the
//! quote is searched for, with its context to choose between repeats, so a highlight made on
//! an older body still anchors to the current one. A quote that cannot be found is stored
//! unanchored. The highlight is never refused.

use doppio_ingest::anchor::{Span, context, locate, slice};

use crate::api::types::Anchor;

/// The anchor to store for `quote` in the body `content_id`, whose canonical text is `text`,
/// or `None` to store it unanchored.
pub fn resolve(text: &str, content_id: i64, quote: &str, given: &Anchor) -> Option<Anchor> {
    let exact = (given.content_id == content_id)
        .then(|| {
            let span = Span {
                start: usize::try_from(given.start).ok()?,
                end: usize::try_from(given.end).ok()?,
            };
            (span.start < span.end && slice(text, span) == Some(quote)).then_some(span)
        })
        .flatten();
    let span = exact.or_else(|| locate(text, quote, &given.prefix, &given.suffix))?;
    let (prefix, suffix) = context(text, span);
    Some(Anchor {
        content_id,
        start: i64::try_from(span.start).ok()?,
        end: i64::try_from(span.end).ok()?,
        prefix,
        suffix,
    })
}

/// The words that `anchor` marks in the text it was made for.
pub fn quoted<'a>(text: &'a str, anchor: &Anchor) -> Option<&'a str> {
    let span = Span {
        start: usize::try_from(anchor.start).ok()?,
        end: usize::try_from(anchor.end).ok()?,
    };
    slice(text, span)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn anchor(content_id: i64, start: i64, end: i64) -> Anchor {
        Anchor {
            content_id,
            start,
            end,
            prefix: String::new(),
            suffix: String::new(),
        }
    }

    #[test]
    fn offsets_count_utf16_units_not_bytes_or_chars() {
        let text = "a\u{1f600}b cat";
        assert_eq!(
            resolve(text, 1, "cat", &anchor(1, 5, 8)).map(|a| a.start),
            Some(5)
        );
        assert_eq!(
            resolve(text, 1, "\u{1f600}", &anchor(1, 1, 3)).map(|a| a.end),
            Some(3)
        );
    }

    #[test]
    fn wrong_offsets_are_corrected_by_searching_for_the_quote() {
        let found = resolve("one two three", 2, "three", &anchor(2, 0, 5)).expect("found");
        assert_eq!((found.start, found.end, found.content_id), (8, 13, 2));
        assert_eq!(found.prefix, "one two ");
    }

    #[test]
    fn a_highlight_from_an_older_body_is_moved_to_the_current_one() {
        let mut old = anchor(1, 4, 7);
        old.prefix = "the ".into();
        let found = resolve("a new intro. the end of it", 9, "end", &old).expect("found");
        assert_eq!((found.content_id, found.start, found.end), (9, 17, 20));
    }

    #[test]
    fn a_quote_that_is_not_in_the_text_stays_unanchored() {
        assert!(resolve("abc", 1, "zzz", &anchor(1, 0, 3)).is_none());
        assert!(resolve("abc", 1, "c", &anchor(1, 2, 400)).is_some());
        assert!(resolve("abc", 1, "c", &anchor(1, -3, 1)).is_some());
    }

    #[test]
    fn context_is_cut_to_32_units_on_a_character_boundary() {
        let text = format!("{}q{}", "x".repeat(40), "\u{1f600}".repeat(20));
        let found = resolve(&text, 1, "q", &anchor(1, 40, 41)).expect("anchored");
        assert_eq!(found.prefix.len(), 32);
        assert_eq!(found.suffix.chars().count(), 16);
    }
}
