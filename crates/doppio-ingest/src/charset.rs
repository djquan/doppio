//! Turning the bytes of a page into text.

use encoding_rs::{Encoding, UTF_8};

const SNIFF_BYTES: usize = 4096;

/// The text of a page. The charset comes from a byte order mark, else from the `Content-Type`
/// header, else from an XML declaration or a `<meta>` tag near the top, else it is UTF-8.
pub fn decode_text(bytes: &[u8], content_type: Option<&str>) -> String {
    let encoding = Encoding::for_bom(bytes)
        .map(|(encoding, _)| encoding)
        .or_else(|| content_type.and_then(charset_of_header))
        .or_else(|| charset_of_declaration(bytes))
        .or_else(|| charset_after(b"charset", bytes))
        .unwrap_or(UTF_8);
    encoding.decode(bytes).0.into_owned()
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

fn charset_of_declaration(bytes: &[u8]) -> Option<&'static Encoding> {
    let rest = bytes.strip_prefix(b"<?xml")?;
    charset_after(b"encoding", &rest[..find(rest, b"?>")?])
}

/// What stands after `word` and an equals sign near the top.
fn charset_after(word: &[u8], bytes: &[u8]) -> Option<&'static Encoding> {
    let head = &bytes[..bytes.len().min(SNIFF_BYTES)];
    let lower: Vec<u8> = head.iter().map(u8::to_ascii_lowercase).collect();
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
