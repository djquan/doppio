//! Finding a quote in the canonical text. Offsets are UTF-16 code units.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    pub start: usize,
    pub end: usize,
}

/// The text of `span`, or `None` if it is out of range or splits a surrogate pair.
pub fn slice(_text: &str, _span: Span) -> Option<&str> {
    todo!()
}

/// Where `quote` is in `text`. Exact matches win, and `prefix` and `suffix` choose between several.
/// Otherwise runs of whitespace count as equal, as do curly and straight quotes, because a quote
/// from another service was normalized on the way.
pub fn locate(_text: &str, _quote: &str, _prefix: &str, _suffix: &str) -> Option<Span> {
    todo!()
}

/// Up to 32 code units on each side of `span`, never splitting a surrogate pair.
pub fn context(_text: &str, _span: Span) -> (String, String) {
    todo!()
}
