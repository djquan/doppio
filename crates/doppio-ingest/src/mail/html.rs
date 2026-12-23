//! Newsletters are laid out with tables inside tables, sized for a mail program from 2003.
//! This walks what they would show and keeps the text, links, lists, images and real tables.

use std::collections::HashMap;
use std::rc::Rc;

use dom_query::{Document, NodeRef};

use super::blocks::{Block, Cell, Format, Image, Kind, Para, Piece, append, is_separator};
use crate::depth::tame;

const NORMAL_SIZE: f32 = 16.0;
/// Text this small is there for spam filters and inbox previews, not for people.
const INVISIBLE_SIZE: f32 = 1.0;
/// Text placed this many pixels to the left or above is out of sight.
const FAR_OUTSIDE: f32 = -999.0;
const MAX_STYLE_RULES: usize = 5000;
/// An image up to this many pixels is an icon.
const ICON: f32 = 48.0;
/// An image up to this many pixels in one direction is there to make space or to count.
const SPACER: f32 = 10.0;
const MAX_CELL_CHARS: usize = 200;

pub fn blocks(html: &str) -> Vec<Block> {
    let doc = Document::from(tame(html).as_ref());
    let walker = Walker {
        rules: Rules::of(&doc),
    };
    let mut out = Collector::default();
    let context = Context {
        kind: Kind::Text,
        size: NORMAL_SIZE,
        format: Format::default(),
        preserve: false,
        rtl: false,
    };
    walker.children(&doc.root(), &context, &mut out);
    out.finish()
}

// ---- styles ----

#[derive(Debug, Clone, Copy, PartialEq)]
enum Display {
    None,
    Block,
    Inline,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Size {
    Pixels(f32),
    /// Times the size of the text around it.
    Times(f32),
}

/// What of an element's style matters here.
#[derive(Debug, Clone, Default)]
struct Look {
    display: Option<Display>,
    invisible: Option<bool>,
    transparent: Option<bool>,
    clips: Option<bool>,
    placed: Option<bool>,
    outside: Option<bool>,
    max_height: Option<f32>,
    height: Option<f32>,
    width: Option<f32>,
    size: Option<Size>,
    bold: Option<bool>,
    italic: Option<bool>,
    strike: Option<bool>,
    preserve: Option<bool>,
    rtl: Option<bool>,
    line: Option<bool>,
    filled: Option<bool>,
}

fn pixels(value: &str) -> Option<f32> {
    let number = value.strip_suffix("px").unwrap_or(value).trim();
    number.parse().ok().filter(|n: &f32| n.is_finite())
}

fn font_size(value: &str) -> Option<Size> {
    let number = |unit: &str| {
        value
            .strip_suffix(unit)
            .and_then(|n| n.trim().parse::<f32>().ok())
    };
    pixels(value)
        .map(Size::Pixels)
        .or_else(|| number("rem").map(|n| Size::Pixels(n * NORMAL_SIZE)))
        .or_else(|| number("em").map(Size::Times))
        .or_else(|| number("%").map(|n| Size::Times(n / 100.0)))
        .or_else(|| number("pt").map(|n| Size::Pixels(n * 4.0 / 3.0)))
}

impl Look {
    fn read(&mut self, declarations: &str) {
        for declaration in declarations.split(';') {
            let Some((name, value)) = declaration.split_once(':') else {
                continue;
            };
            let value = value.trim().to_ascii_lowercase();
            let value = value.trim_end_matches("!important").trim();
            match name.trim().to_ascii_lowercase().as_str() {
                "display" => {
                    self.display = match value {
                        "none" => Some(Display::None),
                        "inline" => Some(Display::Inline),
                        // Links and columns are both set this way, and only the first are inline.
                        "inline-block" | "inline-flex" => None,
                        _ => Some(Display::Block),
                    }
                }
                "visibility" => self.invisible = Some(matches!(value, "hidden" | "collapse")),
                "opacity" => self.transparent = Some(value.parse() == Ok(0.0)),
                "overflow" | "overflow-y" => self.clips = Some(value == "hidden"),
                "max-height" => self.max_height = pixels(value),
                "height" => self.height = pixels(value),
                "width" => self.width = pixels(value),
                // The size stands before the line height and the name of the font.
                "font" => {
                    let size = value
                        .split_whitespace()
                        .map(|part| part.split('/').next().unwrap_or(part))
                        // A number without a unit is the weight.
                        .filter(|part| *part == "0" || part.parse::<f32>().is_err())
                        .find_map(font_size);
                    self.size = size.or(self.size);
                }
                "position" => self.placed = Some(matches!(value, "absolute" | "fixed")),
                "left" | "top" => {
                    let far = pixels(value).is_some_and(|n| n <= FAR_OUTSIDE);
                    self.outside = Some(far || self.outside == Some(true));
                }
                "font-size" => self.size = font_size(value).or(self.size),
                "font-weight" => {
                    self.bold = match value {
                        "bold" | "bolder" => Some(true),
                        "normal" | "lighter" => Some(false),
                        value => value.parse().ok().map(|weight: f32| weight >= 600.0),
                    }
                }
                "font-style" => self.italic = Some(matches!(value, "italic" | "oblique")),
                "text-decoration" | "text-decoration-line" => {
                    self.strike = Some(value.contains("line-through"));
                }
                "white-space" => {
                    self.preserve = Some(matches!(
                        value,
                        "pre" | "pre-wrap" | "pre-line" | "break-spaces"
                    ));
                }
                "direction" => self.rtl = Some(value == "rtl"),
                "border-top" | "border-bottom" | "border" => {
                    let drawn = !value
                        .split_whitespace()
                        .any(|part| matches!(part, "none" | "hidden") || pixels(part) == Some(0.0));
                    self.line = Some(drawn || self.line == Some(true));
                }
                "background" | "background-color" => {
                    self.filled = Some(!matches!(value, "transparent" | "none" | "inherit"));
                }
                _ => {}
            }
        }
    }

