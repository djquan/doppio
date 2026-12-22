//! Subscription lists.

use quick_xml::events::{BytesStart, Event};
use quick_xml::reader::Reader;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outline {
    /// As written in the file. The caller decides whether it is a usable URL.
    pub feed_url: String,
    pub site_url: Option<String>,
    pub title: Option<String>,
    /// The nearest enclosing outline that is a folder, meaning one without an `xmlUrl`.
    pub folder: Option<String>,
}

#[derive(Debug, thiserror::Error)]
#[error("this is not an OPML file: {0}")]
pub struct OpmlError(pub String);

struct Attrs {
    xml_url: Option<String>,
    html_url: Option<String>,
    title: Option<String>,
    text: Option<String>,
}

fn non_empty(s: String) -> Option<String> {
    let s = s.trim();
    (!s.is_empty()).then(|| s.to_string())
}

/// Entities are only the five XML ones and numeric references. Nothing is ever fetched or defined
/// by the document, and an unknown `&` stays as it is, because bare ampersands in URLs are common.
fn unescape(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let decoded = rest.find(';').filter(|&semi| semi <= 10).and_then(|semi| {
            let name = &rest[1..semi];
            let ch = match name {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                _ => name.strip_prefix('#').and_then(|num| {
                    let code = match num.strip_prefix(['x', 'X']) {
                        Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                        None => num.parse().ok()?,
                    };
                    char::from_u32(code)
                }),
            };
            ch.map(|c| (c, semi + 1))
        });
        match decoded {
            Some((ch, used)) => {
                out.push(ch);
                rest = &rest[used..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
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
        let slot = match name.as_str() {
            "xmlurl" => &mut attrs.xml_url,
            "htmlurl" => &mut attrs.html_url,
            "title" => &mut attrs.title,
            "text" => &mut attrs.text,
            _ => continue,
        };
        if slot.is_none() {
            *slot = non_empty(unescape(&attr.value));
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
    // One entry per open outline: its name if it is a folder, and whether it is a folder at all.
    let mut open: Vec<Option<String>> = Vec::new();

    loop {
        let event = reader.read_event().map_err(|e| OpmlError(e.to_string()))?;
        match event {
            Event::Start(e) | Event::Empty(e) if e.name().as_ref().eq_ignore_ascii_case("opml") => {
                saw_opml = true;
            }
            Event::Start(ref e) | Event::Empty(ref e) if saw_opml && is_outline(e) => {
                let attrs = read_attrs(e);
                let is_start = matches!(event, Event::Start(_));
                let title = attrs.title.or(attrs.text);
                match attrs.xml_url {
                    Some(feed_url) => {
                        let folder = open.iter().rev().find_map(Clone::clone);
                        out.push(Outline {
                            feed_url,
                            site_url: attrs.html_url,
                            title,
                            folder,
                        });
                        if is_start {
                            open.push(None);
                        }
                    }
                    None if is_start => open.push(title),
                    None => {}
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
        return Err(OpmlError("there is no <opml> element".into()));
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
