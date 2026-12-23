//! Finding a quote in the canonical text. Offsets are UTF-16 code units.

const CONTEXT_UNITS: usize = 32;
const MAX_CANDIDATES: usize = 20_000;
const SCORE_CHARS: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    pub start: usize,
    pub end: usize,
}

/// Byte offset of the UTF-16 offset `unit`, or `None` if it is past the end or inside a pair.
fn byte_of_unit(text: &str, unit: usize) -> Option<usize> {
    let mut units = 0;
    for (byte, ch) in text.char_indices() {
        if units == unit {
            return Some(byte);
        }
        if units > unit {
            return None;
        }
        units += ch.len_utf16();
    }
    (units == unit).then_some(text.len())
}

fn units_in(text: &str) -> usize {
    text.chars().map(char::len_utf16).sum()
}

/// The text of `span`, or `None` if it is out of range or splits a surrogate pair.
pub fn slice(text: &str, span: Span) -> Option<&str> {
    if span.start > span.end {
        return None;
    }
    let start = byte_of_unit(text, span.start)?;
    let end = start + byte_of_unit(&text[start..], span.end - span.start)?;
    Some(&text[start..end])
}

/// Where `quote` is in `text`. `prefix` and `suffix` choose between several places. An exact match
/// wins, unless the words around another place fit better when runs of whitespace count as equal, as
/// do curly and straight quotes. A quote from another service or a web page was normalized on the way.
pub fn locate(text: &str, quote: &str, prefix: &str, suffix: &str) -> Option<Span> {
    if quote.is_empty() {
        return None;
    }
    let around = |context: &str| context.chars().take(SCORE_CHARS).count();
    let exact = best_match(text, quote, prefix, suffix);
    if let Some((start, end, score)) = exact
        && score == around(prefix) + around(suffix)
    {
        return Some(span_of_bytes(text, start, end));
    }
    if text.len() >= u32::MAX as usize {
        return exact.map(|(start, end, _)| span_of_bytes(text, start, end));
    }

    let hay = normalize(text);
    let (prefix, suffix) = (normalize(prefix).text, normalize(suffix).text);
    let needle = normalize(quote).text;
    let needle = needle.trim();
    let found = if needle.is_empty() {
        None
    } else {
        best_match(&hay.text, needle, &prefix, &suffix)
    };
    // Both places are scored in the normalized text, or a difference that does not count would
    // speak for one of them.
    if let Some((start, end, _)) = exact {
        let (from, to) = (hay.offset_at(start), hay.offset_at(end));
        let score = score(&hay.text, from, to, &prefix, &suffix);
        if found.is_none_or(|(_, _, better)| better <= score) {
            return Some(span_of_bytes(text, start, end));
        }
    }
    let (start, end, _) = found?;
    let first = hay
        .chars
        .binary_search_by_key(&(start as u32), |c| c.0)
        .ok()?;
    let last = hay
        .chars
        .partition_point(|c| (c.0 as usize) < end)
        .checked_sub(1)?;
    Some(span_of_bytes(
        text,
        hay.chars[first].1 as usize,
        hay.chars[last].2 as usize,
    ))
}

fn span_of_bytes(text: &str, start: usize, end: usize) -> Span {
    let s = units_in(&text[..start]);
    Span {
        start: s,
        end: s + units_in(&text[start..end]),
    }
}

/// How many chars before `start` agree with the end of `prefix`, plus how many after `end` agree
/// with the start of `suffix`.
fn score(text: &str, start: usize, end: usize, prefix: &str, suffix: &str) -> usize {
    let before = text[..start].chars().rev();
    let behind = before
        .zip(prefix.chars().rev())
        .take(SCORE_CHARS)
        .take_while(|(a, b)| a == b)
        .count();
    let after = text[end..].chars();
    let ahead = after
        .zip(suffix.chars())
        .take(SCORE_CHARS)
        .take_while(|(a, b)| a == b)
        .count();
    behind + ahead
}

/// The best occurrence of `needle` in `hay` as byte offsets, counting overlapping ones, and its score.
fn best_match(
    hay: &str,
    needle: &str,
    prefix: &str,
    suffix: &str,
) -> Option<(usize, usize, usize)> {
    let mut best: Option<(usize, usize, usize)> = None;
    let mut from = 0;
    for _ in 0..MAX_CANDIDATES {
        let Some(found) = hay[from..].find(needle) else {
            break;
        };
        let start = from + found;
        let end = start + needle.len();
        let s = score(hay, start, end, prefix, suffix);
        if best.is_none_or(|(_, _, b)| s > b) {
            best = Some((start, end, s));
        }
        from = start + hay[start..].chars().next().map_or(1, char::len_utf8);
    }
    best
}

fn fold(ch: char) -> char {
    match ch {
        '\u{2018}' | '\u{2019}' | '\u{201A}' | '\u{201B}' | '\u{2032}' => '\'',
        '\u{201C}' | '\u{201D}' | '\u{201E}' | '\u{201F}' | '\u{2033}' => '"',
        c => c,
    }
}

struct Normalized {
    text: String,
    /// For each char of `text`: its byte offset there, and the byte range of the original it covers.
    chars: Vec<(u32, u32, u32)>,
}

impl Normalized {
    /// Where the first char that starts at or after the byte `original` of the text went.
    fn offset_at(&self, original: usize) -> usize {
        let i = self.chars.partition_point(|c| (c.1 as usize) < original);
        self.chars.get(i).map_or(self.text.len(), |c| c.0 as usize)
    }
}

/// What a browser's `\s` takes for whitespace too. A quote that it collapsed has a space there.
fn is_space(ch: char) -> bool {
    ch.is_whitespace() || ch == '\u{feff}'
}

fn normalize(text: &str) -> Normalized {
    let mut out = String::with_capacity(text.len());
    let mut chars: Vec<(u32, u32, u32)> = Vec::new();
    let mut in_space = false;
    for (byte, ch) in text.char_indices() {
        let end = (byte + ch.len_utf8()) as u32;
        if is_space(ch) {
            if in_space {
                if let Some(last) = chars.last_mut() {
                    last.2 = end;
                }
            } else {
                chars.push((out.len() as u32, byte as u32, end));
                out.push(' ');
                in_space = true;
            }
        } else {
            in_space = false;
            chars.push((out.len() as u32, byte as u32, end));
            out.push(fold(ch));
        }
    }
    Normalized { text: out, chars }
}

/// Up to 32 code units on each side of `span`, never splitting a surrogate pair.
pub fn context(text: &str, span: Span) -> (String, String) {
    let Some(start) = byte_of_unit(text, span.start) else {
        return Default::default();
    };
    let end = byte_of_unit(text, span.end)
        .unwrap_or(text.len())
        .max(start);

    let mut units = 0;
    let mut prefix_start = start;
    for (byte, ch) in text[..start].char_indices().rev() {
        units += ch.len_utf16();
        if units > CONTEXT_UNITS {
            break;
        }
        prefix_start = byte;
    }

    let mut units = 0;
    let mut suffix_end = end;
    for (byte, ch) in text[end..].char_indices() {
        units += ch.len_utf16();
        if units > CONTEXT_UNITS {
            break;
        }
        suffix_end = end + byte + ch.len_utf8();
    }
    (
        text[prefix_start..start].to_string(),
        text[end..suffix_end].to_string(),
    )
}
