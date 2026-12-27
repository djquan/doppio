//! From a page or a feed entry to a safe body and its canonical text.

use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use dom_query::{Document, NodeRef};
use dom_smoothie::{Config, Readability};
use jiff::{Timestamp, civil::DateTime, tz::Offset};
use url::Url;

use crate::css::{declarations, without_comments};
use crate::depth::{VOID, is_one_of, tame};
use crate::text::{MAX_NAME_CHARS, MAX_TITLE_CHARS, cap_chars, escape, line, words};

const MAX_ELEMENTS: usize = 150_000;
const EXCERPT_CHARS: usize = 200;
const MAX_IMAGE_DIMENSION: u32 = 20_000;
/// A page that extracts to less than this is a login wall or an error page, not an article.
const MIN_TEXT_CHARS: usize = 140;

/// Servers refuse a longer address, and one is stored with every relative link and image of a body.
pub const MAX_ADDRESS_BYTES: usize = 8_000;

/// Turns the address of an image into the address a client should load.
pub trait ImageRewriter {
    fn rewrite(&self, image: &Url) -> String;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Body {
    /// Sanitized, with absolute links and rewritten images.
    pub html: String,
    /// What `textContent` gives for `html` in a browser.
    pub text: String,
    pub word_count: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Article {
    pub title: Option<String>,
    pub author: Option<String>,
    pub site_name: Option<String>,
    pub image: Option<Url>,
    pub published_at: Option<i64>,
    pub excerpt: String,
    pub body: Body,
}

/// The readable part of a whole page. `None` when there is no article in it.
pub fn extract(page_html: &str, page_url: &Url, images: &dyn ImageRewriter) -> Option<Article> {
    let limited = tame(page_html);
    let config = Config {
        max_elements_to_parse: MAX_ELEMENTS,
        ..Config::default()
    };
    let mut readability =
        Readability::new(limited.as_ref(), Some(page_url.as_str()), Some(config)).ok()?;
    let article = readability.parse().ok()?;

    let body = sanitize(&article.content, Some(page_url), images);
    if body.text.trim().chars().count() < MIN_TEXT_CHARS {
        return None;
    }
    let image = article
        .image
        .as_deref()
        .and_then(|i| page_url.join(i.trim()).ok())
        .filter(|u| matches!(u.scheme(), "http" | "https"));
    Some(Article {
        title: line(&article.title, MAX_TITLE_CHARS),
        author: article.byline.and_then(|name| line(&name, MAX_NAME_CHARS)),
        site_name: article
            .site_name
            .and_then(|name| line(&name, MAX_NAME_CHARS)),
        image,
        published_at: article.published_time.as_deref().and_then(parse_time),
        excerpt: excerpt_of(&body),
        body,
    })
}

/// A body that is already just the article, such as a feed entry's.
pub fn sanitize(fragment: &str, base: Option<&Url>, images: &dyn ImageRewriter) -> Body {
    measured(clean(fragment, base, images, &|_| ()))
}

/// Safe HTML. `shape` can change the parsed document first. When `base` is a place in a book, links
/// and ids that are [`anchor`]s stay, so that its notes and contents can lead somewhere.
pub(crate) fn clean(
    fragment: &str,
    base: Option<&Url>,
    images: &dyn ImageRewriter,
    shape: &dyn Fn(&Document),
) -> String {
    let limited = tame(fragment);
    let in_book = base.is_some_and(|base| base.scheme() == BOOK_SCHEME);
    let cleaner = if in_book { &BOOK_CLEANER } else { &CLEANER };
    let (prepared, produced) = prepare(limited.as_ref(), base, images, shape);
    let mut html = cleaner.clean(&prepared).to_string();
    if let Some(fixed) = enforce(&html, &produced, in_book) {
        html = cleaner.clean(&fixed).to_string();
        if enforce(&html, &produced, in_book).is_some() {
            html = escape(&Document::fragment(html.as_str()).text());
        }
    }
    // A parser drops this mark at the start of its input, and `innerHTML` does not, so the text
    // would be longer in a browser.
    html.trim_start_matches('\u{feff}').to_owned()
}

/// Addresses inside a book, such as `epub:/text/chapter-1.xhtml`.
pub const BOOK_SCHEME: &str = "epub";

const ANCHOR_PREFIX: &str = "doppio-";

/// The id of a place in a book that a link leads to.
pub(crate) fn anchor(n: usize) -> String {
    format!("{ANCHOR_PREFIX}{n}")
}

fn is_anchor(id: &str) -> bool {
    id.strip_prefix(ANCHOR_PREFIX)
        .is_some_and(|n| !n.is_empty() && n.len() <= 8 && n.bytes().all(|b| b.is_ascii_digit()))
}

fn leads_inside(href: &str) -> bool {
    href.strip_prefix('#').is_some_and(is_anchor)
}

/// HTML that this crate wrote itself, with image addresses that are already the client's.
pub(crate) fn sanitize_own(html: &str) -> Body {
    measured(CLEANER.clean(html).to_string())
}

/// HTML that is safe already, with its text.
pub(crate) fn measured(html: String) -> Body {
    let doc = Document::fragment(html.as_str());
    let text = doc.text().to_string();
    let word_count = doc.formatted_text().split_whitespace().count();
    Body {
        html,
        text,
        word_count,
    }
}

/// The first words of a text, for a list row.
pub fn excerpt(text: &str) -> String {
    let joined = words(text);
    if joined.chars().count() <= EXCERPT_CHARS {
        return joined;
    }
    let cut = cap_chars(&joined, EXCERPT_CHARS);
    let at_word = match cut.rfind(' ') {
        Some(at) if at > EXCERPT_CHARS / 2 => &cut[..at],
        _ => cut,
    };
    format!(
        "{}\u{2026}",
        at_word.trim_end_matches(|c: char| c.is_ascii_punctuation() || c.is_whitespace())
    )
}

/// The text of a body, with its blocks kept apart where `Body::text` runs them together.
pub fn paragraphs(html: &str) -> String {
    let text = Document::fragment(html).formatted_text();
    text.trim().to_owned()
}

/// The first words of a body.
pub fn excerpt_of(body: &Body) -> String {
    excerpt(&paragraphs(&body.html))
}

// ---- the sanitizer ----

const TAGS: &[&str] = &[
    "a",
    "abbr",
    "address",
    "article",
    "aside",
    "b",
    "bdi",
    "bdo",
    "blockquote",
    "br",
    "caption",
    "cite",
    "code",
    "col",
    "colgroup",
    "dd",
    "del",
    "details",
    "dfn",
    "div",
    "dl",
    "dt",
    "em",
    "figcaption",
    "figure",
    "footer",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "header",
    "hgroup",
    "hr",
    "i",
    "img",
    "ins",
    "kbd",
    "li",
    "main",
    "mark",
    "ol",
    "p",
    "pre",
    "q",
    "rp",
    "rt",
    "ruby",
    "s",
    "samp",
    "section",
    "small",
    "span",
    "strike",
    "strong",
    "sub",
    "summary",
    "sup",
    "table",
    "tbody",
    "td",
    "tfoot",
    "th",
    "thead",
    "time",
    "tr",
    "tt",
    "u",
    "ul",
    "var",
    "wbr",
];

/// Elements whose content is not part of the article, such as a button's label.
const DROP_WITH_CONTENT: &[&str] = &[
    "script",
    "style",
    "template",
    "head",
    "title",
    "svg",
    "math",
    "object",
    "embed",
    "applet",
    "audio",
    "video",
    "canvas",
    "dialog",
    "iframe",
    "frame",
    "frameset",
    "noframes",
    "noembed",
    "noscript",
    "button",
    "select",
    "option",
    "optgroup",
    "datalist",
    "textarea",
    "xmp",
    "plaintext",
    "map",
];

const OTHER_TAGS: &[&str] = &[
    "acronym", "big", "blink", "body", "center", "dir", "fieldset", "font", "form", "html",
    "label", "legend", "listing", "marquee", "menu", "meter", "nav", "nobr", "output", "picture",
    "progress", "rb", "rtc", "search", "slot",
];

pub(crate) fn is_html_tag(name: &str) -> bool {
    [TAGS, DROP_WITH_CONTENT, VOID, OTHER_TAGS]
        .iter()
        .any(|tags| is_one_of(name, tags))
}

static CLEANER: LazyLock<ammonia::Builder<'static>> = LazyLock::new(cleaner);

static BOOK_CLEANER: LazyLock<ammonia::Builder<'static>> = LazyLock::new(|| {
    let mut b = cleaner();
    b.add_generic_attributes(["id"]);
    b.attribute_filter(|_, name, value| (name != "id" || is_anchor(value)).then(|| value.into()));
    b
});