    fn is_hidden(&self) -> bool {
        let flat = |height: Option<f32>| height.is_some_and(|h| h <= 1.0);
        self.display == Some(Display::None)
            || self.invisible == Some(true)
            || self.transparent == Some(true)
            || self.placed == Some(true) && self.outside == Some(true)
            || self.clips == Some(true) && (flat(self.max_height) || flat(self.height))
    }
}

/// The rules of the mail's style sheets that name one class or id and always apply.
#[derive(Default)]
struct Rules(HashMap<String, String>);

impl Rules {
    fn of(doc: &Document) -> Self {
        let mut rules = Self::default();
        for sheet in doc.select("style").nodes() {
            // Old mail programs are kept from showing a style sheet by a comment around it.
            let css = sheet.text().replace("<!--", " ").replace("-->", " ");
            rules.read(&without_comments(&css));
        }
        rules
    }

    fn read(&mut self, css: &str) {
        let mut rest = css;
        while let Some(open) = rest.find('{') {
            let selectors = &rest[..open];
            // What stands before a rule without a body, such as @import, ends with a semicolon.
            let selectors = selectors.rsplit(';').next().unwrap_or(selectors).trim();
            let body = &rest[open + 1..];
            if selectors.starts_with('@') {
                rest = &body[end_of_nested(body)..];
                continue;
            }
            let close = body.find('}').unwrap_or(body.len());
            for selector in selectors.split(',').map(str::trim) {
                if let Some(name) = simple_selector(selector)
                    && self.0.len() < MAX_STYLE_RULES
                {
                    let all = self.0.entry(name.to_owned()).or_default();
                    all.push_str(&body[..close]);
                    all.push(';');
                }
            }
            rest = body.get(close + 1..).unwrap_or("");
        }
    }

