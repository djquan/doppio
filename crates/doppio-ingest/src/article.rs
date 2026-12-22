//! From a page or a feed entry to a safe body and its canonical text.

use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use dom_query::{Document, NodeRef};
use dom_smoothie::{Config, Readability};
use url::Url;

use crate::depth::tame;

const MAX_ELEMENTS: usize = 150_000;
const MAX_TITLE_CHARS: usize = 500;
const MAX_AUTHOR_CHARS: usize = 200;
const EXCERPT_CHARS: usize = 200;
const MAX_IMAGE_DIMENSION: u32 = 20_000;
/// A page that extracts to less than this is a login wall or an error page, not an article.
const MIN_TEXT_CHARS: usize = 140;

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

fn cap_chars(s: &str, max: usize) -> String {
    match s.char_indices().nth(max) {
        Some((at, _)) => s[..at].to_string(),
        None => s.to_string(),
    }
}

fn non_empty(s: Option<String>, max: usize) -> Option<String> {
    s.map(|s| cap_chars(&s.split_whitespace().collect::<Vec<_>>().join(" "), max))
        .filter(|s| !s.is_empty())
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
        title: non_empty(Some(article.title), MAX_TITLE_CHARS),
        author: non_empty(article.byline, MAX_AUTHOR_CHARS),
        site_name: non_empty(article.site_name, MAX_AUTHOR_CHARS),
        image,
        published_at: article.published_time.as_deref().and_then(parse_time),
        excerpt: excerpt_of(&body),
        body,
    })
}

/// A body that is already just the article, such as a feed entry's.
pub fn sanitize(fragment: &str, base: Option<&Url>, images: &dyn ImageRewriter) -> Body {
    let limited = tame(fragment);
    let (prepared, produced) = prepare(limited.as_ref(), base, images);
    let mut html = CLEANER.clean(&prepared).to_string();
    if let Some(fixed) = enforce(&html, &produced) {
        html = fixed;
    }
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
    let words: Vec<&str> = text.split_whitespace().collect();
    let joined = words.join(" ");
    if joined.chars().count() <= EXCERPT_CHARS {
        return joined;
    }
    let cut = cap_chars(&joined, EXCERPT_CHARS);
    let at_word = match cut.rfind(' ') {
        Some(at) if at > EXCERPT_CHARS / 2 => &cut[..at],
        _ => cut.as_str(),
    };
    format!(
        "{}\u{2026}",
        at_word.trim_end_matches(|c: char| c.is_ascii_punctuation() || c.is_whitespace())
    )
}

/// The first words of a body, with its blocks kept apart where `Body::text` runs them together.
pub fn excerpt_of(body: &Body) -> String {
    excerpt(&Document::fragment(body.html.as_str()).formatted_text())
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

static CLEANER: LazyLock<ammonia::Builder<'static>> = LazyLock::new(|| {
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
});

fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            c => out.push(c),
        }
    }
    out
}