fn cleaner() -> ammonia::Builder<'static> {
    let mut b = ammonia::Builder::empty();
    b.tags(TAGS.iter().copied().collect::<HashSet<_>>());
    b.clean_content_tags(DROP_WITH_CONTENT.iter().copied().collect::<HashSet<_>>());
    let attrs: [(&str, &[&str]); 9] = [
        ("a", &["href"]),
        ("img", &["src", "alt", "width", "height"]),
        ("td", &["colspan", "rowspan"]),
        ("th", &["colspan", "rowspan", "scope"]),
        ("col", &["span"]),
        ("colgroup", &["span"]),
        ("ol", &["start", "reversed"]),
        ("li", &["value"]),
        ("time", &["datetime"]),
    ];
    b.tag_attributes(
        attrs
            .iter()
            .map(|(tag, list)| (*tag, list.iter().copied().collect::<HashSet<_>>()))
            .collect::<HashMap<_, _>>(),
    );
    b.generic_attributes(["lang", "dir", "title"].into_iter().collect());
    b.url_schemes(["http", "https", "mailto"].into_iter().collect());
    b.url_relative(ammonia::UrlRelative::PassThrough);
    b.link_rel(Some("noopener noreferrer"));
    b.strip_comments(true);
    b
}

fn resolve(base: Option<&Url>, raw: &str) -> Option<Url> {
    let raw = raw.trim();
    if raw.is_empty() {
        return None;
    }
    match base {
        Some(base) => base.join(raw),
        None => Url::parse(raw),
    }
    .ok()
    .filter(|url| url.as_str().len() <= MAX_ADDRESS_BYTES)
}

