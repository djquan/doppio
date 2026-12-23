//! RSS, Atom and JSON Feed.

use feed_rs::model;
use url::Url;

use crate::article::{MAX_ADDRESS_BYTES, is_html_tag};
use crate::text::{MAX_NAME_CHARS, MAX_TITLE_CHARS, cap_chars, escape, line, words};

const MAX_ENTRIES: usize = 200;
const MAX_DISCOVERED: usize = 20;
const MAX_XML_DEPTH: usize = 256;
const DERIVED_TITLE_CHARS: usize = 80;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Feed {
    pub title: Option<String>,
    pub site_url: Option<Url>,
    pub entries: Vec<Entry>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// Stable across polls: the feed's own id, or else the link, or else a digest of the title and date.
    pub guid: String,
    pub url: Option<Url>,
    /// Never empty. An entry without a title gets the start of its text, else its address.
    pub title: String,
    pub author: Option<String>,
    pub image: Option<Url>,
    pub published_at: Option<i64>,
    /// The fullest body the feed sent. Not sanitized.
    pub html: String,
}

#[derive(Debug, thiserror::Error)]
pub enum FeedError {
    #[error("this is a web page, not a feed")]
    IsHtml,
    #[error("the feed could not be read: {0}")]
    Malformed(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FeedLink {
    pub url: Url,
    pub title: Option<String>,
}

fn is_usable(url: &Url) -> bool {
    matches!(url.scheme(), "http" | "https") && url.as_str().len() <= MAX_ADDRESS_BYTES
}

fn http_url(base: &Url, href: &str) -> Option<Url> {
    base.join(href.trim()).ok().filter(is_usable)
}

/// A title is text, but publishers put entities and even tags in it. What only looks like a tag,
/// as in `Vec<T>`, is part of the title.
fn title_text(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(at) = rest.find('<') {
        let (before, after) = (&rest[..at], &rest[at + 1..]);
        out.push_str(before);
        let name = after.strip_prefix('/').unwrap_or(after);
        let name = name
            .split(|c: char| c.is_ascii_whitespace() || matches!(c, '/' | '<' | '>'))
            .next()
            .unwrap_or_default();
        let is_text = name.starts_with(|c: char| c.is_ascii_alphabetic()) && !is_html_tag(name);
        out.push_str(if is_text { "&lt;" } else { "<" });
        rest = after;
    }
    out.push_str(rest);
    plain_text(&out)
}

/// The text without anything in angle brackets.
fn plain_text(s: &str) -> String {
    let decoded = if s.contains(['&', '<']) {
        dom_query::Document::fragment(s).text().to_string()
    } else {
        s.to_string()
    };
    words(&decoded)
}

fn text_to_html(text: &str) -> String {
    text.split("\n\n")
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .map(|p| format!("<p>{}</p>", escape(p).replace('\n', "<br>")))
        .collect()
}

fn body_of(text: &model::Text) -> String {
    if text.content_type.as_str() == "text/plain" {
        text_to_html(&text.content)
    } else {
        text.content.clone()
    }
}

fn best_body(entry: &model::Entry) -> String {
    let content = entry
        .content
        .as_ref()
        .and_then(|c| {
            c.body
                .as_deref()
                .map(|body| (c.content_type.as_str() == "text/plain", body))
        })
        .filter(|(_, body)| !body.trim().is_empty())
        .map(|(plain, body)| {
            if plain {
                text_to_html(body)
            } else {
                body.to_string()
            }
        });
    content
        .or_else(|| {
            entry
                .summary
                .as_ref()
                .map(body_of)
                .filter(|b| !b.trim().is_empty())
        })
        .unwrap_or_default()
}

/// The link to the thing itself, not to its comments, its enclosure or the feed.
fn page_link(links: &[model::Link], base: &Url) -> Option<Url> {
    links
        .iter()
        .filter(|l| {
            l.rel
                .as_deref()
                .is_none_or(|r| r.eq_ignore_ascii_case("alternate"))
        })
        .find_map(|l| http_url(base, &l.href))
}

fn person_name(people: &[model::Person]) -> Option<String> {
    people.iter().find_map(|p| {
        let name = p.name.as_deref().map(plain_text).filter(|n| !n.is_empty());
        name.or_else(|| p.email.as_deref().map(plain_text).filter(|n| !n.is_empty()))
    })
}

fn entry_image(entry: &model::Entry, base: &Url) -> Option<Url> {
    let thumbnail = entry
        .media
        .iter()
        .flat_map(|m| &m.thumbnails)
        .find_map(|t| http_url(base, &t.image.uri));
    thumbnail.or_else(|| {
        entry
            .media
            .iter()
            .flat_map(|m| &m.content)
            .filter(|c| {
                c.content_type
                    .as_ref()
                    .is_none_or(|t| t.as_str().starts_with("image/"))
            })
            .find_map(|c| c.url.as_ref().filter(|u| is_usable(u)).cloned())
    })
}

fn image_in_html(html: &str, base: &Url) -> Option<Url> {
    if !html.contains("<img") {
        return None;
    }
    let doc = dom_query::Document::fragment(html);
    doc.select("img").nodes().iter().find_map(|img| {
        let narrow = |name: &str| {
            img.attr(name)
                .and_then(|v| v.trim().parse::<u32>().ok())
                .is_some_and(|n| n <= 1)
        };
        if narrow("width") || narrow("height") {
            return None;
        }
        http_url(base, &img.attr("src")?)
    })
}

fn fnv1a(parts: &[&str]) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for part in parts {
        for byte in part.bytes().chain(std::iter::once(0xff)) {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
    format!("{hash:016x}")
}

fn entry_millis(entry: &model::Entry) -> Option<i64> {
    entry
        .published
        .as_ref()
        .or(entry.updated.as_ref())
        .map(|t| t.timestamp().as_millisecond())
}

/// Counts how deep the tags nest, so a hostile document is refused before any parser recurses on it.
fn nests_too_deeply(bytes: &[u8]) -> bool {
    let mut depth = 0usize;
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] != b'<' {
            i += 1;
            continue;
        }
        let rest = &bytes[i..];
        if rest.starts_with(b"<![CDATA[") {
            i += find(rest, b"]]>").map_or(rest.len(), |at| at + 3);
        } else if rest.starts_with(b"<!--") {
            i += find(rest, b"-->").map_or(rest.len(), |at| at + 3);
        } else if rest.starts_with(b"<?") || rest.starts_with(b"<!") {
            i += find(rest, b">").map_or(rest.len(), |at| at + 1);
        } else if rest.starts_with(b"</") {
            depth = depth.saturating_sub(1);
            i += find(rest, b">").map_or(rest.len(), |at| at + 1);
        } else {
            let end = tag_end(rest);
            let self_closing = end >= 2 && rest[end - 2] == b'/';
            if !self_closing {
                depth += 1;
                if depth > MAX_XML_DEPTH {
                    return true;
                }
            }
            i += end;
        }
    }
    false
}

fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

/// Length of the start tag at the front of `rest`, including its `>`, skipping quoted attribute values.
fn tag_end(rest: &[u8]) -> usize {
    let mut quote = None;
    for (i, &b) in rest.iter().enumerate() {
        match (quote, b) {
            (Some(q), _) if b == q => quote = None,
            (Some(_), _) => {}
            (None, b'"' | b'\'') => quote = Some(b),
            (None, b'>') => return i + 1,
            _ => {}
        }
    }
    rest.len()
}

fn looks_like_html(bytes: &[u8]) -> bool {
    let head = String::from_utf8_lossy(&bytes[..bytes.len().min(4096)]).to_ascii_lowercase();
    let html = ["<!doctype html", "<html", "<head", "<body"]
        .iter()
        .filter_map(|m| head.find(m))
        .min();
    let feed = ["<rss", "<feed", "<rdf:rdf", "<channel"]
        .iter()
        .filter_map(|m| head.find(m))
        .min();
    match (html, feed) {
        (Some(h), Some(f)) => h < f,
        (Some(_), None) => true,
        _ => false,
    }
}

fn run_parser(
    bytes: &[u8],
    feed_url: &Url,
) -> Result<model::Feed, feed_rs::parser::ParseFeedError> {
    feed_rs::parser::Builder::new()
        .base_uri(Some(feed_url.as_str()))
        .sanitize_content(false)
        // Feed-rs invents ids for entries without one; the fallback here is ours, and stable.
        .id_generator(|_, _, _| String::new())
        .build()
        .parse(bytes)
}

pub fn parse(bytes: &[u8], feed_url: &Url) -> Result<Feed, FeedError> {
    read(bytes, feed_url, true)
}

/// The feed without the bodies of its entries, which are not looked at.
pub fn parse_headlines(bytes: &[u8], feed_url: &Url) -> Result<Feed, FeedError> {
    read(bytes, feed_url, false)
}

/// The bytes from the first brace, if this is JSON. Its parser takes no byte order mark.
fn as_json(bytes: &[u8]) -> Option<&[u8]> {
    let text = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    Some(text.trim_ascii_start()).filter(|text| text.starts_with(b"{"))
}

fn read(bytes: &[u8], feed_url: &Url, bodies: bool) -> Result<Feed, FeedError> {
    let json = as_json(bytes);
    let bytes = json.unwrap_or(bytes);
    // Tags in JSON are in the text of entries and say nothing about the feed.
    let is_xml = json.is_none();
    if is_xml && looks_like_html(bytes) {
        return Err(FeedError::IsHtml);
    }
    if is_xml && nests_too_deeply(bytes) {
        return Err(FeedError::Malformed("the document nests too deeply".into()));
    }
    let parsed = run_parser(bytes, feed_url).or_else(|first| {
        // A feed that lies about its encoding, or states none and is not UTF-8.
        let lossy = String::from_utf8_lossy(bytes);
        if lossy.as_bytes() == bytes {
            Err(first)
        } else {
            run_parser(lossy.as_bytes(), feed_url)
        }
    });
    match parsed {
        Ok(feed) => Ok(convert(feed, feed_url, bodies)),
        Err(_) if is_xml && bytes.windows(5).any(|w| w.eq_ignore_ascii_case(b"<html")) => {
            Err(FeedError::IsHtml)
        }
        Err(e) => Err(FeedError::Malformed(e.to_string())),
    }
}

fn convert(feed: model::Feed, feed_url: &Url, bodies: bool) -> Feed {
    let site_url = page_link(&feed.links, feed_url);
    let title = feed
        .title
        .as_ref()
        .and_then(|t| line(&title_text(&t.content), MAX_TITLE_CHARS));
    let feed_author = person_name(&feed.authors);

    let mut order: Vec<(usize, Option<i64>)> = feed
        .entries
        .iter()
        .enumerate()
        .map(|(i, e)| (i, entry_millis(e)))
        .collect();
    order.sort_by_key(|entry| std::cmp::Reverse(entry.1));

    let mut entries: Vec<Entry> = Vec::new();
    for (index, published_at) in order {
        if entries.len() >= MAX_ENTRIES {
            break;
        }
        let Some(entry) = convert_entry(
            &feed.entries[index],
            published_at,
            feed_url,
            feed_author.as_deref(),
            bodies,
        ) else {
            continue;
        };
        if !entries.iter().any(|e| e.guid == entry.guid) {
            entries.push(entry);
        }
    }
    Feed {
        title,
        site_url,
        entries,
    }
}

fn convert_entry(
    entry: &model::Entry,
    published_at: Option<i64>,
    feed_url: &Url,
    feed_author: Option<&str>,
    bodies: bool,
) -> Option<Entry> {
    let base = entry
        .base
        .as_deref()
        .and_then(|b| http_url(feed_url, b))
        .unwrap_or_else(|| feed_url.clone());
    let url = page_link(&entry.links, &base)
        .or_else(|| http_url(&base, &entry.id).filter(|_| entry.id.contains("://")));
    let html = best_body(entry);
    let given_title = entry.title.as_ref().map_or("", |t| t.content.as_str());
    // Entries are stored under this, so it must not change when titles are read better.
    let title_id = plain_text(given_title);
    let date_text = published_at.map(|t| t.to_string()).unwrap_or_default();

    let guid = if !entry.id.trim().is_empty() {
        entry.id.trim().to_string()
    } else if let Some(u) = &url {
        u.to_string()
    } else if !title_id.is_empty() || published_at.is_some() {
        format!("doppio:{}", fnv1a(&[&title_id, &date_text]))
    } else if !html.trim().is_empty() {
        format!("doppio:{}", fnv1a(&[&html]))
    } else {
        return None;
    };

    let html = if bodies { html } else { String::new() };
    let title = line(&title_text(given_title), MAX_TITLE_CHARS)
        .unwrap_or_else(|| derived_title(&html, url.as_ref()));
    let author = person_name(&entry.authors)
        .or_else(|| feed_author.map(str::to_string))
        .map(|a| cap_chars(&a, MAX_NAME_CHARS).to_owned());
    let image =
        entry_image(entry, &base).or_else(|| image_in_html(&html, url.as_ref().unwrap_or(&base)));

    Some(Entry {
        guid,
        url,
        title,
        author,
        image,
        published_at,
        html,
    })
}

fn derived_title(html: &str, url: Option<&Url>) -> String {
    let text = words(&dom_query::Document::fragment(html).formatted_text());
    if !text.is_empty() {
        let cut = cap_chars(&text, DERIVED_TITLE_CHARS);
        if cut.len() == text.len() {
            return text;
        }
        return match cut.rfind(' ') {
            Some(at) if at > 0 => format!("{}\u{2026}", &cut[..at]),
            _ => format!("{cut}\u{2026}"),
        };
    }
    url.map_or_else(
        || "Untitled".to_string(),
        |url| cap_chars(url.as_str(), MAX_TITLE_CHARS).to_owned(),
    )
}

fn is_feed_type(kind: &str) -> bool {
    let kind = kind.trim().to_ascii_lowercase();
    [
        "application/rss+xml",
        "application/atom+xml",
        "application/feed+json",
        "application/json",
        "application/rdf+xml",
    ]
    .iter()
    .any(|prefix| kind.starts_with(prefix))
}

/// The feeds a page announces, in its order.
pub fn discover(page_html: &str, page_url: &Url) -> Vec<FeedLink> {
    let doc = dom_query::Document::from(
        crate::depth::limit_depth(page_html, crate::depth::MAX_DEPTH).as_ref(),
    );
    let base = doc
        .select("base[href]")
        .nodes()
        .first()
        .and_then(|b| b.attr("href"))
        .and_then(|href| page_url.join(href.trim()).ok())
        .filter(is_usable)
        .unwrap_or_else(|| page_url.clone());

    let mut found: Vec<FeedLink> = Vec::new();
    for link in doc.select("link[rel][href]").nodes() {
        let rel = link.attr("rel").unwrap_or_default().to_ascii_lowercase();
        if !rel.split_whitespace().any(|t| t == "alternate") {
            continue;
        }
        if !link.attr("type").is_some_and(|t| is_feed_type(&t)) {
            continue;
        }
        let Some(href) = link.attr("href").filter(|h| !h.trim().is_empty()) else {
            continue;
        };
        let Some(url) = http_url(&base, &href) else {
            continue;
        };
        if found.iter().any(|f| f.url == url) {
            continue;
        }
        let title = link
            .attr("title")
            .map(|t| words(&t))
            .filter(|t| !t.is_empty());
        found.push(FeedLink { url, title });
        if found.len() >= MAX_DISCOVERED {
            break;
        }
    }
    found
}
