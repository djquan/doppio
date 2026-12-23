//! A mail as a flat list of blocks: what is left when its layout is gone.

use std::collections::HashMap;
use std::fmt::Write;
use std::rc::Rc;

use url::Url;

use crate::article;

/// How far from either end of a mail its "view in browser" link can be.
const NEAR_THE_START: usize = 12;
const NEAR_THE_END: usize = 12;
const MAX_HEADING_CHARS: usize = 120;
/// Text outside links that makes a paragraph worth quoting in a list.
const EXCERPT_FROM: usize = 40;
const EXCERPT_CHARS: usize = 250;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Format {
    pub link: Option<Rc<str>>,
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
    pub code: bool,
    pub sup: bool,
    pub sub: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Image {
    pub src: String,
    pub alt: String,
    pub width: Option<u32>,
    pub height: Option<u32>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Piece {
    Text(String, Format),
    Image(Image, Format),
    Break,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Text,
    Heading(u8),
    Caption,
    Code,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Para {
    pub kind: Kind,
    pub rtl: bool,
    /// The average size of the letters, in pixels.
    pub size: f32,
    pub pieces: Vec<Piece>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Cell {
    pub header: bool,
    pub colspan: Option<u32>,
    pub rowspan: Option<u32>,
    pub blocks: Vec<Block>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Block {
    Para(Para),
    List {
        ordered: bool,
        start: Option<i64>,
        items: Vec<Vec<Block>>,
        /// Made from single rows or lines, so the next one belongs to it.
        joins: bool,
    },
    Quote(Vec<Block>),
    Figure(Vec<Block>),
    Table(Vec<Vec<Cell>>),
    Rule,
}

fn is_invisible(c: char) -> bool {
    matches!(
        c,
        '\u{ad}'
            | '\u{34f}'
            | '\u{61c}'
            | '\u{115f}'
            | '\u{1160}'
            | '\u{17b4}'
            | '\u{17b5}'
            | '\u{180e}'
            | '\u{200b}'..='\u{200f}'
            | '\u{202a}'..='\u{202e}'
            | '\u{2060}'..='\u{206f}'
            | '\u{2800}'
            | '\u{3164}'
            | '\u{feff}'
            | '\u{ffa0}'
    )
}

fn is_blank(text: &str) -> bool {
    text.chars().all(|c| c.is_whitespace() || is_invisible(c))
}

/// Removes the runs of invisible characters that push the text after them out of an inbox's
/// preview. A single one stays: it joins an emoji, or marks where a word may break.
fn without_padding(text: &str) -> String {
    if !text.contains(is_invisible) {
        return text.to_owned();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(first) = rest.chars().next() {
        let blank = |c: char| c.is_whitespace() || is_invisible(c);
        let end = rest
            .find(|c| blank(c) != blank(first))
            .unwrap_or(rest.len());
        let (run, after) = rest.split_at(end);
        if blank(first)
            && run.chars().count() >= 4
            && run.chars().filter(|c| is_invisible(*c)).count() >= 2
        {
            out.push(' ');
        } else {
            out.push_str(run);
        }
        rest = after;
    }
    out
}

impl Para {
    pub fn new(kind: Kind) -> Self {
        Self {
            kind,
            rtl: false,
            size: 0.0,
            pieces: Vec::new(),
        }
    }

    pub fn plain(text: &str) -> Self {
        let mut para = Self::new(Kind::Text);
        para.pieces
            .push(Piece::Text(text.to_owned(), Format::default()));
        para
    }

    pub fn text(&self) -> String {
        let mut out = String::new();
        for piece in &self.pieces {
            match piece {
                Piece::Text(text, _) => out.push_str(text),
                Piece::Break => out.push(' '),
                Piece::Image(..) => {}
            }
        }
        out
    }

    pub fn has_image(&self) -> bool {
        self.pieces.iter().any(|p| matches!(p, Piece::Image(..)))
    }

    fn is_empty(&self) -> bool {
        self.pieces.iter().all(|piece| match piece {
            Piece::Text(text, _) => is_blank(text),
            Piece::Image(..) => false,
            Piece::Break => true,
        })
    }

    /// The distinct addresses it links to.
    fn links(&self) -> Vec<Rc<str>> {
        let mut links: Vec<Rc<str>> = Vec::new();
        for piece in &self.pieces {
            if let Piece::Text(
                _,
                Format {
                    link: Some(link), ..
                },
            )
            | Piece::Image(
                _,
                Format {
                    link: Some(link), ..
                },
            ) = piece
                && !links.contains(link)
            {
                links.push(link.clone());
            }
        }
        links
    }

    fn unlinked_chars(&self) -> usize {
        self.pieces
            .iter()
            .map(|piece| match piece {
                Piece::Text(text, format) if format.link.is_none() => text.trim().chars().count(),
                _ => 0,
            })
            .sum()
    }

    pub fn is_only_links(&self) -> bool {
        self.unlinked_chars() == 0 && !self.links().is_empty()
    }

    pub fn is_bold(&self) -> bool {
        self.pieces.iter().all(|piece| match piece {
            Piece::Text(text, format) => format.bold || is_blank(text),
            _ => true,
        })
    }

    pub fn unbold(&mut self) {
        for piece in &mut self.pieces {
            if let Piece::Text(_, format) = piece {
                format.bold = false;
            }
        }
    }

    /// The paragraphs in this one: two line breaks in a row begin a new one. White space is
    /// collapsed as a browser does, and paragraphs with nothing to see are left out.
    pub fn split(self) -> Vec<Para> {
        let empty = Para {
            pieces: Vec::new(),
            ..self
        };
        let mut paras = vec![empty.clone()];
        let mut breaks = 0;
        for piece in merged(self.pieces) {
            match piece {
                Piece::Break => breaks += 1,
                Piece::Text(text, _) if breaks > 0 && is_blank(&text) => {}
                piece => {
                    let last = paras.last_mut().filter(|_| breaks < 2);
                    match last {
                        Some(para) => {
                            if breaks == 1 && !para.pieces.is_empty() {
                                para.pieces.push(Piece::Break);
                            }
                            para.pieces.push(piece);
                        }
                        None => paras.push(Para {
                            pieces: vec![piece],
                            ..empty.clone()
                        }),
                    }
                    breaks = 0;
                }
            }
        }
        paras.retain_mut(|para| {
            if para.kind != Kind::Code {
                para.collapse();
            }
            !para.is_empty()
        });
        paras
    }

    fn collapse(&mut self) {
        let mut after_space = true;
        for piece in &mut self.pieces {
            match piece {
                Piece::Text(text, _) => {
                    let mut out = String::with_capacity(text.len());
                    for c in without_padding(text).chars() {
                        let space = c.is_ascii_whitespace();
                        if !space {
                            out.push(c);
                        } else if !after_space {
                            out.push(' ');
                        }
                        after_space = space;
                    }
                    *text = out;
                }
                Piece::Image(..) => after_space = false,
                Piece::Break => after_space = true,
            }
        }
        self.trim(char::is_whitespace);
    }

    /// Removes what matches, and line breaks, from both ends.
    fn trim(&mut self, matches: impl Fn(char) -> bool) {
        while let Some(piece) = self.pieces.last_mut() {
            match piece {
                Piece::Text(text, _) => {
                    text.truncate(text.trim_end_matches(&matches).len());
                    if !text.is_empty() {
                        break;
                    }
                }
                Piece::Image(..) => break,
                Piece::Break => {}
            }
            self.pieces.pop();
        }
        let mut gone = 0;
        for piece in &mut self.pieces {
            match piece {
                Piece::Text(text, _) => {
                    *text = text.trim_start_matches(&matches).to_owned();
                    if !text.is_empty() {
                        break;
                    }
                }
                Piece::Image(..) => break,
                Piece::Break => {}
            }
            gone += 1;
        }
        self.pieces.drain(..gone);
    }
}

fn merged(pieces: Vec<Piece>) -> Vec<Piece> {
    let mut out: Vec<Piece> = Vec::with_capacity(pieces.len());
    for piece in pieces {
        match (out.last_mut(), piece) {
            (Some(Piece::Text(before, one)), Piece::Text(text, other)) if *one == other => {
                before.push_str(&text);
            }
            (_, piece) => out.push(piece),
        }
    }
    out
}

/// Adds blocks, and joins lists that were written as one table or line per item.
pub fn append(blocks: &mut Vec<Block>, more: impl IntoIterator<Item = Block>) {
    for block in more {
        match (blocks.last_mut(), block) {
            (
                Some(Block::List {
                    items, joins: true, ..
                }),
                Block::List {
                    items: more,
                    joins: true,
                    ..
                },
            ) => items.extend(more),
            (Some(Block::Rule), Block::Rule) => {}
            (_, block) => blocks.push(block),
        }
    }
}

pub fn text_length(blocks: &[Block]) -> usize {
    blocks
        .iter()
        .map(|block| text_of(block).trim().chars().count())
        .sum()
}

fn text_of(block: &Block) -> String {
    let all = |blocks: &[Block]| {
        let texts: Vec<String> = blocks.iter().map(text_of).collect();
        texts.join(" ")
    };
    match block {
        Block::Para(para) => para.text(),
        Block::Quote(blocks) | Block::Figure(blocks) => all(blocks),
        Block::List { items, .. } => items
            .iter()
            .map(|item| all(item))
            .collect::<Vec<_>>()
            .join(" "),
        Block::Table(rows) => rows
            .iter()
            .flatten()
            .map(|cell| all(&cell.blocks))
            .collect::<Vec<_>>()
            .join(" "),
        Block::Rule => String::new(),
    }
}

// ---- what the blocks of a mail mean ----

pub struct Finished {
    pub blocks: Vec<Block>,
    pub url: Option<Url>,
    pub excerpt: Option<String>,
}

pub fn finish(mut blocks: Vec<Block>, subject: Option<&str>) -> Finished {
    find_headings(&mut blocks);
    let mut url = take_web_link(&mut blocks);
    if let Some(subject) = subject {
        let link = drop_title(&mut blocks, subject);
        url = url.or(link);
    }
    blocks.retain(|block| !is_app_link(block));
    join_footnotes(&mut blocks);
    let mut tidy = Vec::with_capacity(blocks.len());
    append(&mut tidy, blocks);
    while matches!(tidy.last(), Some(Block::Rule)) {
        tidy.pop();
    }
    if matches!(tidy.first(), Some(Block::Rule)) {
        tidy.remove(0);
    }
    Finished {
        excerpt: excerpt(&tidy),
        blocks: tidy,
        url,
    }
}

/// Many mails set headings as large text in a table cell.
fn find_headings(blocks: &mut [Block]) {
    let mut letters: HashMap<i32, usize> = HashMap::new();
    let whole = |size: f32| size.round() as i32;
    for block in blocks.iter() {
        if let Block::Para(para) = block
            && para.kind == Kind::Text
        {
            *letters.entry(whole(para.size)).or_default() += para.text().chars().count();
        }
    }
    let Some(body) = letters
        .iter()
        .max_by_key(|(size, count)| (**count, -**size))
        .map(|(size, _)| *size as f32)
    else {
        return;
    };
    for block in blocks {
        let Block::Para(para) = block else { continue };
        if para.kind != Kind::Text || para.has_image() || para.size < 17.5 {
            continue;
        }
        let text = para.text();
        if text.chars().count() > MAX_HEADING_CHARS || !text.contains(char::is_alphabetic) {
            continue;
        }
        let ratio = para.size / body;
        if ratio >= 1.6 {
            para.kind = Kind::Heading(2);
        } else if ratio >= 1.25 {
            para.kind = Kind::Heading(3);
        }
    }
}

/// What a link to the web version of a mail says.
const WEB_VERSION: &[&str] = &[
    "in your browser",
    "in browser",
    "in a browser",
    "in web browser",
    "in your web browser",
    "in a web browser",
    "web version",
    "webversion",
    "web page version",
    "view online",
    "read online",
    "view it online",
    "read it online",
    "online version",
    "view on web",
    "view on the web",
    "read on the web",
    "open in web",
    "as a web page",
    "as a webpage",
    "im browser",
    "in ihrem browser",
    "in deinem browser",
    "online ansehen",
    "online lesen",
    "onlineversion",
    "online-version",
    "dans le navigateur",
    "dans votre navigateur",
    "dans un navigateur",
    "version en ligne",
    "lire en ligne",
    "version web",
    "en el navegador",
    "en tu navegador",
    "en su navegador",
    "versi\u{f3}n web",
    "ver online",
    "no navegador",
    "no seu navegador",
    "vers\u{e3}o web",
    "nel browser",
    "nel tuo browser",
    "versione web",
    "versione online",
    "in je browser",
    "in uw browser",
    "in de browser",
    "webversie",
    "online bekijken",
    "bekijk online",
    "w przegl\u{105}darce",
    "i webbl\u{e4}saren",
    "i browseren",
    "i nettleseren",
    "\u{30d6}\u{30e9}\u{30a6}\u{30b6}\u{3067}",
    "web\u{7248}",
    "\u{30a6}\u{30a7}\u{30d6}\u{7248}",
];

/// The words that lines with such a link are made of, besides the phrases above. A line with any
/// other word says something of its own.
const AROUND_WEB_VERSION: &str = "
    a an and are as at button can cannot click correctly display displayed displaying e edition
    email emails full having here if image images in is issue issues it letter link mail message my
    newsletter not on online open or our page please post problem problems properly read reading
    see seeing show the this to trouble unable version view viewing visit web webpage with you
    your can't isn't doesn't don't aren't e-mail e-mails
    als angezeigt anschauen anzeigen ansehen bitte betrachten dargestellt der die diese dieser
    dieses diesen falls hier ihnen ihr im klicke klicken korrekt lesen nachricht nicht \u{f6}ffnen
    probleme richtig sehen sie um wenn wird zu zum zur
    acc\u{e9}der affiche afficher ce cet cette cliquez consulter correctement courriel dans de des
    en est ici il la le les lettre lien lire ne ouvrir pas pour s'affiche si sur voir vous
    abrir aqu\u{ed} bien bolet\u{ed}n clic con correctamente correo el ena este esta haga leer lo
    mensaje no para problemas puede puedes pulse ver visualizar
    abra aqui clique consegue corretamente esse mensagem n\u{e3}o o se
    apri clicca correttamente di leggi leggere messaggio non puoi qui questa questo vedi
    visualizza visualizzare
    bekijk bekijken bericht deze goed het kunt lees lezen niet nieuwsbrief of openen te u wordt
    otw\u{f3}rz t\u{119} wiadomo\u{15b}\u{107} zobacz
    det detta e-post e-posten h\u{e4}r i l\u{e4}s \u{f6}ppna visa
    \u{e5}bn dette denne her l\u{e6}s mailen nyhedsbrev nyhedsbrevet nyhetsbrev nyhetsbrevet
    \u{e5}pne vis
";
/// The same for Japanese, which has no spaces between words.
const AROUND_WEB_VERSION_JA: &[&str] = &[
    "\u{8868}\u{793a}\u{3055}\u{308c}\u{306a}\u{3044}",
    "\u{6b63}\u{3057}\u{304f}",
    "\u{65b9}",
    "\u{672c}",
    "\u{304c}",
    "\u{8868}\u{793a}\u{3059}\u{308b}",
    "\u{8868}\u{793a}",
    "\u{958b}\u{304f}",
    "\u{898b}\u{308b}",
    "\u{8aad}\u{3080}",
    "\u{3053}\u{3061}\u{3089}",
    "\u{3053}\u{306e}",
    "\u{30e1}\u{30fc}\u{30eb}",
    "\u{3092}",
    "\u{306f}",
    "\u{3067}",
];

/// The text without links that show their own address, as those in plain text do.
fn text_without_addresses(para: &Para) -> String {
    let mut out = String::new();
    for piece in &para.pieces {
        match piece {
            Piece::Text(
                text,
                Format {
                    link: Some(link), ..
                },
            ) if text.contains('.') && link.contains(text.trim()) => {}
            Piece::Text(text, _) => out.push_str(text),
            Piece::Image(..) | Piece::Break => out.push(' '),
        }
    }
    out
}

/// Whether the text is about the web version of the mail and about nothing else.
fn is_about_web_version(text: &str) -> bool {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut text = text.to_lowercase().replace('\u{2019}', "'");
    if !WEB_VERSION.iter().any(|phrase| text.contains(phrase)) {
        return false;
    }
    for phrase in WEB_VERSION.iter().chain(AROUND_WEB_VERSION_JA) {
        text = text.replace(phrase, " ");
    }
    text.split(|c: char| !(c.is_alphanumeric() || matches!(c, '\'' | '-')))
        .map(|word| word.trim_matches(['\'', '-']))
        .filter(|word| !word.is_empty())
        .all(|word| {
            AROUND_WEB_VERSION
                .split_whitespace()
                .any(|known| known == word)
        })
}

fn web_address(link: &str) -> Option<Url> {
    Url::parse(link)
        .ok()
        .filter(|url| matches!(url.scheme(), "http" | "https"))
}

/// The words of a link, and whether it stands apart from the text around it: that text ends at
/// a separator or a line break, or is a link itself.
fn words_of(para: &Para, link: &Rc<str>) -> (String, bool) {
    let has_link = |piece: &Piece| match piece {
        Piece::Text(_, format) => format.link.as_ref() == Some(link),
        _ => false,
    };
    let pieces = &para.pieces;
    let words = pieces
        .iter()
        .filter(|piece| has_link(piece))
        .filter_map(|piece| match piece {
            Piece::Text(text, _) => Some(text.as_str()),
            _ => None,
        })
        .collect();
    let first = pieces.iter().position(has_link).unwrap_or(0);
    let last = pieces.iter().rposition(has_link).unwrap_or(0);
    let unlinked = |piece: &Piece| match piece {
        Piece::Text(text, format) if format.link.is_none() => Some(text.trim().to_owned()),
        _ => None,
    };
    let before: String = pieces[..first]
        .iter()
        .rev()
        .map_while(unlinked)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    let after: String = pieces[last + 1..].iter().map_while(unlinked).collect();
    let apart = before.chars().next_back().is_none_or(is_separator)
        && after.chars().next().is_none_or(is_separator);
    (words, apart)
}

/// Finds the link to the web version and removes it, since the reader has its own. If in doubt
/// the line stays, because losing something that was written is worse.
fn take_web_link(blocks: &mut Vec<Block>) -> Option<Url> {
    let count = blocks.len();
    let start = 0..count.min(NEAR_THE_START);
    let end = count.saturating_sub(NEAR_THE_END).max(start.end)..count;
    for at in start.chain(end) {
        let Block::Para(para) = &mut blocks[at] else {
            continue;
        };
        let links = para.links();
        let text = para.text();
        let all_about_it = links.len() == 1 && is_about_web_version(&text_without_addresses(para));
        let named = links.iter().find(|link| {
            let (words, apart) = words_of(para, link);
            (apart || all_about_it) && is_about_web_version(&words)
        });
        if let Some(link) = named {
            let Some(url) = web_address(link) else {
                continue;
            };
            let link = link.clone();
            para.pieces.retain(|piece| {
                !matches!(piece, Piece::Text(_, format) if format.link.as_ref() == Some(&link))
            });
            para.trim(is_separator);
            // "Trouble reading this?" says nothing without its link.
            if para.is_empty() || para.links().is_empty() && text.contains('?') {
                blocks.remove(at);
            }
            return Some(url);
        }
        if let [link] = links.as_slice()
            && all_about_it
            && let Some(url) = web_address(link)
        {
            blocks.remove(at);
            return Some(url);
        }
    }
    None
}

pub fn is_separator(c: char) -> bool {
    c.is_whitespace()
        || matches!(
            c,
            '|' | '\u{2022}' | '\u{b7}' | '-' | '\u{2013}' | '\u{2014}' | '/' | ':' | '(' | ')'
        )
}

fn letters_of(text: &str) -> String {
    text.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// Removes the first line when it only repeats the subject. The link on it leads to the post.
fn drop_title(blocks: &mut Vec<Block>, subject: &str) -> Option<Url> {
    let subject = letters_of(subject);
    if subject.is_empty() {
        return None;
    }
    let at = blocks
        .iter()
        .take(NEAR_THE_START)
        .position(|block| match block {
            Block::Para(para) => !para.has_image() && letters_of(&para.text()) == subject,
            _ => false,
        })?;
    let Block::Para(title) = blocks.remove(at) else {
        return None;
    };
    title.links().first().and_then(|link| web_address(link))
}

/// Puts the number of a footnote in front of its text when it stands in a block of its own.
fn join_footnotes(blocks: &mut Vec<Block>) {
    let mut at = 0;
    while at + 1 < blocks.len() {
        if let Block::Para(number) = &blocks[at]
            && let [Piece::Text(_, Format { sup: true, .. })] = number.pieces.as_slice()
            && matches!(&blocks[at + 1], Block::Para(note) if note.kind == Kind::Text)
            && let Block::Para(mut number) = blocks.remove(at)
            && let Block::Para(note) = &mut blocks[at]
        {
            number
                .pieces
                .push(Piece::Text(" ".to_owned(), Format::default()));
            number.pieces.append(&mut note.pieces);
            note.pieces = number.pieces;
        }
        at += 1;
    }
}

fn is_app_link(block: &Block) -> bool {
    const PHRASES: &[&str] = &["read in app", "open in app", "listen in app"];
    matches!(block, Block::Para(para) if para.is_only_links()
        && PHRASES.contains(&para.text().trim().to_lowercase().as_str()))
}

fn excerpt(blocks: &[Block]) -> Option<String> {
    let first = blocks.iter().position(|block| {
        matches!(block, Block::Para(para)
            if para.kind == Kind::Text && para.unlinked_chars() >= EXCERPT_FROM)
    })?;
    let mut text = String::new();
    for block in &blocks[first..] {
        text.push_str(&text_of(block));
        text.push(' ');
        if text.chars().count() > EXCERPT_CHARS {
            break;
        }
    }
    Some(article::excerpt(&text))
}

// ---- HTML ----

fn escape(out: &mut String, text: &str) {
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            c => out.push(c),
        }
    }
}

/// Not sanitized: addresses are as the mail has them.
pub fn render(blocks: &[Block]) -> String {
    let mut out = String::new();
    for block in blocks {
        render_block(&mut out, block);
    }
    out
}

fn render_block(out: &mut String, block: &Block) {
    match block {
        Block::Para(para) => {
            let tag = match para.kind {
                Kind::Text => "p",
                Kind::Heading(1) => "h1",
                Kind::Heading(2) => "h2",
                Kind::Heading(3) => "h3",
                Kind::Heading(4) => "h4",
                Kind::Heading(5) => "h5",
                Kind::Heading(_) => "h6",
                Kind::Caption => "figcaption",
                Kind::Code => "pre",
            };
            let direction = if para.rtl { " dir=\"rtl\"" } else { "" };
            let _ = write!(out, "<{tag}{direction}>");
            render_pieces(out, para);
            let _ = write!(out, "</{tag}>");
        }
        Block::List {
            ordered,
            start,
            items,
            ..
        } => {
            let tag = if *ordered { "ol" } else { "ul" };
            match start {
                Some(start) if *ordered => {
                    let _ = write!(out, "<ol start=\"{start}\">");
                }
                _ => {
                    let _ = write!(out, "<{tag}>");
                }
            }
            for item in items {
                out.push_str("<li>");
                render_content(out, item);
                out.push_str("</li>");
            }
            let _ = write!(out, "</{tag}>");
        }
        Block::Quote(blocks) => {
            out.push_str("<blockquote>");
            out.push_str(&render(blocks));
            out.push_str("</blockquote>");
        }
        Block::Figure(blocks) => {
            out.push_str("<figure>");
            for block in blocks {
                match block {
                    Block::Para(para) if para.kind == Kind::Text => render_pieces(out, para),
                    block => render_block(out, block),
                }
            }
            out.push_str("</figure>");
        }
        Block::Table(rows) => {
            out.push_str("<table><tbody>");
            for row in rows {
                out.push_str("<tr>");
                for cell in row {
                    let tag = if cell.header { "th" } else { "td" };
                    let _ = write!(out, "<{tag}");
                    for (name, span) in [("colspan", cell.colspan), ("rowspan", cell.rowspan)] {
                        if let Some(span) = span {
                            let _ = write!(out, " {name}=\"{span}\"");
                        }
                    }
                    out.push('>');
                    render_content(out, &cell.blocks);
                    let _ = write!(out, "</{tag}>");
                }
                out.push_str("</tr>");
            }
            out.push_str("</tbody></table>");
        }
        Block::Rule => out.push_str("<hr>"),
    }
}

/// The content of a list item or a cell. One paragraph needs no element of its own.
fn render_content(out: &mut String, blocks: &[Block]) {
    match blocks {
        [Block::Para(para), rest @ ..]
            if para.kind == Kind::Text
                && !para.rtl
                && rest.iter().all(|b| matches!(b, Block::List { .. })) =>
        {
            render_pieces(out, para);
            out.push_str(&render(rest));
        }
        blocks => out.push_str(&render(blocks)),
    }
}

fn render_pieces(out: &mut String, para: &Para) {
    let in_heading = matches!(para.kind, Kind::Heading(_));
    let mut open: Vec<(String, &'static str)> = Vec::new();
    let mut breaks = 0;
    for piece in &para.pieces {
        let tags = match piece {
            Piece::Text(_, format) | Piece::Image(_, format) => tags(format, in_heading),
            Piece::Break => {
                breaks += 1;
                continue;
            }
        };
        let same = open.iter().zip(&tags).take_while(|(a, b)| a == b).count();
        for (_, close) in open.drain(same..).rev() {
            out.push_str(close);
        }
        for _ in 0..std::mem::take(&mut breaks) {
            out.push_str(if para.kind == Kind::Code {
                "\n"
            } else {
                "<br>"
            });
        }
        for tag in &tags[same..] {
            out.push_str(&tag.0);
        }
        open = tags;
        match piece {
            Piece::Text(text, _) => escape(out, text),
            Piece::Image(image, _) => render_image(out, image),
            Piece::Break => {}
        }
    }
    for (_, close) in open.iter().rev() {
        out.push_str(close);
    }
}

fn tags(format: &Format, in_heading: bool) -> Vec<(String, &'static str)> {
    let mut tags = Vec::new();
    if let Some(link) = &format.link {
        let mut open = String::from("<a href=\"");
        escape(&mut open, link);
        open.push_str("\">");
        tags.push((open, "</a>"));
    }
    for (on, open, close) in [
        (format.bold && !in_heading, "<strong>", "</strong>"),
        (format.italic, "<em>", "</em>"),
        (format.strike, "<s>", "</s>"),
        (format.sup, "<sup>", "</sup>"),
        (format.sub, "<sub>", "</sub>"),
        (format.code, "<code>", "</code>"),
    ] {
        if on {
            tags.push((open.to_owned(), close));
        }
    }
    tags
}

fn render_image(out: &mut String, image: &Image) {
    out.push_str("<img src=\"");
    escape(out, &image.src);
    out.push_str("\" alt=\"");
    escape(out, &image.alt);
    out.push('"');
    for (name, value) in [("width", image.width), ("height", image.height)] {
        if let Some(value) = value {
            let _ = write!(out, " {name}=\"{value}\"");
        }
    }
    out.push('>');
}
