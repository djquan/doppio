//! Keeps hostile input from the HTML parsers' slow paths.
//!
//! The serializer is quadratic in the number of ampersands in a text, so input past a generous
//! number of them is cut off.
//!
//! An HTML parser pays for the depth of its stack on every tag, so a few megabytes of `<div>` cost
//! minutes. Browsers stop at 512 levels. This walks the tags with a light model of the stack and
//! drops start and end tags past the limit, keeping their text. The model only has to never
//! count fewer levels than the parser does; counting more only flattens a rare document.

use std::borrow::Cow;

/// Real articles stay far below this. Browsers cap at 512.
pub(crate) const MAX_DEPTH: usize = 200;

const MAX_AMPERSANDS: usize = 100_000;

const MATCH_LOOKBACK: usize = 64;

pub(crate) const VOID: &[&str] = &[
    "area", "base", "basefont", "bgsound", "br", "col", "embed", "frame", "hr", "img", "input",
    "keygen", "link", "meta", "param", "source", "track", "wbr",
];

const RAW_TEXT: &[&str] = &[
    "script", "style", "textarea", "title", "xmp", "iframe", "noembed", "noframes",
];

const CLOSES_P: &[&str] = &[
    "address",
    "article",
    "aside",
    "blockquote",
    "div",
    "dl",
    "fieldset",
    "footer",
    "form",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "header",
    "hr",
    "main",
    "nav",
    "ol",
    "p",
    "pre",
    "section",
    "table",
    "ul",
];

pub(crate) fn is_one_of(name: &str, list: &[&str]) -> bool {
    list.iter().any(|n| name.eq_ignore_ascii_case(n))
}

struct Open<'a> {
    name: &'a str,
    kept: bool,
}

pub(crate) fn name_end(s: &str, from: usize) -> usize {
    s[from..]
        .find(|c: char| c.is_ascii_whitespace() || matches!(c, '/' | '>'))
        .map_or(s.len(), |at| from + at)
}

/// The index just past the `>` that ends the tag starting at `from`, by the tokenizer's attribute rules.
pub(crate) fn tag_end(s: &str, from: usize) -> usize {
    let b = s.as_bytes();
    let mut i = name_end(s, from);
    while i < b.len() {
        match b[i] {
            b'>' => return i + 1,
            c if c.is_ascii_whitespace() || c == b'/' => i += 1,
            _ => {
                while i < b.len()
                    && !b[i].is_ascii_whitespace()
                    && !matches!(b[i], b'/' | b'>' | b'=')
                {
                    i += 1;
                }
                while i < b.len() && b[i].is_ascii_whitespace() {
                    i += 1;
                }
                if i < b.len() && b[i] == b'=' {
                    i += 1;
                    while i < b.len() && b[i].is_ascii_whitespace() {
                        i += 1;
                    }
                    match b.get(i) {
                        Some(&q) if q == b'"' || q == b'\'' => {
                            i += 1;
                            i = s[i..].find(q as char).map_or(b.len(), |at| i + at + 1);
                        }
                        _ => {
                            while i < b.len() && !b[i].is_ascii_whitespace() && b[i] != b'>' {
                                i += 1;
                            }
                        }
                    }
                } else if i < b.len() && b[i] != b'>' && !b[i].is_ascii_whitespace() && b[i] != b'/'
                {
                    i += 1;
                }
            }
        }
    }
    b.len()
}

fn find_ci(hay: &str, needle: &str, from: usize) -> Option<usize> {
    let (h, n) = (hay.as_bytes(), needle.as_bytes());
    let mut i = from;
    while i + n.len() <= h.len() {
        let at = hay[i..].find("</")? + i;
        if at + 2 + n.len() <= h.len() && h[at + 2..at + 2 + n.len()].eq_ignore_ascii_case(n) {
            return Some(at);
        }
        i = at + 2;
    }
    None
}

