//! Subscription lists.

use std::rc::Rc;

use quick_xml::events::{BytesStart, Event};
use quick_xml::reader::Reader;
use serde::{Deserialize, Serialize};

pub use crate::text::MAX_NAME_CHARS;
use crate::text::cap_chars;
use crate::xml::unescape;

const MAX_FEEDS: usize = 5000;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Outline {
    /// As written in the file. The caller decides whether it is a usable URL.
    pub feed_url: String,
    pub site_url: Option<String>,
    /// Like the name of a folder, at most `MAX_NAME_CHARS`. One long name must not stop the import
    /// of all the others.
    pub title: Option<String>,
    /// The nearest enclosing outline that is a folder, meaning one without an `xmlUrl`.
    pub folder: Option<String>,
}

#[derive(Debug, thiserror::Error, Serialize, Deserialize)]
pub enum OpmlError {
    #[error("this is not an OPML file: {0}")]
    NotOpml(String),
    #[error("at most {MAX_FEEDS} feeds in one file")]
    TooManyFeeds,
}

struct Attrs {
    xml_url: Option<String>,
    html_url: Option<String>,
    title: Option<String>,
    text: Option<String>,
}

fn non_empty(s: &str) -> Option<String> {
    let s = s.trim();
    (!s.is_empty()).then(|| s.to_string())
}

fn short_name(s: &str) -> Option<String> {
    non_empty(cap_chars(s.trim(), MAX_NAME_CHARS))
}

fn read_attrs(start: &BytesStart<'_>) -> Attrs {
    let mut attrs = Attrs {
        xml_url: None,
        html_url: None,
        title: None,
        text: None,
    };
    for attr in start.attributes().with_checks(false).flatten() {
        let name = attr.key.as_ref().to_ascii_lowercase();
        let (slot, read): (_, fn(&str) -> _) = match name.as_str() {
            "xmlurl" => (&mut attrs.xml_url, non_empty),
            "htmlurl" => (&mut attrs.html_url, non_empty),
            "title" => (&mut attrs.title, short_name),
            "text" => (&mut attrs.text, short_name),
            _ => continue,
        };
        if slot.is_none() {
            *slot = read(&unescape(&attr.value));
        }
    }
    attrs
}

fn is_outline(start: &BytesStart<'_>) -> bool {
    start.name().as_ref().eq_ignore_ascii_case("outline")
}

pub fn parse(xml: &str) -> Result<Vec<Outline>, OpmlError> {
    let mut reader = Reader::from_str(xml);
    let config = reader.config_mut();
    config.allow_dangling_amp = true;
    config.check_end_names = false;

    let mut saw_opml = false;
    let mut out = Vec::new();
    // For each open outline, the folder of the feeds in it.
    let mut open: Vec<Option<Rc<str>>> = Vec::new();

    loop {
        let event = reader
            .read_event()
            .map_err(|e| OpmlError::NotOpml(e.to_string()))?;
        match event {
            Event::Start(e) | Event::Empty(e) if e.name().as_ref().eq_ignore_ascii_case("opml") => {
                saw_opml = true;
            }
            Event::Start(ref e) | Event::Empty(ref e) if saw_opml && is_outline(e) => {
                let attrs = read_attrs(e);
                let is_start = matches!(event, Event::Start(_));
                let title = attrs.title.or(attrs.text);
                let mut folder = open.last().cloned().flatten();
                match attrs.xml_url {
                    Some(_) if out.len() == MAX_FEEDS => return Err(OpmlError::TooManyFeeds),
                    Some(feed_url) => out.push(Outline {
                        feed_url,
                        site_url: attrs.html_url,
                        title,
                        folder: folder.as_deref().map(str::to_owned),
                    }),
                    None => folder = title.map(Rc::from).or(folder),
                }
                if is_start {
                    open.push(folder);
                }
            }
            Event::End(e) if e.name().as_ref().eq_ignore_ascii_case("outline") => {
                open.pop();
            }
            Event::Eof => break,
            _ => {}
        }
    }
    if !saw_opml {
        return Err(OpmlError::NotOpml("there is no <opml> element".into()));
    }
    Ok(out)
}

fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\t' => out.push_str("&#9;"),
            '\n' => out.push_str("&#10;"),
            '\r' => out.push_str("&#13;"),
            c if c < ' ' || c == '\u{fffe}' || c == '\u{ffff}' => {}
            c => out.push(c),
        }
    }
    out
}

fn write_feed(out: &mut String, indent: &str, o: &Outline) {
    let title = escape(o.title.as_deref().unwrap_or(""));
    out.push_str(&format!(
        "{indent}<outline type=\"rss\" text=\"{title}\" title=\"{title}\" xmlUrl=\"{}\"",
        escape(&o.feed_url)
    ));
    if let Some(site) = &o.site_url {
        out.push_str(&format!(" htmlUrl=\"{}\"", escape(site)));
    }
    out.push_str("/>\n");
}

/// Feeds without a folder come first. Each folder follows, in the order its first feed appeared.
pub fn write(title: &str, outlines: &[Outline]) -> String {
    let mut out =
        String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<opml version=\"2.0\">\n");
    out.push_str(&format!(
        "  <head>\n    <title>{}</title>\n  </head>\n  <body>\n",
        escape(title)
    ));
    for o in outlines.iter().filter(|o| o.folder.is_none()) {
        write_feed(&mut out, "    ", o);
    }
    let mut folders: Vec<&str> = Vec::new();
    for name in outlines.iter().filter_map(|o| o.folder.as_deref()) {
        if !folders.contains(&name) {
            folders.push(name);
        }
    }
    for name in folders {
        let name_attr = escape(name);
        out.push_str(&format!(
            "    <outline text=\"{name_attr}\" title=\"{name_attr}\">\n"
        ));
        for o in outlines
            .iter()
            .filter(|o| o.folder.as_deref() == Some(name))
        {
            write_feed(&mut out, "      ", o);
        }
        out.push_str("    </outline>\n");
    }
    out.push_str("  </body>\n</opml>\n");
    out
}