    fn look(&self, node: &NodeRef<'_>) -> Look {
        let mut look = Look::default();
        if !self.0.is_empty() {
            let id = node.attr("id").map(|id| format!("#{}", id.trim()));
            let classes = node.attr("class").unwrap_or_default();
            let names = classes.split_whitespace().map(|class| format!(".{class}"));
            for name in names.chain(id) {
                if let Some(declarations) = self.0.get(&name) {
                    look.read(declarations);
                }
            }
        }
        if let Some(style) = node.attr("style") {
            look.read(&style);
        }
        look
    }
}

fn without_comments(css: &str) -> String {
    let mut out = String::with_capacity(css.len());
    let mut rest = css;
    while let Some(start) = rest.find("/*") {
        out.push_str(&rest[..start]);
        rest = rest[start + 2..]
            .find("*/")
            .map_or("", |end| &rest[start + 2 + end + 2..]);
    }
    out.push_str(rest);
    out
}

/// Just past the bracket that closes a block whose first bracket is open already.
fn end_of_nested(css: &str) -> usize {
    let mut depth = 1;
    for (at, byte) in css.bytes().enumerate() {
        match byte {
            b'{' => depth += 1,
            b'}' => depth -= 1,
            _ => {}
        }
        if depth == 0 {
            return at + 1;
        }
    }
    css.len()
}

/// `.preheader`, `div.preheader` or `#preheader`, without the element.
fn simple_selector(selector: &str) -> Option<&str> {
    let at = selector.find(['.', '#'])?;
    let (element, name) = selector.split_at(at);
    let plain = |s: &str| {
        s.chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '-' | '_'))
    };
    (plain(element) && name.len() > 1 && plain(&name[1..])).then_some(name)
}

// ---- the walk ----

#[derive(Debug, Clone)]
struct Context {
    kind: Kind,
    size: f32,
    format: Format,
    /// Line breaks in the text are line breaks.
    preserve: bool,
    rtl: bool,
}

#[derive(Default)]
struct Collector {
    blocks: Vec<Block>,
    para: Option<Para>,
    /// Letters in the open paragraph and the sum of their sizes.
    letters: usize,
    sizes: f32,
}

impl Collector {
    fn para(&mut self, context: &Context) -> &mut Para {
        self.para.get_or_insert_with(|| Para {
            rtl: context.rtl,
            ..Para::new(context.kind)
        })
    }

    fn text(&mut self, text: &str, context: &Context) {
        if context.size <= INVISIBLE_SIZE {
            return;
        }
        let letters = text.split_whitespace().map(str::len).sum::<usize>();
        self.letters += letters;
        self.sizes += letters as f32 * context.size;
        let para = self.para(context);
        if context.preserve && context.kind != Kind::Code {
            for (at, line) in text.split('\n').enumerate() {
                if at > 0 {
                    para.pieces.push(Piece::Break);
                }
                para.pieces
                    .push(Piece::Text(line.to_owned(), context.format.clone()));
            }
        } else {
            para.pieces
                .push(Piece::Text(text.to_owned(), context.format.clone()));
        }
    }

    fn piece(&mut self, piece: Piece, context: &Context) {
        self.para(context).pieces.push(piece);
    }

    fn end_para(&mut self) {
        let (letters, sizes) = (
            std::mem::take(&mut self.letters),
            std::mem::take(&mut self.sizes),
        );
        if let Some(mut para) = self.para.take() {
            para.size = if letters > 0 {
                sizes / letters as f32
            } else {
                NORMAL_SIZE
            };
            append(&mut self.blocks, para.split().into_iter().map(Block::Para));
        }
    }

    fn add(&mut self, more: impl IntoIterator<Item = Block>) {
        self.end_para();
        append(&mut self.blocks, more);
    }

    fn finish(mut self) -> Vec<Block> {
        self.end_para();
        self.blocks
    }
}

struct Walker {
    rules: Rules,
}

