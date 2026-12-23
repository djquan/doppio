//! From lines to paragraphs, headings, lists, tables and code, as HTML and its text.

use std::collections::{HashMap, HashSet};

use hayro::kurbo::Rect;
use url::Url;

use super::glyphs::Held;
use super::layout::{Line, Piece, Run};
use super::{FigurePlace, LinePlace};
use crate::text::{escape, letters};

pub(super) struct PageLines {
    pub held: Held,
    pub columns: Vec<Vec<Line>>,
}

pub(super) struct Flow {
    pub html: String,
    pub text: String,
    /// For each page, where each of its lines is in `text` and on the page.
    pub places: Vec<Vec<LinePlace>>,
    /// The largest words at the start of the first page.
    pub headline: Option<String>,
}

/// What most of the text looks like.
struct Usual {
    size: f64,
    font: usize,
    mono: bool,
    bold: bool,
    /// From one baseline to the next, as a part of the size.
    leading: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Kind {
    Text,
    /// Smaller than the text, such as a footnote or a caption.
    Small,
    Bullet,
    /// Its size, in half points, or 0 for one that only looks different.
    Heading(u32),
    Code,
    Row,
    Figure(Rect),
}

struct Block<'p> {
    kind: Kind,
    lines: Vec<(usize, &'p Line)>,
    /// The right edge of the lines around it.
    right: f64,
}

const SENTENCE_ENDS: &[char] = &['.', '!', '?', ':', ';', '\u{2026}'];
const BULLETS: &[char] = &[
    '\u{2022}', '\u{25e6}', '\u{25aa}', '\u{25cf}', '\u{25cb}', '\u{25a0}', '\u{2023}', '\u{2043}',
    '\u{b7}',
];

pub(super) fn flow(
    mut pages: Vec<PageLines>,
    links: &[Url],
    title: Option<&str>,
    figure: &dyn Fn(&FigurePlace) -> String,
) -> Flow {
    drop_furniture(&mut pages);
    let Some(usual) = usual(&pages) else {
        return pictures_only(&pages);
    };
    let headline = headline(&pages, &usual);
    let mut blocks = blocks(&pages, &usual);
    let shown = title.or(headline.as_deref()).map(letters);
    if let Some(at) = blocks.iter().take(8).position(|block| {
        matches!(block.kind, Kind::Heading(size) if size > 0)
            && Some(letters(&said(block))) == shown
    }) {
        blocks.remove(at);
    }
    let words = Words::of(&pages);
    let mut out = Writer {
        html: String::new(),
        text: String::new(),
        at: 0,
        places: vec![Vec::new(); pages.len()],
        pages: &pages,
        links,
        words: &words,
        mono: usual.mono,
    };
    out.write(&blocks, &usual, figure);
    Flow {
        html: out.html,
        text: out.text,
        places: out.places,
        headline,
    }
}

fn pictures_only(pages: &[PageLines]) -> Flow {
    Flow {
        html: String::new(),
        text: String::new(),
        places: vec![Vec::new(); pages.len()],
        headline: None,
    }
}

fn said(block: &Block<'_>) -> String {
    let lines: Vec<String> = block.lines.iter().map(|(_, line)| line.text()).collect();
    lines.join(" ")
}

// ---- what repeats on every page ----

const MARGIN: f64 = 0.12;

/// Running heads and page numbers are not part of the text.
fn drop_furniture(pages: &mut [PageLines]) {
    let key = |line: &Line, height: f64| {
        let text: String = line
            .text()
            .chars()
            .map(|c| if c.is_ascii_digit() { '#' } else { c })
            .collect();
        (text, (line.y / height * 100.0).round() as i64)
    };
    let at_edge = |line: &Line, height: f64| {
        line.picture().is_none() && (line.y < height * MARGIN || line.y > height * (1.0 - MARGIN))
    };
    let mut seen = HashMap::<(String, i64), HashSet<usize>>::new();
    for (n, page) in pages.iter().enumerate() {
        let height = page.held.size().height;
        for line in page.columns.iter().flatten() {
            if at_edge(line, height) {
                let (text, y) = key(line, height);
                for near in y - 1..=y + 1 {
                    seen.entry((text.clone(), near)).or_default().insert(n);
                }
            }
        }
    }
    for page in pages.iter_mut() {
        let height = page.held.size().height;
        let edges = page
            .columns
            .iter()
            .flatten()
            .fold((f64::INFINITY, 0.0_f64), |e, line| {
                (e.0.min(line.y), e.1.max(line.y))
            });
        for column in &mut page.columns {
            column.retain(|line| {
                if !at_edge(line, height) {
                    return true;
                }
                let outermost = line.y <= edges.0 + 1.0 || line.y >= edges.1 - 1.0;
                let repeats = seen
                    .get(&key(line, height))
                    .is_some_and(|pages| pages.len() >= if outermost { 2 } else { 3 });
                !(repeats || (outermost && is_page_number(&line.text())))
            });
        }
        page.columns.retain(|column| !column.is_empty());
    }
}

fn is_page_number(text: &str) -> bool {
    let text =
        text.trim_matches(|c: char| c.is_whitespace() || matches!(c, '-' | '\u{2013}' | '|'));
    let text = text.to_lowercase();
    let text = text.strip_prefix("page ").unwrap_or(&text);
    let number = |part: &str| {
        !part.is_empty() && part.len() <= 5 && part.chars().all(|c| c.is_ascii_digit())
    };
    match text.split_once(" of ").or_else(|| text.split_once('/')) {
        Some((page, all)) => number(page.trim()) && number(all.trim()),
        None => {
            number(text)
                || (!text.is_empty()
                    && text.len() <= 6
                    && text.chars().all(|c| matches!(c, 'i' | 'v' | 'x' | 'l')))
        }
    }
}

// ---- what is usual ----

fn half_points(size: f64) -> u32 {
    (size * 2.0).round().clamp(0.0, 10_000.0) as u32
}

fn most<K: Ord + Copy + std::hash::Hash>(counts: HashMap<K, usize>) -> Option<K> {
    counts
        .into_iter()
        .max_by_key(|(key, count)| (*count, *key))
        .map(|(key, _)| key)
}

fn usual(pages: &[PageLines]) -> Option<Usual> {
    let mut sizes = HashMap::<u32, usize>::new();
    let mut fonts = HashMap::<usize, usize>::new();
    let (mut all, mut mono, mut bold) = (0usize, 0usize, 0usize);
    let lines = || pages.iter().flat_map(|page| &page.columns).flatten();
    for piece in lines().flat_map(|line| &line.pieces) {
        for run in &piece.runs {
            let chars = run.text.chars().count();
            *sizes.entry(half_points(piece.size)).or_default() += chars;
            all += chars;
            mono += if run.mono { chars } else { 0 };
            bold += if run.bold { chars } else { 0 };
        }
    }
    let size = f64::from(most(sizes)?) / 2.0;
    let is_usual = |line: &Line| (line.size - size).abs() < 0.4;
    for piece in lines()
        .filter(|line| is_usual(line))
        .flat_map(|line| &line.pieces)
    {
        *fonts.entry(piece.font).or_default() += piece.text().chars().count();
    }
    let mut leadings = HashMap::<u32, usize>::new();
    for column in pages.iter().flat_map(|page| &page.columns) {
        for pair in column.windows(2) {
            if pair.iter().all(is_usual) {
                let gap = (pair[1].y - pair[0].y) / size;
                if (0.9..2.6).contains(&gap) {
                    *leadings.entry((gap * 20.0).round() as u32).or_default() += 1;
                }
            }
        }
    }
    Some(Usual {
        size,
        font: most(fonts).unwrap_or(usize::MAX),
        mono: mono * 2 > all,
        bold: bold * 2 > all,
        leading: most(leadings).map_or(1.25, |gap| f64::from(gap) / 20.0),
    })
}

/// Chinese and Japanese are written without spaces, so there a line break stands for none.
fn has_space_between(above: &str, below: &str) -> bool {
    let is_cjk = |c| {
        matches!(c,
            '\u{2e80}'..='\u{312f}'
            | '\u{31a0}'..='\u{4dbf}'
            | '\u{4e00}'..='\u{9fff}'
            | '\u{f900}'..='\u{faff}'
            | '\u{ff00}'..='\u{ff9f}'
            | '\u{20000}'..='\u{3ffff}')
    };
    !(above.ends_with(is_cjk) && below.starts_with(is_cjk))
}

fn headline(pages: &[PageLines], usual: &Usual) -> Option<String> {
    let lines: Vec<&Line> = pages.first()?.columns.iter().flatten().take(40).collect();
    let largest = lines
        .iter()
        .filter(|line| line.text().chars().filter(|c| c.is_alphabetic()).count() >= 3)
        .map(|line| line.size)
        .fold(0.0, f64::max);
    if largest < usual.size * 1.12 {
        return None;
    }
    let same = |line: &&&Line| (line.size - largest).abs() < 0.6;
    let mut text = String::new();
    for line in lines
        .iter()
        .skip_while(|line| !same(line))
        .take_while(same)
        .take(5)
    {
        let line = line.text();
        if !text.is_empty() && has_space_between(&text, &line) {
            text.push(' ');
        }
        text.push_str(&line);
    }
    (text.chars().count() <= 300).then_some(text)
}

// ---- blocks ----

fn starts_item(text: &str) -> bool {
    text.starts_with(BULLETS)
        && text
            .chars()
            .nth(1)
            .is_none_or(|c| c == ' ' || c.is_alphanumeric())
}

/// A numbered item, reference or note, such as `3.`, `(a)`, `[12]`.
fn starts_numbered(text: &str) -> bool {
    let word = text.split(' ').next().unwrap_or("");
    if word.len() == text.len() || word.len() > 6 {
        return false;
    }
    let inner = word.trim_matches(|c| matches!(c, '[' | ']' | '(' | ')' | '.'));
    inner.len() < word.len()
        && !word.starts_with('.')
        && !inner.is_empty()
        && (inner.chars().all(|c| c.is_ascii_digit())
            || (inner.len() == 1
                && inner.chars().all(|c| c.is_ascii_alphabetic())
                && word.ends_with(')')))
}

fn kind_of(line: &Line, usual: &Usual, apart: bool, in_table: bool) -> Kind {
    if let Some(picture) = line.picture() {
        return Kind::Figure(picture);
    }
    let text = line.text();
    let chars = text.chars().count();
    let runs = || line.pieces.iter().flat_map(|piece| &piece.runs);
    let mostly = |test: fn(&Run) -> bool| {
        let such: usize = runs()
            .filter(|run| test(run))
            .map(|run| run.text.chars().count())
            .sum();
        such * 10 > chars * 9
    };
    if starts_item(&text) {
        return Kind::Bullet;
    }
    let drawing = text.chars().any(|c| ('\u{2500}'..='\u{257f}').contains(&c));
    let code = if usual.mono {
        !usual.bold && !apart && mostly(|run| run.bold)
    } else {
        mostly(|run| run.mono)
    };
    if drawing || code {
        return Kind::Code;
    }
    if in_table {
        return Kind::Row;
    }
    let letters = text.chars().any(char::is_alphabetic);
    if letters && chars <= 200 && line.size > usual.size * 1.12 {
        return Kind::Heading(half_points(line.size));
    }
    let distinct = (mostly(|run| run.bold) && !usual.bold)
        || line.pieces.iter().all(|piece| piece.font != usual.font) && !mostly(|run| run.italic);
    let opens = text
        .chars()
        .find(|c| c.is_alphanumeric())
        .is_some_and(|c| c.is_uppercase() || c.is_ascii_digit());
    if letters
        && apart
        && distinct
        && opens
        && line.size > usual.size * 0.97
        && (3..=100).contains(&chars)
        && !text.ends_with(['.', ',', ';', ':'])
    {
        return Kind::Heading(0);
    }
    if line.tallest < usual.size * 0.93 {
        return Kind::Small;
    }
    Kind::Text
}

/// Whether two lines follow each other without extra space between them.
fn close(above: &Line, below: &Line, usual: &Usual) -> bool {
    let size = above.size.max(below.size);
    below.y - above.y < size * (usual.leading * 1.28).max(1.3)
}

/// Whether there is more space above a line than between the lines of a paragraph.
fn stands_off(above: &Line, below: &Line, usual: &Usual) -> bool {
    below.y < above.y || below.y - above.y > usual.size * usual.leading * 1.2
}

fn blocks<'p>(pages: &'p [PageLines], usual: &Usual) -> Vec<Block<'p>> {
    let mut out: Vec<Block<'p>> = Vec::new();
    for (n, page) in pages.iter().enumerate() {
        for column in &page.columns {
            let rights = rights(column, usual);
            let in_tables = in_tables(column, usual);
            let mut fresh = true;
            for (i, line) in column.iter().enumerate() {
                let above = i.checked_sub(1).and_then(|i| column.get(i));
                let near_above = above.is_some_and(|above| close(above, line, usual));
                let near_below = column
                    .get(i + 1)
                    .is_some_and(|below| close(line, below, usual));
                let apart = above.is_none_or(|above| stands_off(above, line, usual));
                // A heading stands apart from what is above it, or it runs over two lines.
                let after_heading = near_above
                    && !fresh
                    && out
                        .last()
                        .is_some_and(|b| b.kind == Kind::Heading(0) && b.lines.len() < 2);
                let kind = kind_of(
                    line,
                    usual,
                    apart || after_heading || !near_below,
                    in_tables[i],
                );
                let joins = out
                    .last()
                    .is_some_and(|block| joins(block, line, kind, near_above && !fresh, usual));
                match out.last_mut().filter(|_| joins) {
                    Some(block) => {
                        block.right = block.right.max(rights[i]);
                        block.lines.push((n, line));
                    }
                    None => out.push(Block {
                        kind,
                        lines: vec![(n, line)],
                        right: rights[i],
                    }),
                }
                fresh = false;
            }
        }
    }
    mend(out)
}

