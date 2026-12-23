//! A mail in plain text, written for a screen of eighty columns.

use std::rc::Rc;

use url::Url;

use super::blocks::{Block, Format, Kind, Para, Piece, append};

/// Lines are taken as wrapped by hand only when the longest is at least this long.
const NARROWEST_WRAP: usize = 50;
const WIDEST_WRAP: usize = 100;
const MAX_LINK_CHARS: usize = 60;
const MAX_ADDRESS_BYTES: usize = 4000;

/// `flowed` is given for `format=flowed`, and says whether the space at the end of a line that
/// goes on is part of the text (`DelSp`).
pub fn blocks(text: &str, flowed: Option<bool>) -> Vec<Block> {
    let lines: Vec<Line> = text.lines().map(|line| Line::new(line, flowed)).collect();
    let longest = lines
        .iter()
        .map(|line| line.text.trim_end().chars().count())
        .filter(|length| *length <= WIDEST_WRAP)
        .max()
        .unwrap_or(0);
    let mut out = Vec::new();
    let mut rest = lines.as_slice();
    while let Some(first) = rest.first() {
        let quoted = first.quoted;
        let end = rest
            .iter()
            .position(|line| line.quoted != quoted)
            .unwrap_or(rest.len());
        let (run, after) = rest.split_at(end);
        let mut blocks = Vec::new();
        for paragraph in run.split(|line| line.text.trim().is_empty()) {
            append(&mut blocks, read_paragraph(paragraph, longest));
        }
        if quoted && !blocks.is_empty() {
            out.push(Block::Quote(blocks));
        } else {
            append(&mut out, blocks);
        }
        rest = after;
    }
    out
}

struct Line<'a> {
    text: &'a str,
    quoted: bool,
    /// Goes on in the next line, by the rules of `format=flowed`.
    soft: bool,
    keeps_space: bool,
}

impl<'a> Line<'a> {
    fn new(line: &'a str, flowed: Option<bool>) -> Self {
        let quoted = line.starts_with('>');
        let mut text = line.trim_start_matches(['>', ' ']);
        if !quoted {
            text = if flowed.is_some() {
                line.strip_prefix(' ').unwrap_or(line)
            } else {
                line
            };
        }
        let soft = flowed.is_some() && text.ends_with(' ') && text != "-- ";
        Self {
            text,
            quoted,
            soft,
            keeps_space: flowed != Some(true),
        }
    }
}

