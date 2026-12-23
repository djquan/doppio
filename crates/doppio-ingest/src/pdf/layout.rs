//! From letters to lines, in the order a person reads them.

use std::borrow::Borrow;

use hayro::kurbo::Rect;
use icu_normalizer::ComposingNormalizerBorrowed;

use super::glyphs::{Fonts, Letter};

/// Letters that look the same and follow each other.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Run {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub mono: bool,
    pub raised: bool,
    pub link: Option<usize>,
}

/// A stretch of text on one baseline without a wide gap.
#[derive(Debug, Clone)]
pub(super) struct Piece {
    pub runs: Vec<Run>,
    pub x0: f64,
    pub x1: f64,
    pub y: f64,
    pub size: f64,
    /// The size of its largest letters.
    pub tallest: f64,
    /// The font of most of it.
    pub font: usize,
    /// How wide its first word is, to tell whether it had fit on the line above.
    pub first_word: f64,
    /// A picture on the page, which has no text.
    pub picture: Option<Rect>,
}

impl Piece {
    pub fn text(&self) -> String {
        self.runs.iter().map(|run| run.text.as_str()).collect()
    }

    fn chars(&self) -> usize {
        self.runs.iter().map(|run| run.text.chars().count()).sum()
    }

    fn top(&self) -> f64 {
        self.picture.map_or(self.y - self.size * 0.8, |p| p.y0)
    }

    fn bottom(&self) -> f64 {
        self.picture.map_or(self.y + self.size * 0.2, |p| p.y1)
    }
}

/// What stands on one baseline in one column. A row of a table has several pieces.
#[derive(Debug, Clone)]
pub(super) struct Line {
    pub pieces: Vec<Piece>,
    pub x0: f64,
    pub x1: f64,
    pub y: f64,
    pub size: f64,
    /// The size of its largest letters.
    pub tallest: f64,
}

impl Line {
    fn of(pieces: Vec<Piece>) -> Self {
        let widest = |f: fn(f64, f64) -> f64, from: f64, of: fn(&Piece) -> f64| {
            pieces.iter().map(of).fold(from, f)
        };
        let main = pieces
            .iter()
            .max_by_key(|piece| piece.chars())
            .map_or((0.0, 0.0), |piece| (piece.y, piece.size));
        Self {
            x0: widest(f64::min, f64::INFINITY, |p| p.x0),
            x1: widest(f64::max, f64::NEG_INFINITY, |p| p.x1),
            y: main.0,
            size: main.1,
            tallest: widest(f64::max, 0.0, |p| p.tallest),
            pieces,
        }
    }

    pub fn text(&self) -> String {
        let pieces: Vec<String> = self.pieces.iter().map(Piece::text).collect();
        pieces.join(" ")
    }

    pub fn picture(&self) -> Option<Rect> {
        self.pieces.first().and_then(|piece| piece.picture)
    }
}

/// The columns of a page in reading order, each with its lines from top to bottom.
pub(super) fn columns(letters: Vec<Letter>, pictures: &[Rect], fonts: &Fonts) -> Vec<Vec<Line>> {
    let mut pieces = pieces(letters, fonts);
    pieces.extend(pictures.iter().map(|picture| Piece {
        runs: Vec::new(),
        x0: picture.x0,
        x1: picture.x1,
        y: picture.y1,
        size: 0.0,
        tallest: 0.0,
        font: usize::MAX,
        first_word: 0.0,
        picture: Some(*picture),
    }));
    pieces.sort_by(|a, b| a.top().total_cmp(&b.top()));
    let mut out = Vec::new();
    read(pieces, &mut out, 0);
    out
}

/// Letters of one size that follow each other on one baseline, as the file drew them.
struct Stroke {
    letters: Vec<Letter>,
    x0: f64,
    x1: f64,
    y: f64,
    size: f64,
}