/// `html` with every tag nested deeper than `max` levels removed.
pub(crate) fn limit_depth(html: &str, max: usize) -> Cow<'_, str> {
    let mut stack: Vec<Open<'_>> = Vec::new();
    let mut kept_depth = 0usize;
    let mut cuts: Vec<(usize, usize)> = Vec::new();
    let mut i = 0;

    while let Some(at) = html[i..].find('<') {
        let lt = i + at;
        let rest = &html[lt + 1..];
        let next = rest.as_bytes().first().copied();
        i = match next {
            Some(b'!') if rest.starts_with("!--") => html[lt + 4..]
                .find("-->")
                .map_or(html.len(), |end| lt + 4 + end + 3),
            Some(b'!' | b'?') => html[lt..].find('>').map_or(html.len(), |end| lt + end + 1),
            Some(b'/') if rest.as_bytes().get(1).is_some_and(u8::is_ascii_alphabetic) => {
                let end = html[lt..].find('>').map_or(html.len(), |end| lt + end + 1);
                let name = &html[lt + 2..name_end(html, lt + 2)];
                let from = stack.len().saturating_sub(MATCH_LOOKBACK);
                match stack[from..]
                    .iter()
                    .rposition(|o| o.name.eq_ignore_ascii_case(name))
                {
                    Some(found) => {
                        let found = from + found;
                        let mut drop_this = false;
                        for (n, open) in stack.drain(found..).enumerate() {
                            if open.kept {
                                kept_depth -= 1;
                            } else if n == 0 {
                                drop_this = true;
                            }
                        }
                        if drop_this {
                            cuts.push((lt, end));
                        }
                    }
                    None if kept_depth >= max => cuts.push((lt, end)),
                    None => {}
                }
                end
            }
            Some(c) if c.is_ascii_alphabetic() => {
                let end = tag_end(html, lt + 1);
                let name = &html[lt + 1..name_end(html, lt + 1)];
                if is_one_of(name, VOID) {
                    end
                } else if name.eq_ignore_ascii_case("plaintext") {
                    break;
                } else if is_one_of(name, RAW_TEXT) {
                    let close = find_ci(html, name, end).unwrap_or(html.len());
                    if kept_depth >= max {
                        let close_end = html[close..]
                            .find('>')
                            .map_or(html.len(), |e| close + e + 1);
                        cuts.push((lt, close_end));
                        close_end
                    } else {
                        close
                    }
                } else {
                    close_implied(&mut stack, &mut kept_depth, name);
                    let kept = kept_depth < max;
                    if kept {
                        kept_depth += 1;
                    } else {
                        cuts.push((lt, end));
                    }
                    stack.push(Open { name, kept });
                    end
                }
            }
            _ => lt + 1,
        };
    }

    if cuts.is_empty() {
        return Cow::Borrowed(html);
    }
    let mut out = String::with_capacity(html.len());
    let mut from = 0;
    for (start, end) in cuts {
        out.push_str(&html[from..start]);
        from = end;
    }
    out.push_str(&html[from..]);
    Cow::Owned(out)
}

fn close_implied(stack: &mut Vec<Open<'_>>, kept_depth: &mut usize, opening: &str) {
    let closes = |top: &str| -> bool {
        let t = |n: &str| top.eq_ignore_ascii_case(n);
        let o = |n: &str| opening.eq_ignore_ascii_case(n);
        (o("li") && t("li"))
            || ((o("dt") || o("dd")) && (t("dt") || t("dd")))
            || ((o("td") || o("th") || o("tr")) && (t("td") || t("th")))
            || (o("tr") && t("tr"))
            || ((o("tbody") || o("thead") || o("tfoot"))
                && (t("tr") || t("tbody") || t("thead") || t("tfoot")))
            || (o("option") && t("option"))
            || (is_one_of(opening, CLOSES_P) && t("p"))
    };
    while let Some(top) = stack.last() {
        if !closes(top.name) {
            break;
        }
        if top.kept {
            *kept_depth -= 1;
        }
        stack.pop();
    }
}

