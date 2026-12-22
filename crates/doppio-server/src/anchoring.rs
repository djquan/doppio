//! Checks that a highlight's quote sits where its anchor says.
//!
//! This is the one place that will call `doppio_ingest::anchor::{slice, locate}`. Until it
//! does, an anchor is kept only when the quote is exactly at its offsets, and anything else
//! is stored unanchored. The highlight is never refused.

use crate::api::types::Anchor;

const CONTEXT_UNITS: usize = 32;

/// The anchor to store for `quote`, or `None` to store it unanchored.
pub fn resolve(text: &str, quote: &str, anchor: &Anchor) -> Option<Anchor> {
    let start = usize::try_from(anchor.start).ok()?;
    let end = usize::try_from(anchor.end).ok()?;
    if start >= end || slice_utf16(text, start, end)? != quote {
        return None;
    }
    Some(Anchor {
        content_id: anchor.content_id,
        start: anchor.start,
        end: anchor.end,
        prefix: tail_units(&anchor.prefix),
        suffix: head_units(&anchor.suffix),
    })
}

/// The text between two UTF-16 offsets, or `None` if they are out of range or split a pair.
fn slice_utf16(text: &str, start: usize, end: usize) -> Option<&str> {
    let (mut units, mut from, mut to) = (0, None, None);
    for (index, ch) in text.char_indices() {
        if units == start {
            from = Some(index);
        }
        if units == end {
            to = Some(index);
            break;
        }
        units += ch.len_utf16();
    }
    if from.is_none() && units == start {
        from = Some(text.len());
    }
    if to.is_none() && units == end {
        to = Some(text.len());
    }
    text.get(from?..to?)
}

fn head_units(text: &str) -> String {
    let mut units = 0;
    text.chars()
        .take_while(|ch| {
            units += ch.len_utf16();
            units <= CONTEXT_UNITS
        })
        .collect()
}

fn tail_units(text: &str) -> String {
    let mut units = 0;
    let mut kept: Vec<char> = text
        .chars()
        .rev()
        .take_while(|ch| {
            units += ch.len_utf16();
            units <= CONTEXT_UNITS
        })
        .collect();
    kept.reverse();
    kept.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn anchor(start: i64, end: i64) -> Anchor {
        Anchor {
            content_id: 1,
            start,
            end,
            prefix: String::new(),
            suffix: String::new(),
        }
    }

    #[test]
    fn offsets_count_utf16_units_not_bytes_or_chars() {
        let text = "a😀b cat";
        assert!(resolve(text, "cat", &anchor(5, 8)).is_some());
        assert!(resolve(text, "cat", &anchor(4, 7)).is_none());
        assert!(resolve(text, "😀", &anchor(1, 3)).is_some());
    }

    #[test]
    fn an_offset_inside_a_surrogate_pair_is_unanchored() {
        assert!(resolve("a😀b", "b", &anchor(2, 4)).is_none());
        assert!(resolve("a😀b", "😀", &anchor(1, 2)).is_none());
    }

    #[test]
    fn the_end_of_the_text_is_a_valid_offset() {
        assert!(resolve("abc", "c", &anchor(2, 3)).is_some());
        assert!(resolve("abc", "c", &anchor(2, 4)).is_none());
    }

    #[test]
    fn context_is_cut_to_32_units_on_a_character_boundary() {
        let mut a = anchor(0, 1);
        a.prefix = "x".repeat(40);
        a.suffix = "😀".repeat(20);
        let kept = resolve("q", "q", &a).expect("anchored");
        assert_eq!(kept.prefix.len(), 32);
        assert_eq!(kept.suffix.chars().count(), 16);
    }
}
