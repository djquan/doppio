//! Checks on what clients send, shared by the handlers.

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use uuid::Uuid;

use super::types::Millis;
use crate::error::{Error, Result};
use crate::now_ms;
use crate::store::Keyset;

const MAX_TAGS: usize = 50;
const MAX_TAG_CHARS: usize = 64;
pub const MAX_QUOTE_CHARS: usize = 20_000;
pub const MAX_NOTE_CHARS: usize = 20_000;

/// A person's `at` cannot be in the future, or a phone with a wrong clock would win every
/// later edit.
pub fn clamp_at(at: Millis) -> Millis {
    at.clamp(0, now_ms())
}

pub fn tags(tags: Vec<String>) -> Result<Vec<String>> {
    let mut clean: Vec<String> = Vec::new();
    for tag in tags {
        let tag = tag.trim().to_owned();
        if tag.is_empty() || clean.contains(&tag) {
            continue;
        }
        if tag.chars().count() > MAX_TAG_CHARS {
            return Err(Error::invalid(format!(
                "a tag is at most {MAX_TAG_CHARS} characters"
            )));
        }
        clean.push(tag);
    }
    if clean.len() > MAX_TAGS {
        return Err(Error::invalid(format!("at most {MAX_TAGS} tags")));
    }
    Ok(clean)
}

pub fn text_at_most(label: &str, text: &str, max_chars: usize) -> Result<()> {
    if text.chars().count() > max_chars {
        return Err(Error::invalid(format!(
            "{label} is at most {max_chars} characters"
        )));
    }
    Ok(())
}

pub fn client_id(id: Uuid) -> Result<()> {
    if id.get_version_num() != 7 {
        return Err(Error::invalid("ids are UUIDv7"));
    }
    Ok(())
}

pub fn limit(asked: Option<u32>, default: usize, max: usize) -> usize {
    asked
        .map_or(default, |limit| usize::try_from(limit).unwrap_or(max))
        .clamp(1, max)
}

pub fn encode_cursor(keyset: &Keyset) -> String {
    URL_SAFE_NO_PAD.encode(format!("{}:{}", keyset.at, keyset.id))
}

pub fn decode_cursor(cursor: &str) -> Result<Keyset> {
    let bad = || Error::invalid("the cursor is not one this server made");
    let bytes = URL_SAFE_NO_PAD.decode(cursor).map_err(|_| bad())?;
    let text = String::from_utf8(bytes).map_err(|_| bad())?;
    let (at, id) = text.split_once(':').ok_or_else(bad)?;
    let id = Uuid::parse_str(id).map_err(|_| bad())?;
    Ok(Keyset {
        at: at.parse().map_err(|_| bad())?,
        id: id.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cursor_round_trips_and_garbage_is_invalid() {
        let keyset = Keyset {
            at: 1_700_000_000_000,
            id: Uuid::now_v7().to_string(),
        };
        assert_eq!(
            decode_cursor(&encode_cursor(&keyset)).expect("decodes"),
            keyset
        );
        assert!(decode_cursor("!!!").is_err());
        assert!(decode_cursor(&URL_SAFE_NO_PAD.encode("1:not-a-uuid")).is_err());
    }

    #[test]
    fn tags_are_trimmed_deduplicated_and_bounded() {
        let clean = tags(vec![" a ".into(), "a".into(), String::new(), "b".into()]).expect("valid");
        assert_eq!(clean, ["a", "b"]);
        assert!(tags(vec!["x".repeat(65)]).is_err());
        assert!(tags((0..51).map(|n| n.to_string()).collect()).is_err());
    }

    #[test]
    fn the_future_is_clamped_to_now() {
        assert!(clamp_at(i64::MAX) <= now_ms());
        assert_eq!(clamp_at(-5), 0);
    }
}
