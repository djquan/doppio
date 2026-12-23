//! Turning the bytes of a page or a feed into text.

use std::borrow::Cow;

use encoding_rs::{Encoding, UTF_8, UTF_16BE, UTF_16LE};

const SNIFF_BYTES: usize = 4096;

/// The text of a page. The charset comes from a byte order mark, else from the `Content-Type`
/// header, else from an XML declaration or a `<meta>` tag near the top, else it is UTF-8.
pub fn decode_text(bytes: &[u8], content_type: Option<&str>) -> String {
    let encoding = Encoding::for_bom(bytes)
        .map(|(encoding, _)| encoding)
        .or_else(|| content_type.and_then(charset_of_header))
        .or_else(|| {
            declaration(bytes)
                .and_then(|text| charset_after(b"encoding", text))
                .or_else(|| charset_of_meta(bytes))
                .map(|says| if is_utf16(says) { UTF_8 } else { says })
        })
        .unwrap_or(UTF_8);
    encoding.decode(bytes).0.into_owned()
}

/// A feed as its parser can read it. The parser goes by a byte order mark and the XML declaration.
/// What is left are feeds that only the `Content-Type` header describes. Many servers send one
/// that is wrong, so it counts only when the bytes are not UTF-8.
pub fn feed_bytes<'b>(bytes: &'b [u8], content_type: Option<&str>) -> Cow<'b, [u8]> {
    if Encoding::for_bom(bytes).is_some() {
        return bytes.into();
    }
    if let Some(text) = declaration(bytes)
        && let Some(says) = charset_after(b"encoding", text)
    {
        let start = if is_utf16(says) { text.len() } else { 0 };
        return bytes[start..].into();
    }
    match content_type.and_then(charset_of_header) {
        Some(encoding) if std::str::from_utf8(bytes).is_err() => {
            encoding.decode(bytes).0.into_owned().into_bytes().into()
        }
        _ => bytes.into(),
    }
}

/// A label that could be read as ASCII is not in UTF-16.
fn is_utf16(says: &'static Encoding) -> bool {
    says == UTF_16LE || says == UTF_16BE
}

fn charset_of_header(content_type: &str) -> Option<&'static Encoding> {
    content_type.split(';').skip(1).find_map(|param| {
        let (name, value) = param.split_once('=')?;
        name.trim()
            .eq_ignore_ascii_case("charset")
            .then(|| Encoding::for_label(value.trim().trim_matches('"').as_bytes()))
            .flatten()
    })
}

/// The XML declaration at the start.
fn declaration(bytes: &[u8]) -> Option<&[u8]> {
    let head = &bytes[..bytes.len().min(SNIFF_BYTES)];
    let end = find(head, b"?>").filter(|_| head.starts_with(b"<?xml"))?;
    Some(&head[..end + 2])
}

fn charset_of_meta(bytes: &[u8]) -> Option<&'static Encoding> {
    let head = bytes[..bytes.len().min(SNIFF_BYTES)].to_ascii_lowercase();
    let mut rest = head.as_slice();
    while let Some(at) = find(rest, b"<meta") {
        rest = &rest[at + 5..];
        let tag = &rest[..find(rest, b">").unwrap_or(rest.len())];
        if tag.starts_with(b"/") || tag.first().is_some_and(u8::is_ascii_whitespace) {
            let charset = charset_after(b"charset", tag);
            if charset.is_some() {
                return charset;
            }
        }
    }
    None
}