/// The right edge that each line is set to: that of the lines around it without a gap.
fn rights(column: &[Line], usual: &Usual) -> Vec<f64> {
    let mut out = vec![0.0; column.len()];
    let mut from = 0;
    for i in 0..column.len() {
        let last = column
            .get(i + 1)
            .is_none_or(|below| !close(&column[i], below, usual));
        if last {
            let right = column[from..=i]
                .iter()
                .fold(0.0_f64, |right, line| right.max(line.x1));
            out[from..=i].fill(right);
            from = i + 1;
        }
    }
    out
}

/// Which lines of a column are rows of a table: three or more in a row that are split by wide gaps.
/// A line that goes on with a cell of the row above it belongs to that row.
fn in_tables(column: &[Line], usual: &Usual) -> Vec<bool> {
    let mut out = vec![false; column.len()];
    let mut from = 0;
    while from < column.len() {
        let left = column[from].x0 + usual.size * 2.0;
        let mut to = from;
        let mut rows = 0;
        for (i, line) in column.iter().enumerate().skip(from) {
            let near = i == from || close(&column[i - 1], line, usual) || line.pieces.len() > 1;
            if line.picture().is_some() || !near {
                break;
            }
            if line.pieces.len() > 1 {
                rows += 1;
                to = i + 1;
            } else if i == from || line.x0 < left {
                break;
            } else if close(&column[i - 1], line, usual) {
                to = i + 1;
            }
        }
        if rows >= 3 {
            out[from..to].fill(true);
        }
        from = to.max(from + 1);
    }
    out
}