fn unwrap_element(node: &NodeRef<'_>) {
    if let Some(first) = node.first_child() {
        node.insert_siblings_before(&first);
    }
    node.remove_from_parent();
}

fn fragment_html(doc: &Document) -> String {
    doc.select("html").inner_html().to_string()
}

/// Elements that are never kept and that a parser reads differently in a second pass (raw text,
/// foreign content), so they must not be serialized again.
const DROPPED_BEFORE_SERIALIZING: &str = "script, style, template, svg, math, textarea, title, xmp, plaintext, object, embed, applet, frameset, frame, noembed, noframes";

/// Everything that needs two attributes at once or a decision about a whole element happens here,
/// before ammonia. Ammonia is what guarantees the result is safe; this only makes it good.
/// Returns the HTML and every image address that was handed out by the rewriter.
fn prepare(
    fragment: &str,
    base: Option<&Url>,
    images: &dyn ImageRewriter,
    shape: &dyn Fn(&Document),
) -> (String, HashSet<String>) {
    let doc = Document::fragment(fragment);
    shape(&doc);
    unwrap_noscript(&doc);
    replace_video_frames(&doc, base);
    doc.select(DROPPED_BEFORE_SERIALIZING).remove();
    unwrap_pictures(&doc);
    rename_blocks(&doc);
    let mut produced = HashSet::new();
    for img in doc.select("img").nodes() {
        prepare_image(img, base, images, &mut produced);
    }
    let in_book = base.is_some_and(|base| base.scheme() == BOOK_SCHEME);
    for a in doc.select("a").nodes() {
        if in_book && a.attr("href").is_some_and(|href| leads_inside(&href)) {
            continue;
        }
        let href = a
            .attr("href")
            .and_then(|h| resolve(base, &h))
            .filter(|u| matches!(u.scheme(), "http" | "https" | "mailto"));
        match href {
            Some(url) => a.set_attr("href", url.as_str()),
            None => unwrap_element(a),
        }
    }
    (fragment_html(&doc), produced)
}

