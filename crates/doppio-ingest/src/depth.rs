//! Keeps hostile input from the HTML parsers' slow paths.
//!
//! For each ampersand the serializer looks through the rest of the text up to the next tag, so a
//! text with more than a generous number of them is cut there.
//!
//! An HTML parser pays for the depth of its stack on every tag, so a few megabytes of `<div>` cost
//! minutes. Browsers stop at 512 levels. This walks the tags with a light model of the stack and
//! drops start and end tags past the limit, keeping their text. A start tag must never close more
//! here than in the parser; closing less only flattens a rare document. End tags that cross each
//! other can leave the parser a little deeper than the model, which the limits of the process cover.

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

/// Without `table`, which goes into an open paragraph in a page that has no doctype.
const CLOSES_P: &[&str] = &[
    "address",
    "article",
    "aside",
    "blockquote",
    "center",
    "details",
    "dialog",
    "dir",
    "div",
    "dl",
    "fieldset",
    "figcaption",
    "figure",
    "footer",
    "form",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "header",
    "hgroup",
    "hr",
    "listing",
    "main",
    "menu",
    "nav",
    "ol",
    "p",
    "pre",
    "search",
    "section",
    "summary",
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

/// Takes off the stack what a start tag closes, as far as that is on top.
fn close_implied(stack: &mut Vec<Open<'_>>, kept_depth: &mut usize, opening: &str) {
    let closed: &[&str] = match opening.to_ascii_lowercase().as_str() {
        "li" => &["p", "li"],
        "dt" | "dd" => &["p", "dt", "dd"],
        "option" => &["option"],
        // Outside a table these tags do nothing, so a paragraph stays open.
        "td" | "th" | "tr" | "tbody" | "thead" | "tfoot" if !is_in_table(stack) => return,
        "td" | "th" => &["p", "td", "th"],
        "tr" => &["p", "td", "th", "tr"],
        "tbody" | "thead" | "tfoot" => &["p", "td", "th", "tr", "tbody", "thead", "tfoot"],
        name if CLOSES_P.contains(&name) => &["p"],
        _ => return,
    };
    while let Some(top) = stack.pop_if(|top| is_one_of(top.name, closed)) {
        if top.kept {
            *kept_depth -= 1;
        }
    }
}

fn is_in_table(stack: &[Open<'_>]) -> bool {
    stack
        .iter()
        .rev()
        .take(MATCH_LOOKBACK)
        .find(|open| is_one_of(open.name, &["table", "template"]))
        .is_some_and(|open| open.name.eq_ignore_ascii_case("table"))
}

/// `html` with its deepest tags removed and each text cut at its 100,000th ampersand.
pub(crate) fn tame(html: &str) -> Cow<'_, str> {
    match limit_ampersands(html) {
        Cow::Borrowed(html) => limit_depth(html, MAX_DEPTH),
        Cow::Owned(html) => Cow::Owned(limit_depth(&html, MAX_DEPTH).into_owned()),
    }
}

fn limit_ampersands(html: &str) -> Cow<'_, str> {
    if html.match_indices('&').nth(MAX_AMPERSANDS).is_none() {
        return Cow::Borrowed(html);
    }
    let cut = |text: &str| match text.match_indices('&').nth(MAX_AMPERSANDS) {
        Some((at, _)) => at,
        None => text.len(),
    };
    let texts: Vec<&str> = html.split('<').map(|text| &text[..cut(text)]).collect();
    Cow::Owned(texts.join("<"))
}