fn joins(block: &Block<'_>, line: &Line, kind: Kind, near: bool, usual: &Usual) -> bool {
    let Some((_, above)) = block.lines.last() else {
        return false;
    };
    let text = line.text();
    let same_size = (above.tallest - line.tallest).abs() < line.tallest * 0.08;
    match (block.kind, kind) {
        (Kind::Code, Kind::Code) => near || line.y > above.y,
        (Kind::Row, Kind::Row) => line.y > above.y,
        (Kind::Heading(a), Kind::Heading(b)) => {
            a == b && near && block.lines.len() < 4 && !starts_numbered(&text)
        }
        (Kind::Bullet, Kind::Text | Kind::Small) => {
            let (_, first) = block.lines[0];
            near && same_size && line.x0 > first.x0 + usual.size * 0.3 && !starts_numbered(&text)
        }
        (Kind::Text, Kind::Text) | (Kind::Small, Kind::Small) => {
            near && same_size && !breaks(block, above, line, &text, usual)
        }
        _ => false,
    }
}

/// Whether a paragraph ends between two lines that are close to each other.
fn breaks(block: &Block<'_>, above: &Line, line: &Line, text: &str, usual: &Usual) -> bool {
    let em = usual.size;
    let above_text = above.text();
    let ended = above_text
        .trim_end_matches(['"', '\'', ')', '\u{201d}', '\u{2019}'])
        .ends_with(SENTENCE_ENDS);
    let left = block
        .lines
        .iter()
        .map(|(_, line)| line.x0)
        .fold(f64::INFINITY, f64::min);
    let indented = line.x0 > left + em * 0.8 && line.x0 > above.x0 + em * 0.5;
    if above.pieces.len() > 1 || line.pieces.len() > 1 {
        return true;
    }
    if indented && (ended || block.lines.len() > 1) {
        return true;
    }
    if starts_numbered(text) && (ended || starts_numbered(&said(block))) {
        return true;
    }
    // The next word had fit, so this line ends where the writer wanted.
    let word = line.pieces.first().map_or(0.0, |piece| piece.first_word);
    let had_room = above.x1 + word + em * 0.6 < block.right;
    had_room && (ended || above.x1 < block.right - em * 4.0)
}