/// Ammonia parses what this module serialized, and a hostile document can make that parse differ
/// from the one this module saw, so an image or link it never looked at could arrive. Anything
/// that was not produced here is removed. `None` when nothing needed to change.
fn enforce(html: &str, produced: &HashSet<String>, in_book: bool) -> Option<String> {
    let doc = Document::fragment(html);
    let mut changed = false;
    for img in doc.select("img").nodes() {
        if !img.attr("src").is_some_and(|src| produced.contains(&*src)) {
            img.remove_from_parent();
            changed = true;
        }
    }
    for a in doc.select("a").nodes() {
        let safe = a.attr("href").is_some_and(|href| {
            Url::parse(&href).is_ok_and(|u| matches!(u.scheme(), "http" | "https" | "mailto"))
                && href.contains(':')
                || in_book && leads_inside(&href)
        });
        if !safe {
            unwrap_element(a);
            changed = true;
        }
    }
    changed.then(|| fragment_html(&doc))
}

/// A page that lazy-loads an image keeps the real one inside `<noscript>`. With scripts off in
/// this parser the contents are markup, so the real image can be kept and its placeholder dropped.
fn unwrap_noscript(doc: &Document) {
    for ns in doc.select("noscript").nodes() {
        let fallback = ns.descendants_it().find(|d| {
            d.is("img") && !is_hidden(d) && !is_pixel(dimension(d, "width"), dimension(d, "height"))
        });
        if let Some(fallback) = fallback {
            if let Some(prev) = ns.prev_element_sibling().filter(|p| p.is("img")) {
                // A noscript tracking pixel can also follow an unrelated photograph.
                let src = image_source(&prev);
                let duplicate = src.is_some() && src == image_source(&fallback);
                if duplicate
                    && fallback.attr("alt").is_none_or(|alt| alt.trim().is_empty())
                    && let Some(alt) = prev.attr("alt")
                {
                    fallback.set_attr("alt", &alt);
                }
                if duplicate || src.as_deref().is_none_or(looks_like_placeholder) {
                    prev.remove_from_parent();
                }
            }
            unwrap_element(ns);
        } else {
            ns.remove_from_parent();
        }
    }
}

/// Blocks that are not in `TAGS` become ones that are, so that their words stay apart.
fn rename_blocks(doc: &Document) {
    for (blocks, name) in [
        ("center, fieldset, form, legend, nav, search", "div"),
        ("dir, menu", "ul"),
    ] {
        for block in doc.select(blocks).nodes() {
            // A form that starts between the rows of a table is empty.
            if block.first_child().is_some() {
                block.rename(name);
            }
        }
    }
}

