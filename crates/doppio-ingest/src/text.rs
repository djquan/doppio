//! What the readers of every format do with text.

pub(crate) const MAX_TITLE_CHARS: usize = 500;
/// Of a person, a publisher, a sender, a folder.
pub const MAX_NAME_CHARS: usize = 200;

pub(crate) fn cap_chars(text: &str, max: usize) -> &str {
    match text.char_indices().nth(max) {
        Some((at, _)) => &text[..at],
        None => text,
    }
}

/// The words with one space between them.
pub(crate) fn words(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The words, cut at `max` characters. `None` when there are none.
pub(crate) fn line(text: &str, max: usize) -> Option<String> {
    let words = words(text);
    (!words.is_empty()).then(|| cap_chars(&words, max).to_owned())
}

/// Only the letters and digits, in lowercase, to tell whether two texts say the same.
pub(crate) fn letters(text: &str) -> String {
    text.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// The text as HTML, in an element or in an attribute with double quotes.
pub(crate) fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            c => out.push(c),
        }
    }
    out
}