#[cfg(test)]
mod tests {
    use dom_query::Document;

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
    fn items_and_cells_end_the_paragraph_that_is_open_in_them() {
        for (start, one) in [
            ("<ul>", "<li><p>x"),
            ("<dl>", "<dt>x<dd><p>x"),
            ("<table>", "<tr><td><p>x<td><p>x"),
            ("<table>", "<tbody><tr><th><p>x"),
        ] {
            let html = format!("{start}{}", one.repeat(500));
            assert!(matches!(limit_depth(&html, 6), Cow::Borrowed(_)), "{one}");
        }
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

    /// Numbers that look random and are the same in every run.
    struct Dice(u64);

    impl Dice {
        fn roll(&mut self, sides: usize) -> usize {
            self.0 = self
                .0
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            (self.0 >> 33) as usize % sides
        }

        /// The element, often without the end tag if HTML lets one leave it out there.
        fn element(&mut self, name: &str, inside: &str, may_omit: bool) -> String {
            let end = if may_omit && self.roll(3) > 0 {
                String::new()
            } else {
                format!("</{name}>")
            };
            format!("<{name} x>{inside}{end}")
        }

        fn many(&mut self, levels: usize, one: fn(&mut Self, usize) -> String) -> String {
            (0..=self.roll(4)).map(|_| one(self, levels)).collect()
        }

        /// Blocks as they may stand in a body, a list item or a cell.
        fn block(&mut self, levels: usize) -> String {
            let kind = if levels == 0 { 0 } else { self.roll(7) };
            match kind {
                0 | 1 => self.element("p", "text", true),
                2 => {
                    let items = self.many(levels - 1, Self::item);
                    self.element("ul", &items, false)
                }
                3 => {
                    let terms = self.many(levels - 1, Self::term);
                    self.element("dl", &terms, false)
                }
                4 => {
                    let sections = self.many(levels - 1, Self::section);
                    self.element("table", &sections, false)
                }
                _ => {
                    let name = ["div", "blockquote", "figure"][self.roll(3)];
                    let inside = self.many(levels - 1, Self::block);
                    self.element(name, &inside, false)
                }
            }
        }

        fn item(&mut self, levels: usize) -> String {
            let inside = self.many(levels, Self::block);
            self.element("li", &inside, true)
        }

        fn term(&mut self, levels: usize) -> String {
            let name = ["dt", "dd"][self.roll(2)];
            let inside = self.many(levels, Self::block);
            self.element(name, &inside, true)
        }

        fn section(&mut self, levels: usize) -> String {
            let name = ["thead", "tbody", "tfoot"][self.roll(3)];
            let rows = self.many(levels, Self::row);
            self.element(name, &rows, true)
        }

        fn row(&mut self, levels: usize) -> String {
            let cells = self.many(levels, Self::cell);
            self.element("tr", &cells, true)
        }

        fn cell(&mut self, levels: usize) -> String {
            let name = ["td", "th"][self.roll(2)];
            let inside = self.many(levels, Self::block);
            self.element(name, &inside, true)
        }
    }

    /// How deep the elements that stand in the source are in what the parser makes of it.
    fn real_depth(doc: &Document) -> usize {
        doc.select("[x]")
            .nodes()
            .iter()
            .map(|node| 1 + node.ancestors_it(None).filter(|a| a.has_attr("x")).count())
            .max()
            .unwrap_or(0)
    }

    /// In a fragment, or in a page without a doctype, where a table goes into an open paragraph.
    fn deepest(html: &str) -> usize {
        let depths = [Document::fragment(html), Document::from(html)].map(|doc| real_depth(&doc));
        depths[0].max(depths[1])
    }

    #[test]
    fn html_without_its_optional_end_tags_is_as_deep_here_as_in_the_parser() {
        let mut dice = Dice(1);
        for _ in 0..300 {
            let html = dice.many(2, Dice::block);
            let depth = deepest(&html);
            assert!(
                matches!(limit_depth(&html, depth), Cow::Borrowed(_)),
                "cut at {depth}: {html}"
            );
            for max in [1 + dice.roll(depth), depth - 1] {
                let cut = limit_depth(&html, max);
                assert!(deepest(&cut) <= max, "over {max}: {html} -> {cut}");
            }
        }
    }

    #[test]
    fn no_start_tag_is_taken_to_close_more_than_it_does() {
        const NAMES: &[&str] = &[
            "p",
            "p",
            "li",
            "ul",
            "dt",
            "dd",
            "dl",
            "td",
            "th",
            "tr",
            "tbody",
            "thead",
            "table",
            "div",
            "blockquote",
            "button",
            "object",
            "section",
            "span",
            "h2",
            "option",
            "template",
        ];
        let mut dice = Dice(2);
        for _ in 0..3000 {
            let html: String = (0..=dice.roll(12))
                .map(|_| format!("<{} x>t", NAMES[dice.roll(NAMES.len())]))
                .collect();
            for max in [1 + dice.roll(7), 1 + dice.roll(7)] {
                let cut = limit_depth(&html, max);
                assert!(deepest(&cut) <= max, "over {max}: {html} -> {cut}");
            }
        }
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
    fn a_hundred_thousand_and_one_ampersands_in_one_text_are_cut_off() {
        let html = format!("{}<p>kept", "&amp;".repeat(100_001));
        let out = tame(&html);
        assert_eq!(out.matches('&').count(), 100_000);
        assert!(out.ends_with("&amp;<p>kept"));
    }

    #[test]
    fn any_number_of_ampersands_may_be_in_many_texts() {
        let html = "<p>a &amp; b</p>".repeat(100_001);
        assert_eq!(tame(&html), html);
    }

    #[test]
    fn plaintext_swallows_the_rest_without_counting_tags() {
        assert!(matches!(
            limit_depth("<plaintext><a><b><c><d>", 1),
            Cow::Borrowed(_)
        ));
    }
}