/// Joins what a page or a column cut in two, and a large first letter with its word.
fn mend(blocks: Vec<Block<'_>>) -> Vec<Block<'_>> {
    let mut out: Vec<Block<'_>> = Vec::new();
    for mut block in blocks {
        if let Some(before) = out.last()
            && matches!(before.kind, Kind::Heading(size) if size > 0)
            && block.kind == Kind::Text
        {
            let letter = said(before);
            if letter.chars().count() == 1 && letter.chars().all(char::is_alphabetic) {
                let mut lines = out.pop().map(|b| b.lines).unwrap_or_default();
                lines.append(&mut block.lines);
                block.lines = lines;
            }
        }
        if block.kind == Kind::Text
            && let Some(open) = out
                .iter()
                .rposition(|b| !matches!(b.kind, Kind::Small | Kind::Figure(_)))
            && goes_on(&out[open], &block)
        {
            out[open].right = out[open].right.max(block.right);
            out[open].lines.append(&mut block.lines);
            continue;
        }
        out.push(block);
    }
    out
}

fn goes_on(before: &Block<'_>, after: &Block<'_>) -> bool {
    if !matches!(before.kind, Kind::Text | Kind::Bullet) {
        return false;
    }
    let (Some((page, last)), Some((next_page, first))) = (before.lines.last(), after.lines.first())
    else {
        return false;
    };
    let moved = page != next_page || first.y < last.y;
    let same_size = (last.tallest - first.tallest).abs() < first.tallest * 0.08;
    let whole = last.pieces.len() == 1 && first.pieces.len() == 1;
    let (above, below) = (last.text(), first.text());
    let open = !above
        .trim_end_matches(['"', '\'', ')', '\u{201d}', '\u{2019}'])
        .ends_with(SENTENCE_ENDS);
    let small = below
        .chars()
        .find(|c| !matches!(c, '(' | '"' | '\u{201c}'))
        .is_some_and(char::is_lowercase);
    let cut = above.ends_with(['-', '\u{ad}', ',']);
    let full = last.x1 > before.right - last.size * 3.0;
    moved && same_size && whole && open && (small || cut || (full && !starts_numbered(&below)))
}

// ---- words cut at the end of a line ----

struct Words {
    whole: HashSet<String>,
}

impl Words {
    fn of(pages: &[PageLines]) -> Self {
        let mut whole = HashSet::new();
        for line in pages.iter().flat_map(|page| &page.columns).flatten() {
            for word in line.text().split(' ') {
                let word = word.trim_matches(|c: char| !c.is_alphanumeric() && c != '-');
                if word.contains('-') && !word.ends_with('-') {
                    whole.insert(word.to_lowercase());
                }
            }
        }
        Self { whole }
    }

    /// How a line that ends with a hyphen goes on: with the hyphen kept or not.
    fn keeps_hyphen(&self, above: &str, below: &str) -> bool {
        let start = above.trim_end_matches('-').rsplit(' ').next().unwrap_or("");
        let end = below.split(' ').next().unwrap_or("");
        let edge = |c: char| !c.is_alphanumeric();
        let joined = format!(
            "{}-{}",
            start.trim_start_matches(edge),
            end.trim_end_matches(edge)
        );
        self.whole.contains(&joined.to_lowercase())
            || !end.chars().next().is_some_and(char::is_lowercase)
            || !start.chars().last().is_some_and(char::is_alphabetic)
    }
}

// ---- writing ----

struct Writer<'w> {
    html: String,
    text: String,
    /// The length of `text` in UTF-16 units.
    at: usize,
    places: Vec<Vec<LinePlace>>,
    pages: &'w [PageLines],
    links: &'w [Url],
    words: &'w Words,
    /// All of the text is in one kind of letters, so there is no code to tell from it.
    mono: bool,
}