const DROPPED: &[&str] = &[
    "head",
    "script",
    "style",
    "title",
    "template",
    "svg",
    "math",
    "object",
    "embed",
    "applet",
    "audio",
    "video",
    "canvas",
    "iframe",
    "frame",
    "frameset",
    "noframes",
    "noembed",
    "button",
    "input",
    "select",
    "textarea",
    "datalist",
    "map",
    "xmp",
    "plaintext",
    "dialog",
];

const BLOCKS: &[&str] = &[
    "address",
    "article",
    "aside",
    "body",
    "caption",
    "center",
    "dd",
    "details",
    "div",
    "dl",
    "dt",
    "fieldset",
    "figcaption",
    "footer",
    "form",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "header",
    "html",
    "legend",
    "li",
    "main",
    "nav",
    "p",
    "pre",
    "section",
    "summary",
    "table",
    "tbody",
    "td",
    "tfoot",
    "th",
    "thead",
];

impl Walker {
    fn children(&self, node: &NodeRef<'_>, context: &Context, out: &mut Collector) {
        for child in node.children_it(false) {
            if child.is_text() {
                out.text(&child.text(), context);
            } else if child.is_element() {
                self.element(&child, context, out);
            }
        }
    }

    /// What is in an element, on its own.
    fn inside(&self, node: &NodeRef<'_>, context: &Context) -> Vec<Block> {
        let mut out = Collector::default();
        self.children(node, context, &mut out);
        out.finish()
    }

    fn element(&self, node: &NodeRef<'_>, outer: &Context, out: &mut Collector) {
        let name = node.node_name().unwrap_or_default();
        let name = name.as_ref();
        if DROPPED.contains(&name) || node.has_attr("hidden") {
            return;
        }
        let look = self.rules.look(node);
        if look.is_hidden() {
            return;
        }
        let context = inner_context(node, name, &look, outer);
        match name {
            "br" => out.piece(Piece::Break, outer),
            "hr" => out.add([Block::Rule]),
            "img" => image(node, &look, &context, out),
            "ul" | "ol" => {
                let list = self.list(node, name == "ol", &context);
                out.add(list);
            }
            "blockquote" => {
                let blocks = self.inside(node, &context);
                if !blocks.is_empty() {
                    out.add([Block::Quote(blocks)]);
                }
            }
            "figure" => {
                let blocks = self.inside(node, &context);
                let captioned = blocks
                    .iter()
                    .any(|b| matches!(b, Block::Para(para) if para.kind == Kind::Caption));
                if captioned {
                    out.add([Block::Figure(blocks)]);
                } else {
                    out.add(blocks);
                }
            }
            "tr" => {
                let cells = node
                    .children_it(false)
                    .filter(NodeRef::is_element)
                    .map(|cell| {
                        let mut inner = Collector::default();
                        self.element(&cell, &context, &mut inner);
                        inner.finish()
                    })
                    .collect();
                out.add(join_cells(cells));
            }
            "table" => match self.data_table(node, &context) {
                Some(table) => out.add([table]),
                None => self.block(node, &look, &context, out),
            },
            name if look.display == Some(Display::Block)
                || BLOCKS.contains(&name)
                    && (name != "div" || look.display != Some(Display::Inline)) =>
            {
                self.block(node, &look, &context, out);
            }
            _ => self.children(node, &context, out),
        }
    }

    fn block(&self, node: &NodeRef<'_>, look: &Look, context: &Context, out: &mut Collector) {
        out.end_para();
        let before = out.blocks.len();
        self.children(node, context, out);
        out.end_para();
        let draws = look.line == Some(true)
            || look.height.is_some_and(|h| (1.0..=3.0).contains(&h))
                && (look.filled == Some(true) || node.has_attr("bgcolor"));
        if draws && out.blocks.len() == before && node.node_name().as_deref() != Some("table") {
            out.add([Block::Rule]);
        }
    }