fn read_paragraph(lines: &[Line<'_>], longest: usize) -> Vec<Block> {
    let mut out = Vec::new();
    let mut open: Option<Open> = None;
    for (at, line) in lines.iter().enumerate() {
        let text = line.text.trim();
        if is_rule(text) {
            match open.take() {
                // Setext: a title with a line under it.
                Some(Open {
                    bullet: false,
                    text: title,
                    ..
                }) if lines.len() <= 2 && !title.contains('\n') => {
                    let mut para = Para::plain(&title);
                    para.kind = Kind::Heading(2);
                    out.push(Block::Para(para));
                }
                before => {
                    close(&mut out, before);
                    append(&mut out, [Block::Rule]);
                }
            }
            continue;
        }
        let bullet = ["- ", "* ", "\u{2022}", "\u{b7} ", "\u{30fb}"]
            .iter()
            .find_map(|mark| text.strip_prefix(mark));
        if let Some(item) = bullet {
            close(&mut out, open.take());
            open = Some(Open {
                bullet: true,
                text: item.trim_start().to_owned(),
            });
        } else if let Some(open) = &mut open {
            let before = &lines[at - 1];
            if goes_on(before, line, longest) {
                if before.keeps_space || !before.soft {
                    open.text.push(' ');
                }
            } else {
                open.text.push('\n');
            }
            open.text.push_str(text);
        } else {
            open = Some(Open {
                bullet: false,
                text: text.to_owned(),
            });
        }
    }
    close(&mut out, open);
    out
}

struct Open {
    bullet: bool,
    text: String,
}

fn close(out: &mut Vec<Block>, open: Option<Open>) {
    let Some(open) = open else { return };
    let mut para = Para::new(Kind::Text);
    for (at, line) in open.text.split('\n').enumerate() {
        if at > 0 {
            para.pieces.push(Piece::Break);
        }
        link(&mut para, line);
    }
    let paras: Vec<Block> = para.split().into_iter().map(Block::Para).collect();
    if paras.is_empty() {
        return;
    }
    if open.bullet {
        append(
            out,
            [Block::List {
                ordered: false,
                start: None,
                items: vec![paras],
                joins: true,
            }],
        );
    } else {
        append(out, paras);
    }
}

/// Whether the line break after `line` is only there because the line was full.
fn goes_on(line: &Line<'_>, next: &Line<'_>, longest: usize) -> bool {
    if line.soft {
        return true;
    }
    if longest < NARROWEST_WRAP {
        return false;
    }
    let word = next.text.split_whitespace().next().unwrap_or("");
    let length = line.text.trim_end().chars().count();
    length + 1 + word.chars().count() > longest || length * 100 >= longest * 85
}

fn is_rule(text: &str) -> bool {
    let mut chars = text.chars().filter(|c| !c.is_whitespace());
    let Some(first) = chars.next() else {
        return false;
    };
    if text == "--" {
        return true;
    }
    matches!(
        first,
        '-' | '=' | '*' | '_' | '~' | '#' | '\u{2014}' | '\u{2500}' | '\u{2501}'
    ) && chars.clone().count() >= 2
        && chars.all(|c| c == first)
}

/// Adds a line of text, with links where it has addresses.
fn link(para: &mut Para, line: &str) {
    let mut rest = line;
    let mut plain = String::new();
    while let Some(at) = [rest.find("https://"), rest.find("http://")]
        .into_iter()
        .flatten()
        .min()
    {
        let (before, from) = rest.split_at(at);
        let end = from
            .find(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | '"' | '\u{3000}'))
            .unwrap_or(from.len());
        let address = &from[..end];
        let address = if end <= MAX_ADDRESS_BYTES {
            without_punctuation(address)
        } else {
            address
        };
        plain.push_str(before);
        rest = &from[address.len()..];
        match Url::parse(address) {
            Ok(url) if address.len() <= MAX_ADDRESS_BYTES => {
                // <https://...> is how a mail marks where an address ends.
                if plain.ends_with('<') && rest.starts_with('>') {
                    plain.pop();
                    rest = &rest[1..];
                }
                para.pieces
                    .push(Piece::Text(std::mem::take(&mut plain), Format::default()));
                para.pieces.push(Piece::Text(
                    label(&url),
                    Format {
                        link: Some(Rc::from(url.as_str())),
                        ..Format::default()
                    },
                ));
            }
            _ => plain.push_str(address),
        }
    }
    plain.push_str(rest);
    para.pieces.push(Piece::Text(plain, Format::default()));
}

/// The address without what ends the sentence around it.
fn without_punctuation(address: &str) -> &str {
    let mut address = address;
    loop {
        let shorter = address.trim_end_matches(['.', ',', ';', ':', '!', '?', '\'', '*']);
        let shorter = [('(', ')'), ('[', ']')]
            .iter()
            .find(|(open, close)| {
                shorter.ends_with(*close)
                    && shorter.matches(*close).count() > shorter.matches(*open).count()
            })
            .map_or(shorter, |_| &shorter[..shorter.len() - 1]);
        if shorter.len() == address.len() {
            return address;
        }
        address = shorter;
    }
}

/// Addresses in newsletters carry long codes that nobody reads.
fn label(url: &Url) -> String {
    let host = url.host_str().unwrap_or_default();
    let host = host.strip_prefix("www.").unwrap_or(host);
    let path = url.path().trim_end_matches('/');
    let whole = format!("{host}{path}");
    if whole.chars().count() <= MAX_LINK_CHARS {
        return whole;
    }
    let cut: String = whole.chars().take(MAX_LINK_CHARS - 1).collect();
    format!("{cut}\u{2026}")
}