impl Writer<'_> {
    fn write(
        &mut self,
        blocks: &[Block<'_>],
        usual: &Usual,
        figure: &dyn Fn(&FigurePlace) -> String,
    ) {
        let mut sizes: Vec<u32> = blocks
            .iter()
            .filter_map(|block| match block.kind {
                Kind::Heading(size) => Some(size),
                _ => None,
            })
            .collect();
        sizes.sort_unstable_by(|a, b| b.cmp(a));
        sizes.dedup();
        let mut in_list = false;
        for block in blocks {
            let bullet = block.kind == Kind::Bullet;
            if in_list != bullet {
                self.html
                    .push_str(if bullet { "<ul>\n" } else { "</ul>\n" });
                self.text_only("\n");
                in_list = bullet;
            }
            match block.kind {
                Kind::Text => self.wrapped("p", block),
                Kind::Small => {
                    self.html.push_str("<p><small>");
                    self.prose(block, false);
                    self.html.push_str("</small></p>");
                }
                Kind::Bullet => {
                    self.html.push_str("<li>");
                    self.prose(block, true);
                    self.html.push_str("</li>");
                }
                Kind::Heading(size) => {
                    let level = sizes.iter().position(|s| *s == size).unwrap_or(0).min(3) + 2;
                    self.wrapped(&format!("h{level}"), block);
                }
                Kind::Code => self.code(block, usual),
                Kind::Row => self.table(block),
                Kind::Figure(area) => {
                    if !self.figure(block.lines[0].0, area, figure) {
                        continue;
                    }
                }
            }
            self.html.push('\n');
            self.text_only("\n");
        }
        if in_list {
            self.html.push_str("</ul>\n");
            self.text_only("\n");
        }
    }

    fn text_only(&mut self, text: &str) {
        self.text.push_str(text);
        self.at += text.chars().map(char::len_utf16).sum::<usize>();
    }

    fn say(&mut self, text: &str) {
        self.html.push_str(&escape(text));
        self.text_only(text);
    }

    fn wrapped(&mut self, tag: &str, block: &Block<'_>) {
        self.html.push_str(&format!("<{tag}>"));
        self.prose(block, false);
        self.html.push_str(&format!("</{tag}>"));
    }

    fn prose(&mut self, block: &Block<'_>, bullet: bool) {
        let heading = matches!(block.kind, Kind::Heading(_));
        for (i, (page, line)) in block.lines.iter().enumerate() {
            let next = block.lines.get(i + 1);
            let below = next.map(|(_, line)| line.text());
            let said = line.text();
            let hyphen = below.as_deref().and_then(|below| {
                if said.ends_with('\u{ad}') {
                    return Some('\u{ad}');
                }
                let cut = said.ends_with('-') && !said.ends_with(" -");
                (cut && !self.words.keeps_hyphen(&said, below)).then_some('-')
            });
            let glued = said.ends_with('-') && !said.ends_with(" -");
            // A large first letter belongs to the word after it.
            let initial = i == 0
                && said.chars().count() == 1
                && next.is_some_and(|(_, line)| line.size < block.lines[0].1.size * 0.7);
            let start = self.at;
            let last = line.pieces.len().saturating_sub(1);
            for (n, piece) in line.pieces.iter().enumerate() {
                if n > 0 {
                    self.say(" ");
                }
                let from = if bullet && i == 0 && n == 0 { 1 } else { 0 };
                let cut = hyphen.filter(|_| n == last);
                self.runs(piece, from, cut, heading);
            }
            self.place(*page, start, Spot::from(*line));
            let spaced = below.is_some_and(|below| has_space_between(&said, &below));
            if spaced && hyphen.is_none() && !glued && !initial {
                self.say(" ");
            }
        }
    }

    /// Writes the words of a piece without its first `skip` letters and a hyphen at its end.
    fn runs(&mut self, piece: &Piece, skip: usize, hyphen: Option<char>, plain: bool) {
        let last = piece.runs.len().saturating_sub(1);
        let mut skip = skip;
        let mut opening = skip > 0;
        for (n, run) in piece.runs.iter().enumerate() {
            let mut text = run.text.as_str();
            if opening {
                let mut chars = text.chars();
                skip -= chars.by_ref().take(skip).count();
                text = chars.as_str().trim_start();
                opening = text.is_empty();
            }
            if n == last
                && let Some(hyphen) = hyphen
            {
                text = text.strip_suffix(hyphen).unwrap_or(text);
            }
            let text = text.replace('\u{ad}', "");
            if text.is_empty() {
                continue;
            }
            let link = run.link.and_then(|link| self.links.get(link));
            if let Some(link) = link {
                let href = escape(link.as_str());
                self.html.push_str(&format!("<a href=\"{href}\">"));
            }
            let tags: Vec<&str> = [
                (run.bold && !plain, "b"),
                (run.italic, "i"),
                (run.mono && !plain && !self.mono, "code"),
                (run.raised, "sup"),
            ]
            .into_iter()
            .filter_map(|(on, tag)| on.then_some(tag))
            .collect();
            for tag in &tags {
                self.html.push_str(&format!("<{tag}>"));
            }
            let words = text.trim_end();
            self.say(words);
            for tag in tags.iter().rev() {
                self.html.push_str(&format!("</{tag}>"));
            }
            if link.is_some() {
                self.html.push_str("</a>");
            }
            self.say(&text[words.len()..]);
        }
    }

    fn code(&mut self, block: &Block<'_>, usual: &Usual) {
        let left = block
            .lines
            .iter()
            .map(|(_, line)| line.x0)
            .fold(f64::INFINITY, f64::min);
        self.html.push_str("<pre><code>");
        let mut above: Option<&Line> = None;
        for (page, line) in &block.lines {
            if let Some(above) = above {
                self.say("\n");
                if line.y > above.y && !close(above, line, usual) {
                    self.say("\n");
                }
            }
            above = Some(line);
            let start = self.at;
            let mut column = 0;
            for piece in &line.pieces {
                let text = piece.text();
                let wide = (piece.x1 - piece.x0) / text.chars().count().max(1) as f64;
                let wanted = ((piece.x0 - left) / wide.max(1.0))
                    .round()
                    .clamp(0.0, 200.0) as usize;
                let pad = wanted.saturating_sub(column).max(usize::from(column > 0));
                self.say(&" ".repeat(pad));
                self.say(&text);
                column += pad + text.chars().count();
            }
            self.place(*page, start, Spot::from(*line));
        }
        self.html.push_str("</code></pre>");
    }

    fn table(&mut self, block: &Block<'_>) {
        // Cells of a column overlap, whether they are set to the left, the right or the middle.
        let mut columns: Vec<(f64, f64)> = Vec::new();
        for piece in block.lines.iter().flat_map(|(_, line)| &line.pieces) {
            let mut wide = (piece.x0, piece.x1);
            columns.retain(|column| {
                let meets = column.0 < wide.1 && column.1 > wide.0;
                if meets {
                    wide = (wide.0.min(column.0), wide.1.max(column.1));
                }
                !meets
            });
            columns.push(wide);
        }
        columns.sort_by(|a, b| a.0.total_cmp(&b.0));
        let within =
            |piece: &Piece, column: &(f64, f64)| piece.x0 >= column.0 && piece.x1 <= column.1;
        let mut rows: Vec<Vec<(usize, &Line)>> = Vec::new();
        for (page, line) in &block.lines {
            let first = |column| {
                line.pieces
                    .first()
                    .is_some_and(|piece| within(piece, column))
            };
            // Beside one cell that goes on, others start a row of their own.
            let small = |piece: &Piece| piece.text().starts_with(char::is_lowercase);
            let goes_on = columns.first().is_some_and(|column| !first(column))
                && (line.pieces.len() == 1 || line.pieces.iter().all(small))
                && rows
                    .last()
                    .and_then(|row| row.last())
                    .is_some_and(|(_, above)| above.pieces.len() > line.pieces.len());
            match rows.last_mut().filter(|_| goes_on) {
                Some(row) => row.push((*page, line)),
                None => rows.push(vec![(*page, line)]),
            }
        }
        self.html.push_str("<table><tbody>");
        for row in rows {
            self.html.push_str("<tr>");
            for column in &columns {
                self.html.push_str("<td>");
                for (page, line) in &row {
                    for piece in line.pieces.iter().filter(|piece| within(piece, column)) {
                        let start = self.at;
                        self.runs(piece, 0, None, false);
                        self.place(*page, start, Spot::from(piece));
                        self.say(" ");
                    }
                }
                self.html.push_str("</td>");
            }
            self.html.push_str("</tr>");
        }
        self.html.push_str("</tbody></table>");
    }

    /// Shows a picture of the page there. A scan of the whole page or a small mark is not a figure.
    fn figure(&mut self, page: usize, area: Rect, show: &dyn Fn(&FigurePlace) -> String) -> bool {
        let Some(on) = self.pages.get(page) else {
            return false;
        };
        let part = area.area() / on.held.size().area();
        if !(0.02..0.8).contains(&part) || area.width() < 40.0 || area.height() < 40.0 {
            return false;
        }
        let shown = on.held.show(area);
        let place = FigurePlace {
            page: page + 1,
            x: shown.x0 / on.held.width,
            y: shown.y0 / on.held.height,
            width: shown.width() / on.held.width,
            height: shown.height() / on.held.height,
        };
        let src = escape(&show(&place));
        let (width, height) = (shown.width().round(), shown.height().round());
        self.html.push_str(&format!(
            "<figure><img src=\"{src}\" alt=\"\" width=\"{width}\" height=\"{height}\"></figure>"
        ));
        true
    }

    fn place(&mut self, page: usize, start: usize, spot: Spot) {
        let (Some(on), Some(places)) = (self.pages.get(page), self.places.get_mut(page)) else {
            return;
        };
        if self.at > start {
            let top = spot.y - spot.size * 0.8;
            let shown = on
                .held
                .show(Rect::new(spot.x0, top, spot.x1, top + spot.size * 1.05));
            places.push(LinePlace {
                start,
                end: self.at,
                x: part_of(shown.x0, on.held.width),
                y: part_of(shown.y0, on.held.height),
                width: part_of(shown.width(), on.held.width),
                height: part_of(shown.height(), on.held.height),
            });
        }
    }
}

/// Where some words stand on a page.
struct Spot {
    x0: f64,
    x1: f64,
    y: f64,
    size: f64,
}

impl From<&Line> for Spot {
    fn from(line: &Line) -> Self {
        Self {
            x0: line.x0,
            x1: line.x1,
            y: line.y,
            size: line.tallest,
        }
    }
}

impl From<&Piece> for Spot {
    fn from(piece: &Piece) -> Self {
        Self {
            x0: piece.x0,
            x1: piece.x1,
            y: piece.y,
            size: piece.tallest,
        }
    }
}

/// To a ten-thousandth, less than what one can see, because a long file has very many of these.
fn part_of(length: f64, whole: f64) -> f64 {
    (length / whole * 10_000.0).round() / 10_000.0
}