/// `html` cut at its 100,000th ampersand and with the deepest tags removed.
pub(crate) fn tame(html: &str) -> Cow<'_, str> {
    let html = match html.match_indices('&').nth(MAX_AMPERSANDS) {
        Some((at, _)) => &html[..at],
        None => html,
    };
    limit_depth(html, MAX_DEPTH)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markup_within_the_limit_is_returned_untouched() {
        let html = "<div><p>a <b>b</b></p><img src=x><br></div>";
        assert!(matches!(limit_depth(html, 4), Cow::Borrowed(_)));
    }

    #[test]
    fn tags_past_the_limit_are_removed_and_their_text_stays() {
        assert_eq!(
            limit_depth("<a><b><c>deep</c></b></a>", 2),
            "<a><b>deep</b></a>"
        );
    }

    #[test]
    fn the_end_tag_of_a_removed_start_tag_is_removed_too() {
        assert_eq!(
            limit_depth("<a><b><c><d>x</d></c></b></a>", 2),
            "<a><b>x</b></a>"
        );
    }

    #[test]
    fn siblings_after_a_deep_branch_are_kept_again() {
        assert_eq!(
            limit_depth("<a><b><c>1</c></b><b>2</b></a>", 2),
            "<a><b>1</b><b>2</b></a>"
        );
    }

    #[test]
    fn void_elements_do_not_add_depth() {
        let html = "<a><br><br><br><img src=x><hr><b>x</b></a>";
        assert!(matches!(limit_depth(html, 2), Cow::Borrowed(_)));
    }

    #[test]
    fn unclosed_list_items_do_not_pile_up() {
        let html = format!("<ul>{}</ul>", "<li>x".repeat(1000));
        assert!(matches!(limit_depth(&html, 4), Cow::Borrowed(_)));
    }

    #[test]
    fn unclosed_paragraphs_and_table_cells_do_not_pile_up() {
        assert!(matches!(
            limit_depth(&"<p>x<p>y".repeat(500), 4),
            Cow::Borrowed(_)
        ));
        let table = format!("<table>{}</table>", "<tr><td>a<td>b".repeat(500));
        assert!(matches!(limit_depth(&table, 6), Cow::Borrowed(_)));
    }

    #[test]
    fn tags_inside_script_text_are_not_counted_and_the_script_is_kept_whole() {
        let html = "<a><script>if (1<2) { '<b><b><b><b>' }</script></a>";
        assert!(matches!(limit_depth(html, 2), Cow::Borrowed(_)));
    }

    #[test]
    fn a_removed_script_goes_with_its_code() {
        assert_eq!(
            limit_depth("<a><b><script>alert(1)</script>t</b></a>", 2),
            "<a><b>t</b></a>"
        );
    }

    #[test]
    fn a_greater_than_inside_a_quoted_attribute_does_not_end_the_tag() {
        let html = "<a title=\"x>y\"><b><c>z</c></b></a>";
        assert_eq!(limit_depth(html, 2), "<a title=\"x>y\"><b>z</b></a>");
    }

    #[test]
    fn an_unquoted_attribute_with_a_quote_inside_cannot_hide_tags() {
        let html = "<a title=x\"y><b><c><d>z</d></c></b></a>";
        assert_eq!(limit_depth(html, 2), "<a title=x\"y><b>z</b></a>");
    }

    #[test]
    fn comments_are_skipped() {
        let html = "<a><!-- <b><c><d> --><b>x</b></a>";
        assert!(matches!(limit_depth(html, 2), Cow::Borrowed(_)));
    }

    #[test]
    fn a_stray_end_tag_is_harmless() {
        assert!(matches!(
            limit_depth("x</div></p></b>y", 2),
            Cow::Borrowed(_)
        ));
    }

    #[test]
    fn four_hundred_thousand_open_divs_end_up_at_the_limit() {
        let html = "<div>".repeat(400_000);
        let out = limit_depth(&html, 200);
        assert_eq!(out.matches("<div>").count(), 200);
    }

    #[test]
    fn a_hundred_thousand_and_one_ampersands_are_cut_off() {
        let html = "&amp;".repeat(100_001);
        let out = tame(&html);
        assert_eq!(out.matches('&').count(), 100_000);
    }

    #[test]
    fn plaintext_swallows_the_rest_without_counting_tags() {
        assert!(matches!(
            limit_depth("<plaintext><a><b><c><d>", 1),
            Cow::Borrowed(_)
        ));
    }
}