    fn list(&self, node: &NodeRef<'_>, ordered: bool, context: &Context) -> Option<Block> {
        let mut items: Vec<Vec<Block>> = Vec::new();
        for child in node.children_it(false) {
            if !child.is_element() {
                continue;
            }
            let mut inner = Collector::default();
            self.element(&child, context, &mut inner);
            let blocks = inner.finish();
            if blocks.is_empty() {
                continue;
            }
            let nested = matches!(child.node_name().as_deref(), Some("ul" | "ol"));
            match items.last_mut().filter(|_| nested) {
                Some(item) => append(item, blocks),
                None => items.push(blocks),
            }
        }
        (!items.is_empty()).then(|| Block::List {
            ordered,
            start: node.attr("start").and_then(|n| n.trim().parse().ok()),
            items,
            joins: false,
        })
    }

    /// The table as one, if it holds data and not the layout of the mail.
    fn data_table(&self, table: &NodeRef<'_>, context: &Context) -> Option<Block> {
        let role = table.attr("role").unwrap_or_default();
        if matches!(role.trim(), "presentation" | "none") {
            return None;
        }
        let mut rows = Vec::new();
        for node in table.descendants_it() {
            let Some(name) = node.node_name() else {
                continue;
            };
            match name.as_ref() {
                "table" | "img" | "ul" | "ol" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6"
                | "blockquote" | "hr" | "pre" => return None,
                "tr" => rows.push(node),
                _ => {}
            }
        }
        if rows.len() < 2 {
            return None;
        }
        let mut rows: Vec<Vec<Cell>> = rows
            .iter()
            .map(|row| self.cells(row, context))
            .filter(|cells| cells.iter().any(|cell| !cell.blocks.is_empty()))
            .collect();
        if !is_data(&rows) {
            return None;
        }
        mark_header(&mut rows[0]);
        Some(Block::Table(rows))
    }

    fn cells(&self, row: &NodeRef<'_>, context: &Context) -> Vec<Cell> {
        let span = |cell: &NodeRef<'_>, name: &str| {
            cell.attr(name)
                .and_then(|n| n.trim().parse().ok())
                .filter(|n| (2..=100).contains(n))
        };
        row.children_it(false)
            .filter(NodeRef::is_element)
            .map(|cell| {
                let mut inner = Collector::default();
                self.element(&cell, context, &mut inner);
                Cell {
                    header: cell.node_name().as_deref() == Some("th"),
                    colspan: span(&cell, "colspan"),
                    rowspan: span(&cell, "rowspan"),
                    blocks: inner.finish(),
                }
            })
            .collect()
    }
}

fn inner_context(node: &NodeRef<'_>, name: &str, look: &Look, outer: &Context) -> Context {
    let mut context = outer.clone();
    let format = &mut context.format;
    match name {
        "a" => {
            if let Some(href) = node.attr("href") {
                let href = href.trim();
                let inside = href.starts_with('#');
                format.link = (!href.is_empty() && !inside).then(|| Rc::from(href));
                // The number of a footnote.
                format.sup |= inside && is_number(&node.text());
            }
        }
        "b" | "strong" => format.bold = true,
        "i" | "em" | "cite" => format.italic = true,
        "s" | "strike" | "del" => format.strike = true,
        "code" | "kbd" | "samp" | "tt" => format.code = context.kind != Kind::Code,
        "sup" => format.sup = true,
        "sub" => format.sub = true,
        "h1" => context.kind = Kind::Heading(1),
        "h2" => context.kind = Kind::Heading(2),
        "h3" => context.kind = Kind::Heading(3),
        "h4" => context.kind = Kind::Heading(4),
        "h5" => context.kind = Kind::Heading(5),
        "h6" => context.kind = Kind::Heading(6),
        "figcaption" => context.kind = Kind::Caption,
        "pre" => {
            context.kind = Kind::Code;
            context.preserve = true;
        }
        "font" => {
            let sizes = [10.0, 13.0, 16.0, 18.0, 24.0, 32.0, 48.0];
            if let Some(size) = node
                .attr("size")
                .and_then(|n| n.trim().parse::<usize>().ok())
                .and_then(|n| sizes.get(n.wrapping_sub(1)))
            {
                context.size = *size;
            }
        }
        _ => {}
    }
    match look.size {
        Some(Size::Pixels(size)) => context.size = size,
        Some(Size::Times(times)) => context.size *= times,
        None => {}
    }
    context.format.bold = look.bold.unwrap_or(context.format.bold);
    context.format.italic = look.italic.unwrap_or(context.format.italic);
    context.format.strike |= look.strike == Some(true);
    context.preserve = look.preserve.unwrap_or(context.preserve);
    context.rtl = match node.attr("dir") {
        Some(dir) => dir.trim().eq_ignore_ascii_case("rtl"),
        None => look.rtl.unwrap_or(context.rtl),
    };
    context
}