fn strokes(letters: Vec<Letter>) -> Vec<Stroke> {
    let mut out: Vec<Stroke> = Vec::new();
    for letter in letters {
        let follows = out.last().is_some_and(|stroke| {
            let size = stroke.size;
            (letter.y - stroke.y).abs() < size * 0.05
                && (letter.size - size).abs() < size * 0.05
                && letter.x0 > stroke.x1 - size * 0.5
                && letter.x0 < stroke.x1 + size * 0.9
        });
        match out.last_mut().filter(|_| follows) {
            Some(stroke) => {
                stroke.x1 = stroke.x1.max(letter.x1);
                stroke.letters.push(letter);
            }
            None => out.push(Stroke {
                x0: letter.x0,
                x1: letter.x1,
                y: letter.y,
                size: letter.size,
                letters: vec![letter],
            }),
        }
    }
    out.retain(|stroke| stroke.letters.iter().any(|l| !l.text.trim().is_empty()));
    out.truncate(MAX_STROKES);
    out
}

/// Every stroke is compared with every row. A full page has a few thousand.
const MAX_STROKES: usize = 20_000;

struct Row {
    y: f64,
    size: f64,
    strokes: Vec<Stroke>,
}

fn pieces(letters: Vec<Letter>, fonts: &Fonts) -> Vec<Piece> {
    let mut strokes = strokes(letters);
    strokes.sort_by(|a, b| b.size.total_cmp(&a.size).then(a.y.total_cmp(&b.y)));
    let mut rows: Vec<Row> = Vec::new();
    for stroke in strokes {
        let near = |row: &Row| {
            let off = (stroke.y - row.y).abs();
            if stroke.size > row.size * 0.85 {
                return off < row.size * 0.2;
            }
            let beside = |other: &Stroke| {
                stroke.x0 < other.x1 + row.size * 0.4 && stroke.x1 > other.x0 - row.size * 0.4
            };
            off < row.size * 0.6 && row.strokes.iter().any(beside)
        };
        match rows
            .iter_mut()
            .filter(|row| near(row))
            .min_by(|a, b| (stroke.y - a.y).abs().total_cmp(&(stroke.y - b.y).abs()))
        {
            Some(row) => row.strokes.push(stroke),
            None => rows.push(Row {
                y: stroke.y,
                size: stroke.size,
                strokes: vec![stroke],
            }),
        }
    }
    let mut out = Vec::new();
    for mut row in rows {
        row.strokes.sort_by(|a, b| a.x0.total_cmp(&b.x0));
        let mut group: Vec<Stroke> = Vec::new();
        let mut end = f64::NEG_INFINITY;
        for stroke in row.strokes {
            if !group.is_empty() && stroke.x0 - end > row.size.min(stroke.size * 1.4) * 0.9 {
                out.extend(piece(std::mem::take(&mut group), fonts));
                end = f64::NEG_INFINITY;
            }
            end = end.max(stroke.x1);
            group.push(stroke);
        }
        out.extend(piece(group, fonts));
    }
    out
}

/// Ligatures and the other shapes of a letter as that letter, so that a search finds the word, and
/// nothing a person cannot see.
fn plain(text: &str) -> String {
    let shapes = ComposingNormalizerBorrowed::new_nfkc();
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '\u{2e80}'..='\u{2fdf}' | '\u{fb00}'..='\u{fdff}' | '\u{fe70}'..='\u{fefc}' => {
                out.extend(shapes.normalize_iter(std::iter::once(c)));
            }
            // What Word uses for a bullet.
            '\u{f0b7}' | '\u{f0a7}' => out.push('\u{2022}'),
            c if c.is_whitespace() => out.push(' '),
            c if c.is_control() || c == '\u{fffd}' || ('\u{e000}'..='\u{f8ff}').contains(&c) => {}
            '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}' | '\u{feff}' => {}
            c => out.push(c),
        }
    }
    out
}

/// How far letters stand apart in a word. Spaced-out headings have wide gaps everywhere.
fn usual_gap(letters: &[&Letter]) -> f64 {
    let mut gaps: Vec<f64> = letters
        .windows(2)
        .filter(|pair| pair.iter().all(|l| !l.text.trim().is_empty()))
        .map(|pair| (pair[1].x0 - pair[0].x1) / pair[0].size)
        .collect();
    if gaps.len() < 4 {
        return 0.0;
    }
    gaps.sort_by(f64::total_cmp);
    gaps[gaps.len() / 2].clamp(0.0, 0.6)
}

