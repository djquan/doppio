//! PDF files: their text as an article, and their pages as pictures.
//!
//! A PDF says where each letter stands and nothing about words, lines or paragraphs. `glyphs`
//! collects the letters, `layout` finds lines and columns, and `flow` makes paragraphs of them.

mod flow;
mod glyphs;
mod layout;

use hayro::hayro_interpret::{InterpreterCache, InterpreterSettings};
use hayro::hayro_syntax::object::DateTime;
use hayro::hayro_syntax::{LoadPdfError, Pdf};
use hayro::kurbo::Affine;
use hayro::vello_cpu::color::palette::css::WHITE;
use hayro::vello_cpu::{Pixmap, RasterizerSettings, RenderContext, Resources, TargetInit};
use hayro::{RenderCache, RenderSettings, render_into};
use serde::{Deserialize, Serialize};

use crate::article::{self, Body};

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum PdfError {
    #[error("this PDF is protected with a password")]
    Protected,
    #[error("this file is not a PDF that Doppio can read")]
    Unreadable,
}

/// Where a line of the text is on its page. Places are parts of the page's width and height.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LinePlace {
    /// In UTF-16 units of the text.
    pub start: usize,
    pub end: usize,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// A picture on a page, as parts of the page's width and height.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct FigurePlace {
    /// From 1.
    pub page: usize,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Page {
    /// In points.
    pub width: f64,
    pub height: f64,
    pub lines: Vec<LinePlace>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PdfText {
    pub title: Option<String>,
    pub author: Option<String>,
    pub published_at: Option<i64>,
    pub excerpt: String,
    /// Without text when the pages are only pictures, as in a scan.
    pub body: Body,
    pub pages: Vec<Page>,
}

const MAX_PAGES: usize = 5_000;

fn open(bytes: &[u8]) -> Result<Pdf, PdfError> {
    let pdf = Pdf::new(bytes.to_vec()).map_err(|err| match err {
        LoadPdfError::Decryption(_) => PdfError::Protected,
        LoadPdfError::Invalid => PdfError::Unreadable,
    })?;
    if pdf.pages().is_empty() {
        return Err(PdfError::Unreadable);
    }
    Ok(pdf)
}

/// The text of a PDF. `figure` gives the address of a picture on a page.
pub fn read(bytes: &[u8], figure: &dyn Fn(&FigurePlace) -> String) -> Result<PdfText, PdfError> {
    let pdf = open(bytes)?;
    let cache = InterpreterCache::new();
    let mut fonts = glyphs::Fonts::default();
    let mut links = Vec::new();
    let mut pages = Vec::new();
    for page in pdf.pages().iter().take(MAX_PAGES) {
        let drawn = glyphs::collect(page, &cache, &mut fonts, &mut links);
        pages.push(flow::PageLines {
            held: drawn.held,
            columns: layout::columns(drawn.letters, &drawn.pictures, &fonts),
        });
    }
    let sizes: Vec<(f64, f64)> = pages
        .iter()
        .map(|page| (page.held.width, page.held.height))
        .collect();
    let data = pdf.metadata();
    let named = data.title.as_deref().and_then(title_of);
    let flow = flow::flow(pages, &links, named.as_deref(), figure);

    let body = article::sanitize_own(&flow.html);
    // The places hold only for the very text they were measured in.
    let places = if body.text == flow.text {
        flow.places
    } else {
        vec![Vec::new(); sizes.len()]
    };
    Ok(PdfText {
        title: named.or(flow.headline),
        author: data
            .author
            .as_deref()
            .map(decode)
            .and_then(|author| article::non_empty(Some(author), article::MAX_AUTHOR_CHARS)),
        published_at: data.creation_date.and_then(millis),
        excerpt: article::excerpt_of(&body),
        body,
        pages: sizes
            .into_iter()
            .zip(places)
            .map(|((width, height), lines)| Page {
                width,
                height,
                lines,
            })
            .collect(),
    })
}

/// PDF strings are UTF-16 or UTF-8 with a mark, or else close to Latin-1.
fn decode(bytes: &[u8]) -> String {
    if let Some(rest) = bytes.strip_prefix(&[0xfe, 0xff]) {
        let units: Vec<u16> = rest
            .as_chunks::<2>()
            .0
            .iter()
            .map(|pair| u16::from_be_bytes(*pair))
            .collect();
        return String::from_utf16_lossy(&units);
    }
    if let Some(rest) = bytes.strip_prefix(&[0xef, 0xbb, 0xbf]) {
        return String::from_utf8_lossy(rest).into_owned();
    }
    bytes.iter().copied().map(char::from).collect()
}

/// Programs put the name of their own file there, or nothing worth showing.
fn title_of(bytes: &[u8]) -> Option<String> {
    let title = article::non_empty(Some(decode(bytes)), article::MAX_TITLE_CHARS)?;
    let lower = title.to_lowercase();
    let file = lower.rsplit_once('.').is_some_and(|(_, end)| {
        (2..=5).contains(&end.len())
            && end.chars().all(|c| c.is_ascii_alphanumeric())
            && !title.contains(' ')
    });
    let junk = lower.starts_with("microsoft ") || lower.starts_with("untitled");
    let letters = title.chars().filter(|c| c.is_alphabetic()).count();
    (!file && !junk && letters >= 3).then_some(title)
}

fn millis(date: DateTime) -> Option<i64> {
    let text = format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}",
        date.year, date.month, date.day, date.hour, date.minute, date.second
    );
    article::parse_time(&text)
}

/// The most pixels a drawn page may have.
const MAX_PIXELS: f64 = 12_000_000.0;

/// A page, or a part of one, as a PNG that is `pixels` wide.
pub fn draw(bytes: &[u8], place: &FigurePlace, pixels: u16) -> Option<Vec<u8>> {
    let pdf = open(bytes).ok()?;
    let page = pdf.pages().get(place.page.checked_sub(1)?)?;
    let (width, height) = page.render_dimensions();
    let (width, height) = (f64::from(width), f64::from(height));
    let (part_width, part_height) = (place.width * width, place.height * height);
    let mut scale = f64::from(pixels) / part_width;
    let area = part_width * part_height * scale * scale;
    if area > MAX_PIXELS {
        scale *= (MAX_PIXELS / area).sqrt();
    }
    let side = |length: f64| {
        let length = (length * scale).round();
        (1.0..=f64::from(u16::MAX))
            .contains(&length)
            .then_some(length as u16)
    };
    let mut canvas = RenderContext::new(side(part_width)?, side(part_height)?);
    let transform = Affine::translate((-place.x * width * scale, -place.y * height * scale))
        * Affine::scale(scale)
        * affine(page.initial_transform(true));
    render_into(
        page,
        &RenderCache::new(),
        &InterpreterSettings::default(),
        &RenderSettings::default(),
        &mut canvas,
        transform,
    );
    canvas.flush();
    let mut pixmap = Pixmap::new(canvas.width(), canvas.height());
    canvas.render_with(
        &mut pixmap,
        &mut Resources::default(),
        RasterizerSettings {
            target_init: TargetInit::Clear(WHITE),
            ..RasterizerSettings::default()
        },
    );
    pixmap.into_png().ok()
}

fn affine(transform: hayro::hayro_syntax::transform::Transform) -> Affine {
    use hayro::hayro_interpret::TransformExt;
    transform.to_kurbo()
}