// ---- images ----

/// Names of images that nobody is meant to see.
const COUNTERS: &[&str] = &[
    "open",
    "open.php",
    "open.aspx",
    "o.gif",
    "pixel",
    "pixel.gif",
    "pixel.png",
    "beacon",
    "beacon.gif",
    "spacer.gif",
    "spacer.png",
    "blank.gif",
    "transparent.gif",
    "transparent.png",
    "1x1",
    "1x1.gif",
    "1x1.png",
];

/// Whether the last part of the address, or the one before an id, is such a name.
fn is_counter(src: &str) -> bool {
    let path = src.split(['?', '#']).next().unwrap_or(src);
    let mut parts = path.trim_end_matches('/').rsplit('/');
    let last = parts.next().unwrap_or("");
    COUNTERS.contains(&last)
        || !last.contains('.') && parts.next().is_some_and(|part| COUNTERS.contains(&part))
}

fn image(node: &NodeRef<'_>, look: &Look, context: &Context, out: &mut Collector) {
    let alt = node.attr("alt").unwrap_or_default();
    let alt = alt.split_whitespace().collect::<Vec<_>>().join(" ");
    let attribute = |name: &str| node.attr(name).and_then(|value| pixels(value.trim()));
    let width = attribute("width").or(look.width);
    let height = attribute("height").or(look.height);
    let up_to = |size: Option<f32>, most: f32| size.is_some_and(|n| n <= most);

    // An emoji sent as a picture.
    if !alt.is_empty() && !alt.contains(char::is_alphanumeric) && alt.chars().count() <= 8 {
        if !alt.is_ascii() {
            out.text(&alt, context);
        }
        if up_to(width, ICON) || up_to(height, ICON) {
            return;
        }
    }
    if up_to(width, SPACER) || up_to(height, SPACER) {
        return;
    }
    if up_to(width, ICON) || up_to(height, ICON) && width.is_none() {
        if context.format.link.is_some() && !alt.to_lowercase().contains("avatar") {
            out.text(&format!(" {alt} "), context);
        }
        return;
    }
    let src = node.attr("src").unwrap_or_default();
    let src = src.trim();
    let src = if src.starts_with("//") {
        format!("https:{src}")
    } else {
        src.to_owned()
    };
    let lower = src.to_ascii_lowercase();
    // Smaller ones are gone by now, so a size that is given is one that shows.
    let sized = width.is_some() || height.is_some();
    if !(lower.starts_with("https://") || lower.starts_with("http://"))
        || !sized && is_counter(&lower)
    {
        return;
    }
    let whole = |size: Option<f32>| size.map(|n| n.round() as u32);
    out.piece(
        Piece::Image(
            Image {
                src,
                alt,
                width: whole(attribute("width")),
                height: whole(attribute("height")),
            },
            context.format.clone(),
        ),
        context,
    );
}

// ---- tables ----

fn only_para(blocks: &[Block]) -> Option<&Para> {
    match blocks {
        [Block::Para(para)] if !para.has_image() => Some(para),
        _ => None,
    }
}