fn piece(strokes: Vec<Stroke>, fonts: &Fonts) -> Option<Piece> {
    let main = strokes
        .iter()
        .max_by(|a, b| (a.x1 - a.x0).total_cmp(&(b.x1 - b.x0)))?;
    let (y, size) = (main.y, main.size);
    let tallest = strokes
        .iter()
        .fold(0.0_f64, |most, stroke| most.max(stroke.size));
    let letters: Vec<&Letter> = strokes.iter().flat_map(|stroke| &stroke.letters).collect();
    let space = usual_gap(&letters) + 0.17;

    let mut runs: Vec<Run> = Vec::new();
    let mut counts = std::collections::HashMap::<usize, usize>::new();
    let mut last: Option<&Letter> = None;
    let mut first_word: Option<f64> = None;
    let mut start = f64::INFINITY;
    let mut end = f64::NEG_INFINITY;
    let mut blank = false;
    for letter in letters {
        let text = plain(&letter.text);
        if text.is_empty() {
            continue;
        }
        // Drawn twice, a little apart, to look bold.
        if last.is_some_and(|l| l.text == letter.text && (letter.x0 - l.x0).abs() < size * 0.08) {
            continue;
        }
        if text.trim().is_empty() {
            blank = true;
            continue;
        }
        // A space without room is where a word may be cut, not where it ends.
        let least = if blank { 0.03 } else { space };
        let gap = last.is_some_and(|l| letter.x0 - l.x1 > least * letter.size.min(l.size));
        last = Some(letter);
        blank = false;
        if gap && let Some(run) = runs.last_mut() {
            first_word.get_or_insert(end - start);
            run.text.push(' ');
        }
        start = start.min(letter.x0);
        end = end.max(letter.x1);
        *counts.entry(letter.font).or_default() += 1;
        let face = fonts.faces.get(letter.font).copied().unwrap_or_default();
        let raised = letter.size < size * 0.85 && letter.y < y - size * 0.15;
        let style = |run: &Run| {
            run.bold == face.bold
                && run.italic == face.italic
                && run.mono == face.mono
                && run.raised == raised
                && run.link == letter.link
        };
        match runs.last_mut().filter(|run| style(run)) {
            Some(run) => run.text.push_str(&text),
            None => runs.push(Run {
                text,
                bold: face.bold,
                italic: face.italic,
                mono: face.mono,
                raised,
                link: letter.link,
            }),
        }
    }
    let font = counts
        .into_iter()
        .max_by_key(|(font, count)| (*count, usize::MAX - font))
        .map(|(font, _)| font)?;
    (!runs.is_empty()).then(|| Piece {
        runs,
        x0: start,
        x1: end,
        y,
        size,
        tallest,
        font,
        first_word: first_word.unwrap_or(end - start),
        picture: None,
    })
}

const MAX_NESTING: usize = 6;
/// Fewer lines side by side than this are not columns of text.
const COLUMN_LINES: usize = 4;
/// The usual line of a column of text is at least this long. Shorter ones are a table.
const COLUMN_CHARS: usize = 18;

/// Splits at the space between columns, as often as there is one. What reaches across it, such as
/// a title, comes between what is above and below it.
fn read(pieces: Vec<Piece>, out: &mut Vec<Vec<Line>>, depth: usize) {
    let gutter = (depth < MAX_NESTING).then(|| gutter(&pieces)).flatten();
    let Some(gutter) = gutter else {
        if !pieces.is_empty() {
            out.push(lines(pieces));
        }
        return;
    };
    let mut across = Vec::new();
    for band in bands(pieces, gutter) {
        if beside(&band) < 2 {
            across.extend(band.left);
            across.extend(band.right);
            across.extend(band.across);
            continue;
        }
        read(std::mem::take(&mut across), out, depth + 1);
        read(band.left, out, depth + 1);
        read(band.right, out, depth + 1);
        across.extend(band.across);
    }
    read(across, out, depth + 1);
}