fn resolve(base: Option<&Url>, raw: &str) -> Option<Url> {
    let raw = raw.trim();
    if raw.is_empty() {
        return None;
    }
    match base {
        Some(base) => base.join(raw).ok(),
        None => Url::parse(raw).ok(),
    }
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
) -> (String, HashSet<String>) {
    let doc = Document::fragment(fragment);
    unwrap_noscript(&doc);
    replace_video_frames(&doc, base);
    doc.select(DROPPED_BEFORE_SERIALIZING).remove();
    unwrap_pictures(&doc);
    let mut produced = HashSet::new();
    for img in doc.select("img").nodes() {
        prepare_image(img, base, images, &mut produced);
    }
    for a in doc.select("a").nodes() {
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
fn enforce(html: &str, produced: &HashSet<String>) -> Option<String> {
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
        let has_image = ns.descendants_it().any(|d| d.is("img"));
        if has_image {
            if let Some(prev) = ns.prev_element_sibling().filter(|p| p.is("img")) {
                prev.remove_from_parent();
            }
            unwrap_element(ns);
        } else {
            ns.remove_from_parent();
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
                let title = frame
                    .attr("title")
                    .map(|t| t.split_whitespace().collect::<Vec<_>>().join(" "))
                    .filter(|t| !t.is_empty());
                let text = title.map_or_else(|| label.to_string(), |t| cap_chars(&t, 200));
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
        let without_source =
            img.filter(|i| usable(i.attr("src").as_deref()).is_none() && lazy_source(i).is_none());
        if let Some(img) = without_source {
            let from_source = picture
                .descendants_it()
                .filter(|d| d.is("source"))
                .find_map(|s| {
                    ["srcset", "data-srcset"]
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
    let lower = s.get(..5).map(str::to_ascii_lowercase).unwrap_or_default();
    (!s.is_empty() && !lower.starts_with("data:") && !lower.starts_with("about:"))
        .then(|| s.to_string())
}

fn looks_like_placeholder(src: &str) -> bool {
    let lower = src.to_ascii_lowercase();
    PLACEHOLDER_HINTS.iter().any(|h| lower.contains(h))
}

fn lazy_source(img: &NodeRef<'_>) -> Option<String> {
    LAZY_ATTRS
        .iter()
        .find_map(|a| usable(img.attr(a).as_deref()).map(|v| first_url(&v)))
        .or_else(|| {
            LAZY_SRCSETS
                .iter()
                .find_map(|a| img.attr(a).and_then(|v| best_candidate(&v)))
        })
}

fn first_url(value: &str) -> String {
    best_candidate(value).unwrap_or_else(|| value.trim().to_string())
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

fn is_hidden(img: &NodeRef<'_>) -> bool {
    let style = img
        .attr("style")
        .unwrap_or_default()
        .to_ascii_lowercase()
        .replace(' ', "");
    img.has_attr("hidden") || style.contains("display:none") || style.contains("visibility:hidden")
}

fn prepare_image(
    img: &NodeRef<'_>,
    base: Option<&Url>,
    images: &dyn ImageRewriter,
    produced: &mut HashSet<String>,
) {
    let width = dimension(img, "width");
    let height = dimension(img, "height");
    let src = usable(img.attr("src").as_deref());
    let lazy = lazy_source(img);
    let chosen = match (src, lazy) {
        (Some(s), Some(l)) if looks_like_placeholder(&s) => Some(l),
        (Some(s), _) => Some(s),
        (None, l) => l,
    };
    let url = chosen
        .and_then(|s| resolve(base, &s))
        .filter(|u| matches!(u.scheme(), "http" | "https"));
    let tiny = |d: Option<u32>| d.is_some_and(|n| n <= 1);
    let is_pixel = (tiny(width) || tiny(height))
        && (width.is_none() || tiny(width))
        && (height.is_none() || tiny(height));
    let Some(url) = url.filter(|_| !is_pixel && !is_hidden(img)) else {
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

// ---- dates ----

fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn days_in_month(y: i64, m: i64) -> i64 {
    match m {
        2 if y % 4 == 0 && (y % 100 != 0 || y % 400 == 0) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

fn number(s: &str, from: usize, len: usize) -> Option<i64> {
    let part = s.get(from..from + len)?;
    part.bytes()
        .all(|b| b.is_ascii_digit())
        .then(|| part.parse().ok())
        .flatten()
}

/// An ISO 8601 date or date and time, as milliseconds since the Unix epoch.
fn parse_time(s: &str) -> Option<i64> {
    let s = s.trim();
    let (y, m, d) = (number(s, 0, 4)?, number(s, 5, 2)?, number(s, 8, 2)?);
    if s.as_bytes().get(4) != Some(&b'-') || s.as_bytes().get(7) != Some(&b'-') {
        return None;
    }
    if !(1..=12).contains(&m) || d < 1 || d > days_in_month(y, m) {
        return None;
    }
    let mut seconds = days_from_civil(y, m, d) * 86_400;
    let mut millis = 0;
    let rest = s.get(10..)?;
    if !rest.is_empty() {
        let rest = rest.strip_prefix(['T', 't', ' '])?;
        let (h, mi) = (number(rest, 0, 2)?, number(rest, 3, 2)?);
        if rest.as_bytes().get(2) != Some(&b':') || h > 23 || mi > 59 {
            return None;
        }
        seconds += h * 3600 + mi * 60;
        let mut tail = &rest[5..];
        if let Some(t) = tail.strip_prefix(':') {
            let sec = number(t, 0, 2)?;
            if sec > 60 {
                return None;
            }
            seconds += sec.min(59);
            tail = &t[2..];
            if let Some(frac) = tail.strip_prefix(['.', ',']) {
                let digits: String = frac
                    .chars()
                    .take_while(char::is_ascii_digit)
                    .take(3)
                    .collect();
                millis = format!("{digits:0<3}").parse().ok()?;
                tail = frac.trim_start_matches(|c: char| c.is_ascii_digit());
            }
        }
        seconds -= zone_offset(tail.trim())?;
    }
    Some(seconds * 1000 + millis)
}

/// Seconds east of UTC for `Z`, `+HH:MM`, `+HHMM`, `+HH` or nothing.
fn zone_offset(z: &str) -> Option<i64> {
    if z.is_empty()
        || z.eq_ignore_ascii_case("z")
        || z.eq_ignore_ascii_case("utc")
        || z.eq_ignore_ascii_case("gmt")
    {
        return Some(0);
    }
    let sign = match z.as_bytes().first()? {
        b'+' => 1,
        b'-' => -1,
        _ => return None,
    };
    let digits: String = z[1..].chars().filter(|c| *c != ':').collect();
    if !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let (h, m) = match digits.len() {
        2 => (number(&digits, 0, 2)?, 0),
        4 => (number(&digits, 0, 2)?, number(&digits, 2, 2)?),
        _ => return None,
    };
    (h < 24 && m < 60).then_some(sign * (h * 3600 + m * 60))
}