fn is_ident(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// A watch link for a YouTube or Vimeo player address, and what to call it.
fn video_link(src: &Url) -> Option<(String, &'static str)> {
    let host = src.host_str()?.to_ascii_lowercase();
    let host = host.strip_prefix("www.").unwrap_or(&host);
    let segments: Vec<&str> = src.path_segments()?.collect();
    match host {
        "youtube.com" | "youtube-nocookie.com" | "m.youtube.com" => match segments.as_slice() {
            ["embed", "videoseries"] => {
                let list = src.query_pairs().find(|(k, _)| k == "list")?.1.to_string();
                is_ident(&list).then(|| {
                    (
                        format!("https://www.youtube.com/playlist?list={list}"),
                        "Watch on YouTube",
                    )
                })
            }
            ["embed", id] if is_ident(id) => Some((
                format!("https://www.youtube.com/watch?v={id}"),
                "Watch on YouTube",
            )),
            _ => None,
        },
        "player.vimeo.com" => match segments.as_slice() {
            ["video", id]
                if id.bytes().all(|b| b.is_ascii_digit()) && !id.is_empty() && id.len() < 20 =>
            {
                Some((format!("https://vimeo.com/{id}"), "Watch on Vimeo"))
            }
            _ => None,
        },
        _ => None,
    }
}

fn replace_video_frames(doc: &Document, base: Option<&Url>) {
    for frame in doc.select("iframe").nodes() {
        let src = frame.attr("src").map(|s| {
            let s = s.trim().to_string();
            if s.starts_with("//") {
                format!("https:{s}")
            } else {
                s
            }
        });
        let link = src
            .and_then(|s| resolve(base, &s))
            .and_then(|u| video_link(&u));
        match link {
            Some((href, label)) => {
                let text = frame
                    .attr("title")
                    .and_then(|title| line(&title, MAX_NAME_CHARS))
                    .unwrap_or_else(|| label.to_owned());
                frame.replace_with_html(format!(
                    "<a href=\"{}\">{}</a>",
                    escape(&href),
                    escape(&text)
                ));
            }
            None => frame.remove_from_parent(),
        }
    }
}

fn unwrap_pictures(doc: &Document) {
    for picture in doc.select("picture").nodes() {
        let img = picture.descendants_it().find(|d| d.is("img"));
        let without_source = img.filter(|i| {
            image_source(i)
                .as_deref()
                .is_none_or(looks_like_placeholder)
        });
        if let Some(img) = without_source {
            let from_source = picture
                .descendants_it()
                .filter(|d| d.is("source"))
                .find_map(|s| {
                    LAZY_SRCSETS
                        .iter()
                        .find_map(|a| s.attr(a).and_then(|v| best_candidate(&v)))
                });
            if let Some(src) = from_source {
                img.set_attr("src", &src);
            }
        }
        unwrap_element(picture);
    }
}

const LAZY_ATTRS: &[&str] = &[
    "data-src",
    "data-lazy-src",
    "data-original",
    "data-original-src",
    "data-actualsrc",
    "data-lazy",
    "data-hi-res-src",
    "data-full-url",
    "data-large-file",
    "data-echo",
    "data-img-src",
    "data-url",
    "data-image",
];
const LAZY_SRCSETS: &[&str] = &["data-srcset", "data-lazy-srcset", "srcset"];
const PLACEHOLDER_HINTS: &[&str] = &[
    "placeholder",
    "blank.",
    "spacer",
    "1x1",
    "pixel.",
    "transparent",
    "loading.",
    "lazy.",
    "lazyload",
    "grey.gif",
];

fn usable(src: Option<&str>) -> Option<String> {
    let s = src?.trim();
    let scheme = s.split_once(':').map(|(scheme, _)| scheme);
    if s.is_empty()
        || scheme.is_some_and(|v| v.eq_ignore_ascii_case("data") || v.eq_ignore_ascii_case("about"))
    {
        return None;
    }
    Some(s.to_owned())
}

fn looks_like_placeholder(src: &str) -> bool {
    let lower = src.to_ascii_lowercase();
    PLACEHOLDER_HINTS.iter().any(|h| lower.contains(h))
}

fn lazy_source(img: &NodeRef<'_>) -> Option<String> {
    LAZY_ATTRS
        .iter()
        .find_map(|a| usable(img.attr(a).as_deref()).map(|v| address_or_candidate(&v)))
        .or_else(|| {
            LAZY_SRCSETS
                .iter()
                .find_map(|a| img.attr(a).and_then(|v| best_candidate(&v)))
        })
}

/// Some sites put a list of candidates where one address belongs. An address may have spaces, so
/// only a size such as `800w` or `2x` tells the two apart.
fn address_or_candidate(value: &str) -> String {
    let is_size = |word: &str| {
        word.trim_end_matches(',')
            .strip_suffix(['w', 'x'])
            .is_some_and(|number| number.parse::<f64>().is_ok())
    };
    let candidate = value.split_whitespace().skip(1).any(is_size);
    candidate
        .then(|| best_candidate(value))
        .flatten()
        .unwrap_or_else(|| value.to_owned())
}

/// The candidate of an `srcset` closest to what a reading column shows.
fn best_candidate(srcset: &str) -> Option<String> {
    let mut candidates: Vec<(String, f64, bool)> = Vec::new();
    let mut rest = srcset.trim_start_matches(|c: char| c.is_whitespace() || c == ',');
    while !rest.is_empty() {
        let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
        let (url, after) = rest.split_at(end);
        let trimmed = url.trim_end_matches(',');
        let (descriptor, remainder) = if trimmed.len() != url.len() {
            ("", after)
        } else {
            let stop = after.find(',').unwrap_or(after.len());
            (after[..stop].trim(), &after[stop..])
        };
        if usable(Some(trimmed)).is_some() {
            let (value, is_width) = match descriptor.char_indices().last() {
                Some((at, 'w' | 'W')) => (descriptor[..at].trim().parse().unwrap_or(0.0), true),
                Some((at, 'x' | 'X')) => (descriptor[..at].trim().parse().unwrap_or(1.0), false),
                _ => (0.0, false),
            };
            candidates.push((trimmed.to_string(), value, is_width));
        }
        rest = remainder.trim_start_matches(|c: char| c.is_whitespace() || c == ',');
    }
    let wanted = |c: &&(String, f64, bool)| if c.2 { c.1 >= 800.0 } else { c.1 >= 2.0 };
    let pick = candidates
        .iter()
        .filter(wanted)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .or_else(|| candidates.iter().max_by(|a, b| a.1.total_cmp(&b.1)));
    pick.or(candidates.first()).map(|c| c.0.clone())
}

fn dimension(img: &NodeRef<'_>, name: &str) -> Option<u32> {
    let v = img.attr(name)?;
    let digits = v.trim().trim_end_matches("px").trim();
    (!digits.is_empty() && digits.len() <= 6 && digits.bytes().all(|b| b.is_ascii_digit()))
        .then(|| digits.parse().ok())
        .flatten()
}

fn is_pixel(width: Option<u32>, height: Option<u32>) -> bool {
    let tiny = |d: Option<u32>| d.is_some_and(|n| n <= 1);
    (tiny(width) || tiny(height))
        && (width.is_none() || tiny(width))
        && (height.is_none() || tiny(height))
}

fn is_hidden(img: &NodeRef<'_>) -> bool {
    img.has_attr("hidden")
        || img.attr("style").is_some_and(|style| {
            declarations(&without_comments(&style)).any(|(name, value)| {
                match name.to_ascii_lowercase().as_str() {
                    "display" => value.eq_ignore_ascii_case("none"),
                    "visibility" | "content-visibility" => value.eq_ignore_ascii_case("hidden"),
                    _ => false,
                }
            })
        })
}

fn image_source(img: &NodeRef<'_>) -> Option<String> {
    let src = usable(img.attr("src").as_deref());
    if src.as_deref().is_none_or(looks_like_placeholder) {
        lazy_source(img).or(src)
    } else {
        src
    }
}

fn prepare_image(
    img: &NodeRef<'_>,
    base: Option<&Url>,
    images: &dyn ImageRewriter,
    produced: &mut HashSet<String>,
) {
    let width = dimension(img, "width");
    let height = dimension(img, "height");
    let url = image_source(img)
        .and_then(|s| resolve(base, &s))
        .filter(|url| {
            let in_book = base.is_some_and(|base| base.scheme() == BOOK_SCHEME);
            matches!(url.scheme(), "http" | "https") || in_book && url.scheme() == BOOK_SCHEME
        });
    let Some(url) = url.filter(|_| !is_pixel(width, height) && !is_hidden(img)) else {
        img.remove_from_parent();
        return;
    };
    let alt = img.attr("alt");
    let title = img.attr("title");
    img.retain_attrs(&[]);
    let rewritten = images.rewrite(&url);
    img.set_attr("src", &rewritten);
    produced.insert(rewritten);
    if let Some(alt) = alt {
        img.set_attr("alt", &alt);
    }
    if let Some(title) = title {
        img.set_attr("title", &title);
    }
    for (name, value) in [("width", width), ("height", height)] {
        if let Some(v) = value.filter(|v| (1..=MAX_IMAGE_DIMENSION).contains(v)) {
            img.set_attr(name, &v.to_string());
        }
    }
}

/// An ISO 8601 date, or date and time, as milliseconds since the Unix epoch. No zone means UTC.
pub(crate) fn parse_time(s: &str) -> Option<i64> {
    let s = s.trim();
    let time = s
        .parse::<Timestamp>()
        .or_else(|_| Offset::UTC.to_timestamp(s.parse::<DateTime>()?))
        .ok()?;
    Some(time.as_millisecond())
}