/// What stands on both sides of a gutter, and the piece below it that reaches across.
struct Band<P> {
    left: Vec<P>,
    right: Vec<P>,
    across: Option<P>,
}

fn bands<P: Borrow<Piece>>(pieces: impl IntoIterator<Item = P>, at: f64) -> Vec<Band<P>> {
    let empty = || Band {
        left: Vec::new(),
        right: Vec::new(),
        across: None,
    };
    let mut out = vec![empty()];
    for piece in pieces {
        if let Some(band) = out.last_mut() {
            let (x0, x1) = (piece.borrow().x0, piece.borrow().x1);
            if x1 <= at {
                band.left.push(piece);
            } else if x0 >= at {
                band.right.push(piece);
            } else {
                band.across = Some(piece);
                out.push(empty());
            }
        }
    }
    out
}

/// How many lines of the shorter side stand beside the other side.
fn beside<P: Borrow<Piece>>(band: &Band<P>) -> usize {
    let span = |side: &[P]| {
        side.iter()
            .map(Borrow::borrow)
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(top, bottom), p| {
                (top.min(p.top()), bottom.max(p.bottom()))
            })
    };
    let (left, right) = (span(&band.left), span(&band.right));
    let (top, bottom) = (left.0.max(right.0), left.1.min(right.1));
    let count = |side: &[P]| {
        side.iter()
            .map(Borrow::borrow)
            .filter(|p| p.bottom() > top && p.top() < bottom)
            .count()
    };
    count(&band.left).min(count(&band.right))
}

/// Where the space between two columns of text is, if the pieces are in columns.
fn gutter(pieces: &[Piece]) -> Option<f64> {
    let text: Vec<&Piece> = pieces.iter().filter(|p| p.picture.is_none()).collect();
    if text.len() < COLUMN_LINES * 2 {
        return None;
    }
    let mut ends: Vec<f64> = text.iter().map(|piece| piece.x1).collect();
    ends.sort_by(f64::total_cmp);
    ends.dedup_by(|a, b| (*a - *b).abs() < 1.0);
    // A column ends where its longest lines do.
    ends.iter()
        .map(|end| end + 0.6)
        .filter_map(|at| columns_at(&text, at).map(|lines| (at, lines)))
        .max_by(|(a, n), (b, m)| n.cmp(m).then(b.total_cmp(a)))
        .map(|(at, _)| at)
}

/// How many lines of text stand side by side if `at` is between columns, or `None` if it is not.
fn columns_at(pieces: &[&Piece], at: f64) -> Option<usize> {
    let mut lines = 0;
    let (mut left, mut right) = (Vec::new(), Vec::new());
    for band in bands(pieces.iter().copied(), at) {
        let count = beside(&band);
        if count >= 2 {
            lines += count;
            left.extend(band.left.iter().map(|p| p.chars()));
            right.extend(band.right.iter().map(|p| p.chars()));
        }
    }
    let usual = |chars: &mut Vec<usize>| {
        chars.sort_unstable();
        chars.get(chars.len() / 2).copied().unwrap_or(0)
    };
    (lines >= COLUMN_LINES && usual(&mut left).min(usual(&mut right)) >= COLUMN_CHARS)
        .then_some(lines)
}

fn lines(mut pieces: Vec<Piece>) -> Vec<Line> {
    pieces.sort_by(|a, b| a.y.total_cmp(&b.y));
    let mut rows: Vec<Vec<Piece>> = Vec::new();
    for piece in pieces {
        let same = rows
            .last()
            .and_then(|row| row.first())
            .is_some_and(|first| {
                piece.picture.is_none()
                    && first.picture.is_none()
                    && (piece.y - first.y).abs() < first.size.max(piece.size) * 0.3
            });
        match rows.last_mut().filter(|_| same) {
            Some(row) => row.push(piece),
            None => rows.push(vec![piece]),
        }
    }
    rows.into_iter()
        .map(|mut row| {
            row.sort_by(|a, b| a.x0.total_cmp(&b.x0));
            Line::of(row)
        })
        .collect()
}