fn is_bullet(text: &str) -> bool {
    let text = text.trim();
    let mut chars = text.chars();
    matches!(
        (chars.next(), chars.next()),
        (
            Some(
                '\u{2022}'
                    | '\u{b7}'
                    | '\u{25cf}'
                    | '\u{25e6}'
                    | '\u{25aa}'
                    | '\u{25a0}'
                    | '\u{2013}'
                    | '-'
                    | '*'
                    | '\u{2192}'
                    | '\u{203a}'
            ),
            None
        )
    )
}

fn is_number(text: &str) -> bool {
    let text = text.trim();
    let digits = text.trim_end_matches(['.', ')', ':']);
    digits.len() <= 2 && !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit())
}

/// Rows and columns of short text.
fn is_data(rows: &[Vec<Cell>]) -> bool {
    let filled = |row: &Vec<Cell>| row.iter().filter(|cell| !cell.blocks.is_empty()).count();
    if rows.iter().filter(|row| filled(row) >= 2).count() < 2 {
        return false;
    }
    let cells: Vec<&Cell> = rows
        .iter()
        .flatten()
        .filter(|cell| !cell.blocks.is_empty())
        .collect();
    let text = |cell: &Cell| only_para(&cell.blocks).map(Para::text);
    let short = cells
        .iter()
        .all(|cell| text(cell).is_some_and(|text| text.chars().count() <= MAX_CELL_CHARS));
    let marks = rows.iter().filter(|row| filled(row) >= 2).all(|row| {
        row.iter()
            .find_map(text)
            .is_some_and(|text| is_bullet(&text) || is_number(&text))
    });
    let links = cells
        .iter()
        .all(|cell| only_para(&cell.blocks).is_some_and(Para::is_only_links));
    short && !marks && !links
}

/// A first row in bold is a header, whatever its cells are called.
fn mark_header(row: &mut [Cell]) {
    let bold = row
        .iter()
        .all(|cell| cell.blocks.is_empty() || only_para(&cell.blocks).is_some_and(Para::is_bold));
    if !bold {
        return;
    }
    for cell in row {
        cell.header = true;
        if let Some(Block::Para(para)) = cell.blocks.first_mut() {
            para.unbold();
        }
    }
}

/// The cells of one row of a layout table, one under the other, unless they read as one line.
fn join_cells(cells: Vec<Vec<Block>>) -> Vec<Block> {
    let mut cells: Vec<Vec<Block>> = cells.into_iter().filter(|c| !c.is_empty()).collect();
    if cells.len() < 2 {
        return cells.pop().unwrap_or_default();
    }
    let mark = only_para(&cells[0]).map(Para::text).unwrap_or_default();
    if is_bullet(&mark) {
        return vec![Block::List {
            ordered: false,
            start: None,
            items: vec![cells.drain(1..).flatten().collect()],
            joins: true,
        }];
    }
    if is_number(&mark)
        && let Some(Block::Para(first)) = cells[1].first_mut()
    {
        first.pieces.insert(
            0,
            Piece::Text(format!("{} ", mark.trim()), Format::default()),
        );
        return cells.drain(1..).flatten().collect();
    }
    let lines: Vec<&Para> = cells.iter().filter_map(|c| only_para(c)).collect();
    let length = |para: &Para| para.text().chars().count();
    let is_line = lines.len() == cells.len()
        && lines
            .iter()
            .all(|para| para.kind == Kind::Text && length(para) <= 40)
        && lines.iter().map(|para| length(para)).sum::<usize>() <= 120;
    if !is_line {
        return cells.into_iter().flatten().collect();
    }
    let mut joined = lines[0].clone();
    for para in &lines[1..] {
        let apart = joined.text().ends_with(is_separator) || para.text().starts_with(is_separator);
        let between = if apart { " " } else { " \u{b7} " };
        joined
            .pieces
            .push(Piece::Text(between.to_owned(), Format::default()));
        joined.pieces.extend(para.pieces.iter().cloned());
    }
    vec![Block::Para(joined)]
}