/// What stands after `word` and an equals sign.
fn charset_after(word: &[u8], text: &[u8]) -> Option<&'static Encoding> {
    let lower = text.to_ascii_lowercase();
    let mut from = 0;
    while let Some(found) = find(&lower[from..], word) {
        let mut at = from + found + word.len();
        from = at;
        while lower.get(at).is_some_and(|b| b.is_ascii_whitespace()) {
            at += 1;
        }
        if lower.get(at) != Some(&b'=') {
            continue;
        }
        at += 1;
        while lower
            .get(at)
            .is_some_and(|b| b.is_ascii_whitespace() || matches!(b, b'"' | b'\''))
        {
            at += 1;
        }
        let end = lower[at..]
            .iter()
            .position(|b| !(b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b':' | b'.')))
            .map_or(lower.len(), |len| at + len);
        if let Some(encoding) = Encoding::for_label(&lower[at..end]) {
            return Some(encoding);
        }
    }
    None
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_header_charset_wins_over_the_page() {
        let bytes = b"<meta charset=utf-8>caf\xe9";
        assert_eq!(
            decode_text(bytes, Some("text/html; charset=ISO-8859-1")),
            "<meta charset=utf-8>caf\u{e9}"
        );
    }

    #[test]
    fn a_meta_tag_is_used_when_the_header_says_nothing() {
        let bytes = b"<html><head><meta http-equiv=\"Content-Type\" content=\"text/html; charset=windows-1252\"></head>caf\xe9";
        assert!(decode_text(bytes, Some("text/html")).ends_with("caf\u{e9}"));
        let short = b"<meta charset='shift_jis'>\x93\xfa\x96\x7b";
        assert!(decode_text(short, None).ends_with("\u{65e5}\u{672c}"));
    }

    #[test]
    fn an_xml_declaration_names_the_charset() {
        let bytes = b"<?xml version='1.0' encoding='windows-1252'?><p>caf\xe9 encoding=utf-8";
        assert!(decode_text(bytes, None).contains("caf\u{e9}"));
        let nothing = "<?xml version='1.0'?><p>encoding=latin1 caf\u{e9}";
        assert!(decode_text(nothing.as_bytes(), None).ends_with("caf\u{e9}"));
    }

    #[test]
    fn a_page_whose_ascii_can_be_read_is_not_utf16_whatever_it_says() {
        for start in [
            "<?xml version='1.0' encoding='utf-16'?><p>",
            "<meta charset=utf-16>",
            "<meta http-equiv=content-type content='text/html; charset=utf-16le'>",
        ] {
            let page = format!("{start}caf\u{e9}");
            assert_eq!(decode_text(page.as_bytes(), None), page);
        }
    }

    #[test]
    fn only_a_meta_tag_names_the_charset_of_a_page() {
        for start in [
            "<script src=a.js charset=iso-8859-1></script><meta charset=utf-8>",
            "<link charset=iso-8859-1><metadata charset=iso-8859-1>",
        ] {
            let page = format!("{start}caf\u{e9}");
            assert_eq!(decode_text(page.as_bytes(), None), page);
        }
    }

    #[test]
    fn a_feed_that_says_nothing_is_read_by_its_header_unless_it_is_utf8() {
        let latin1 = Some("application/rss+xml; charset=iso-8859-1");
        assert_eq!(
            *feed_bytes(b"<rss>caf\xe9", latin1),
            *"<rss>caf\u{e9}".as_bytes()
        );
        for feed in [
            "<rss>caf\u{e9}".as_bytes(),
            b"\xef\xbb\xbf<rss>caf\xe9",
            b"<?xml version='1.0' encoding='windows-1252'?><rss>caf\xe9",
        ] {
            assert_eq!(*feed_bytes(feed, latin1), *feed);
        }
        assert_eq!(*feed_bytes(b"<rss>caf\xe9", None), *b"<rss>caf\xe9");
    }

    #[test]
    fn a_feed_loses_a_declaration_that_cannot_be_true() {
        let feed = "<?xml version='1.0' encoding='utf-16'?><rss>caf\u{e9}";
        assert_eq!(
            *feed_bytes(feed.as_bytes(), None),
            *"<rss>caf\u{e9}".as_bytes()
        );
    }

    #[test]
    fn utf8_is_the_default_and_a_byte_order_mark_beats_the_header() {
        assert_eq!(decode_text("caf\u{e9}".as_bytes(), None), "caf\u{e9}");
        let mut bom = vec![0xef, 0xbb, 0xbf];
        bom.extend_from_slice("caf\u{e9}".as_bytes());
        assert_eq!(
            decode_text(&bom, Some("text/html; charset=latin1")),
            "caf\u{e9}"
        );
    }

    #[test]
    fn an_unknown_label_falls_through() {
        assert_eq!(
            decode_text(b"abc", Some("text/html; charset=nonsense")),
            "abc"
        );
    }
}
