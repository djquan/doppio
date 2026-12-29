//! From a mail as it was sent to an article that reads well on a phone.

mod blocks;
mod html;
mod text;
mod web_link;

use std::borrow::Cow;

use mail_parser::decoders::charsets::Charset;
use mail_parser::{AddressList, HeaderName, MessageParser, MessagePart, MessageRef, PartKind};
use url::Url;

use crate::article::{self, Body, ImageRewriter};
use crate::text::{MAX_NAME_CHARS, MAX_TITLE_CHARS, cap_chars, line};
use blocks::Block;

const MAX_ADDRESS_BYTES: usize = 254;
/// An HTML part with less text than this gives way to a text part that says more than the second.
const LITTLE_TEXT: usize = 40;
const MUCH_TEXT: usize = 200;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mail {
    pub message_id: Option<String>,
    /// The address in From, lowercased.
    pub sender: Option<String>,
    pub sender_name: Option<String>,
    /// Never empty. A mail without a subject gets the start of its text.
    pub title: String,
    pub sent_at: Option<i64>,
    /// Where the mail can be read on the web, when it says so.
    pub url: Option<Url>,
    pub excerpt: String,
    pub body: Body,
}

/// `None` when there is nothing to read in it.
pub fn read(raw: &[u8], images: &dyn ImageRewriter) -> Option<Mail> {
    read_with(raw, images, html::blocks, |_| {})
}

/// Choose the same message part as `read`, then omit remote images before signing any URL.
pub fn read_without_images(raw: &[u8], images: &dyn ImageRewriter) -> Option<Mail> {
    read_with(raw, images, html::blocks, |doc| {
        for img in doc.select("img").nodes() {
            let alt = img.attr("alt").unwrap_or_default();
            img.rename("span");
            img.retain_attrs(&[]);
            img.set_text(if alt.trim().is_empty() {
                "[Image omitted]"
            } else {
                alt.as_ref()
            });
        }
    })
}

/// As `read`, without the parts that are HTML when there is text to read instead.
pub fn read_text(raw: &[u8], images: &dyn ImageRewriter) -> Option<Mail> {
    read_with(raw, images, |_| Vec::new(), |_| {})
}

fn read_with(
    raw: &[u8],
    images: &dyn ImageRewriter,
    from_html: impl Fn(&str) -> Vec<Block>,
    shape: impl Fn(&dom_query::Document),
) -> Option<Mail> {
    let message = MessageParser::new().parse(raw)?;
    let root = message.root();
    let subject = subject(&root);

    let found = body(&root, &from_html);
    let found = blocks::finish(found, subject.as_deref());
    let html = article::clean(&blocks::render(&found.blocks), None, images, &shape);
    let body = article::measured(html);
    if body.text.trim().is_empty() && !body.html.contains("<img") {
        return None;
    }
    let excerpt = found.excerpt.unwrap_or_else(|| article::excerpt_of(&body));
    let from = first_address(root.from()).or_else(|| first_address(root.sender()));
    let (sender, sender_name) = from.unwrap_or_default();
    Some(Mail {
        message_id: root
            .message_id()
            .map(str::trim)
            .filter(|id| !id.is_empty())
            .map(str::to_owned),
        sender,
        sender_name,
        title: subject.unwrap_or_else(|| {
            if excerpt.is_empty() {
                "No subject".to_owned()
            } else {
                cap_chars(&excerpt, 80).to_owned()
            }
        }),
        sent_at: root
            .date()
            .filter(mail_parser::DateTime::is_valid)
            .map(|date| date.to_timestamp())
            .filter(|seconds| *seconds > 0)
            .map(|seconds| seconds.saturating_mul(1000)),
        url: found.url,
        excerpt,
        body,
    })
}

fn subject(root: &MessageRef<'_>) -> Option<String> {
    let given = root.subject()?;
    if given.contains(char::REPLACEMENT_CHARACTER)
        && let Some(header) = root.headers().get(HeaderName::Subject)
        && std::str::from_utf8(header.raw_value()).is_err()
    {
        // Not allowed in a header, and written all the same.
        let read = Charset::Windows1252.decode(header.raw_value());
        return clean(&read, MAX_TITLE_CHARS);
    }
    clean(given, MAX_TITLE_CHARS)
}

fn body(root: &MessageRef<'_>, from_html: &impl Fn(&str) -> Vec<Block>) -> Vec<Block> {
    let mut rich = Vec::new();
    for part in root.html_body() {
        match part.kind() {
            PartKind::Html => rich.extend(from_html(&decoded(&part))),
            PartKind::Text if is_plain(&part) => rich.extend(plain(&part)),
            _ => {}
        }
    }
    let length = blocks::text_length(&rich);
    if length >= LITTLE_TEXT {
        return rich;
    }
    let poor: Vec<Block> = root
        .text_body()
        .filter(|part| matches!(part.kind(), PartKind::Text) && is_plain(part))
        .flat_map(|part| plain(&part))
        .collect();
    if rich.is_empty() || blocks::text_length(&poor) >= MUCH_TEXT {
        poor
    } else {
        rich
    }
}

fn is_plain(part: &MessagePart<'_>) -> bool {
    part.content_type().is_none() || part.is_content_type("text", "plain")
}

fn plain(part: &MessagePart<'_>) -> Vec<Block> {
    let content_type = part.content_type();
    let says = |name: &str, value: &str| {
        content_type
            .as_ref()
            .and_then(|t| t.attribute(name))
            .is_some_and(|v| v.eq_ignore_ascii_case(value))
    };
    text::blocks(
        &decoded(part),
        says("format", "flowed").then(|| says("delsp", "yes")),
    )
}

/// Many senders write UTF-8 and call it Latin-1 or nothing at all, and some the other way around.
fn decoded(part: &MessagePart<'_>) -> String {
    let label = part
        .content_type()
        .and_then(|t| t.attribute("charset"))
        .and_then(|label| Charset::from_label(label.as_bytes()));
    let bytes = part.decoded();
    let charset = match label {
        None | Some(Charset::Utf8 | Charset::Windows1252) => {
            // In a mail that says it is UTF-8, a damaged letter is no reason to misread the rest.
            if label == Some(Charset::Utf8) || std::str::from_utf8(&bytes).is_ok() {
                Charset::Utf8
            } else {
                Charset::Windows1252
            }
        }
        Some(charset) => charset,
    };
    charset.decode(&bytes).into_owned()
}

fn first_address(list: Option<AddressList<'_>>) -> Option<(Option<String>, Option<String>)> {
    list?.mailboxes().find_map(|mailbox| {
        let address = mailbox.address().map(str::trim).map(str::to_lowercase)?;
        let usable = address.len() <= MAX_ADDRESS_BYTES
            && address.contains('@')
            && !address.contains(|c: char| c.is_whitespace() || c.is_control());
        let name = mailbox
            .name()
            .and_then(|name| clean(name.trim().trim_matches(['"', '\'']), MAX_NAME_CHARS))
            .filter(|name| !name.eq_ignore_ascii_case(&address));
        usable.then_some((Some(address), name))
    })
}

/// One line of text, without the characters that change the direction of what follows.
fn clean(text: &str, max: usize) -> Option<String> {
    let visible: Cow<'_, str> = if text.contains(is_unprintable) {
        text.chars()
            .map(|c| if is_unprintable(c) { ' ' } else { c })
            .collect::<String>()
            .into()
    } else {
        text.into()
    };
    line(&visible, max)
}

fn is_unprintable(c: char) -> bool {
    c.is_control() || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{feff}')
}
