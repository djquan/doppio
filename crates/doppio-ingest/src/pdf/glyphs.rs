//! What a page draws: letters with their places, pictures, and links.

use std::collections::{HashMap, HashSet};

use hayro::hayro_interpret::font::{Glyph, GlyphRun};
use hayro::hayro_interpret::hayro_cmap::BfString;
use hayro::hayro_interpret::{
    BlendMode, ClipPath, Context, Device, DrawMode, DrawProps, Image, ImageDrawProps,
    InterpreterCache, InterpreterSettings, SoftMask, TransformExt, interpret_page,
};
use hayro::hayro_syntax::object::{Array, Dict, Name, Rect as PdfRect, String as PdfString};
use hayro::hayro_syntax::page::Page;
use hayro::kurbo::{Affine, BezPath, Point, Rect, Shape, Size};
use url::Url;

/// How the letters of a font look, as far as the file says.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Face {
    pub bold: bool,
    pub italic: bool,
    pub mono: bool,
}

#[derive(Debug, Clone)]
pub(super) struct Letter {
    pub text: String,
    pub x0: f64,
    pub x1: f64,
    /// The baseline, from the top of the page.
    pub y: f64,
    pub size: f64,
    pub font: usize,
    pub link: Option<usize>,
}

#[derive(Default)]
pub(super) struct Fonts {
    known: HashMap<u128, usize>,
    pub faces: Vec<Face>,
    widths: Vec<Widths>,
}

/// How wide the Latin letters of a font are, as parts of its size.
struct Widths {
    letters: HashSet<char>,
    least: f64,
    most: f64,
}

impl Fonts {
    fn of(&mut self, glyph: &Glyph<'_>) -> usize {
        let Glyph::Outline(glyph) = glyph else {
            return self.add(0, Face::default());
        };
        let key = glyph.identifier().font_key();
        if let Some(at) = self.known.get(&key) {
            return *at;
        }
        let face = glyph.font_data().map_or_else(Face::default, |font| {
            let name = font.postscript_name.unwrap_or_default().to_lowercase();
            let named = |parts: &[&str]| parts.iter().any(|part| name.contains(part));
            Face {
                bold: font.weight.is_some_and(|weight| weight >= 600)
                    || named(&["bold", "black", "heavy"]),
                italic: font.is_italic || named(&["italic", "oblique"]),
                mono: font.is_monospace || named(&["mono", "courier", "consolas"]),
            }
        });
        self.add(key, face)
    }

    fn add(&mut self, key: u128, face: Face) -> usize {
        let (faces, widths) = (&mut self.faces, &mut self.widths);
        *self.known.entry(key).or_insert_with(|| {
            faces.push(face);
            widths.push(Widths {
                letters: HashSet::new(),
                least: f64::INFINITY,
                most: 0.0,
            });
            faces.len() - 1
        })
    }

    /// Many files do not say that a font is monospaced, but its letters do.
    fn measure(&mut self, letter: &Letter) {
        let mut chars = letter.text.chars();
        let (Some(c), None) = (chars.next(), chars.next()) else {
            return;
        };
        let (Some(widths), Some(face)) = (
            self.widths.get_mut(letter.font),
            self.faces.get_mut(letter.font),
        ) else {
            return;
        };
        if c.is_ascii_alphabetic() {
            let width = (letter.x1 - letter.x0) / letter.size;
            widths.letters.insert(c);
            widths.least = widths.least.min(width);
            widths.most = widths.most.max(width);
            let known = widths.letters.len();
            if known >= 6 {
                face.mono = widths.most - widths.least < 0.02;
            }
        }
    }
}

/// What is on a page, as it lies when the page is held so that its text is upright.
pub(super) struct Drawn {
    pub held: Held,
    pub letters: Vec<Letter>,
    pub pictures: Vec<Rect>,
}

/// Which way a line of text runs, in quarter turns clockwise.
type Turn = u8;

/// How a page is held to read it.
#[derive(Debug, Clone, Copy)]
pub(super) struct Held {
    /// The size of the page as it is shown.
    pub width: f64,
    pub height: f64,
    turn: Turn,
}

impl Held {
    /// Where a part of the page as shown lies when it is held.
    fn hold(self, area: Rect) -> Rect {
        turned(area, self.turn, self.width, self.height)
    }

    /// Where a part of the page as held is on the page as shown.
    pub fn show(self, area: Rect) -> Rect {
        let size = self.size();
        turned(area, (4 - self.turn) % 4, size.width, size.height)
    }

    /// The size of the page as it is held.
    pub fn size(self) -> Size {
        if self.turn.is_multiple_of(2) {
            Size::new(self.width, self.height)
        } else {
            Size::new(self.height, self.width)
        }
    }
}

/// A part of a page of the given size after the page is turned, so that what ran `turn` quarters
/// clockwise runs from left to right.
fn turned(area: Rect, turn: Turn, width: f64, height: f64) -> Rect {
    let Rect { x0, y0, x1, y1 } = area;
    match turn {
        0 => area,
        1 => Rect::new(y0, width - x1, y1, width - x0),
        2 => Rect::new(width - x1, height - y1, width - x0, height - y0),
        _ => Rect::new(height - y1, x0, height - y0, x1),
    }
}

struct Collector<'f> {
    fonts: &'f mut Fonts,
    width: f64,
    height: f64,
    seen: Vec<(Turn, Letter)>,
    hidden: Vec<(Turn, Letter)>,
    pictures: Vec<Rect>,
    /// Small shapes, some of which are the marks of a list.
    dots: Vec<Rect>,
}

impl<'a> Device<'a> for Collector<'_> {
    fn draw_path(&mut self, path: &BezPath, props: DrawProps<'a>, _: &DrawMode) {
        let shape = props.transform.transform_rect_bbox(path.bounding_box());
        let (width, height) = (shape.width(), shape.height());
        if (1.0..12.0).contains(&width) && (width - height).abs() < width * 0.15 {
            self.dots.push(shape);
        }
    }
    fn push_clip_path(&mut self, _: &ClipPath) {}
    fn push_transparency_group(
        &mut self,
        _: f32,
        _: Option<SoftMask<'a>>,
        _: BlendMode,
        _: bool,
        _: bool,
    ) {
    }
    fn pop_clip(&mut self) {}
    fn pop_transparency_group(&mut self) {}

    fn draw_glyph_run(&mut self, run: &GlyphRun<'_, 'a>, props: DrawProps<'a>, mode: &DrawMode) {
        let Some(first) = run.glyphs().first() else {
            return;
        };
        let font = self.fonts.of(first);
        for glyph in run.glyphs() {
            let Some(text) = glyph.as_unicode() else {
                continue;
            };
            let text = match text {
                BfString::Char(c) => c.to_string(),
                BfString::String(s) => s,
            };
            let advance = match &**glyph {
                Glyph::Outline(glyph) => glyph.advance_width(),
                Glyph::Type3(glyph) => glyph.advance_width(),
            };
            let place = props.transform * glyph.transform();
            let start = place * Point::ZERO;
            let end = place * Point::new(f64::from(advance.unwrap_or(500.0)), 0.0);
            let size = (place * Point::new(0.0, 1000.0) - start).hypot();
            if ![start.x, start.y, end.x, end.y, size]
                .iter()
                .all(|n| n.is_finite())
                || size < 0.5
            {
                continue;
            }
            let along = place * Point::new(1000.0, 0.0) - start;
            let Some(turn) = quarter_turn(along.x, along.y) else {
                continue;
            };
            let held = |at: Point| turned(Rect::from_points(at, at), turn, self.width, self.height);
            let (from, to) = (held(start), held(end));
            let letter = Letter {
                text,
                x0: from.x0,
                x1: to.x0,
                y: from.y0,
                size,
                font,
                link: None,
            };
            self.fonts.measure(&letter);
            match mode {
                DrawMode::Invisible => self.hidden.push((turn, letter)),
                _ => self.seen.push((turn, letter)),
            }
        }
    }

    fn draw_image(&mut self, image: Image<'a, '_>, props: ImageDrawProps<'a>) {
        let Image::Raster(image) = image else {
            return;
        };
        let area = Rect::new(
            0.0,
            0.0,
            f64::from(image.width()),
            f64::from(image.height()),
        );
        self.pictures
            .push(props.transform.transform_rect_bbox(area));
    }
}

fn quarter_turn(x: f64, y: f64) -> Option<Turn> {
    let slack = 0.1;
    if x > 0.0 && y.abs() < x * slack {
        Some(0)
    } else if y > 0.0 && x.abs() < y * slack {
        Some(1)
    } else if x < 0.0 && y.abs() < -x * slack {
        Some(2)
    } else if y < 0.0 && x.abs() < -y * slack {
        Some(3)
    } else {
        None
    }
}

/// Everything on a page. Text that is turned against most of the page, such as a stamp in the
/// margin, is left out. Text drawn invisibly is what a scanner recognized, so it counts when
/// there is no other.
pub(super) fn collect<'a>(
    page: &'a Page<'a>,
    cache: &InterpreterCache<'a>,
    fonts: &mut Fonts,
    links: &mut Vec<Url>,
) -> Drawn {
    let (width, height) = page.render_dimensions();
    let (width, height) = (f64::from(width), f64::from(height));
    let place = page.initial_transform(true).to_kurbo();
    let area = Rect::new(0.0, 0.0, width, height);
    let mut context = Context::new(
        place,
        area,
        cache,
        page.xref(),
        InterpreterSettings::default(),
    );
    let mut found = Collector {
        fonts,
        width,
        height,
        seen: Vec::new(),
        hidden: Vec::new(),
        pictures: Vec::new(),
        dots: Vec::new(),
    };
    interpret_page(page, &mut context, &mut found);

    let text = if found.seen.iter().any(|(_, l)| !l.text.trim().is_empty()) {
        found.seen
    } else {
        found.hidden
    };
    let mut counts = [0usize; 4];
    for (turn, _) in &text {
        counts[usize::from(*turn)] += 1;
    }
    let turn = (0..4u8)
        .max_by_key(|turn| (counts[usize::from(*turn)], 4 - *turn))
        .unwrap_or(0);
    let held = Held {
        width,
        height,
        turn,
    };
    let page_area = held.size().to_rect();
    let mut letters: Vec<Letter> = text
        .into_iter()
        .filter(|(of, _)| *of == turn)
        .map(|(_, letter)| letter)
        .filter(|l| page_area.contains(Point::new((l.x0 + l.x1) / 2.0, l.y)))
        .collect();
    for (spot, link) in links_on(page, place) {
        let spot = held.hold(spot);
        let at = links
            .iter()
            .position(|known| *known == link)
            .unwrap_or_else(|| {
                links.push(link);
                links.len() - 1
            });
        for letter in &mut letters {
            let middle = Point::new((letter.x0 + letter.x1) / 2.0, letter.y - letter.size * 0.3);
            if spot.contains(middle) {
                letter.link = Some(at);
            }
        }
    }
    let dots = found.dots.into_iter().map(|dot| held.hold(dot));
    let marks: Vec<Letter> = dots.filter_map(|dot| mark(dot, &letters)).collect();
    letters.extend(marks);
    let pictures = found
        .pictures
        .into_iter()
        .map(|picture| held.hold(picture.intersect(area)))
        .filter(|picture| picture.width() > 0.0 && picture.height() > 0.0)
        .collect();
    Drawn {
        held,
        letters,
        pictures,
    }
}

/// The mark of a list that was drawn as a shape: a dot of the right size just before a line.
fn mark(dot: Rect, letters: &[Letter]) -> Option<Letter> {
    let middle = dot.center().y;
    let beside = |l: &&Letter| (l.y - l.size * 0.55..l.y - l.size * 0.05).contains(&middle);
    let first = letters
        .iter()
        .filter(beside)
        .filter(|l| l.x0 >= dot.x1 && !l.text.trim().is_empty())
        .min_by(|a, b| a.x0.total_cmp(&b.x0))?;
    let near = |l: &Letter| l.x1 > dot.x0 - l.size * 2.0 && l.x0 < dot.x1;
    let fits = (0.15..0.6).contains(&(dot.width() / first.size))
        && first.x0 - dot.x1 < first.size * 2.5
        && !letters.iter().filter(beside).any(near);
    fits.then(|| Letter {
        text: "\u{2022}".to_owned(),
        x0: dot.x0,
        x1: dot.x1.max(first.x0 - first.size * 0.5),
        link: None,
        ..first.clone()
    })
}

fn links_on(page: &Page<'_>, place: Affine) -> Vec<(Rect, Url)> {
    let Some(notes) = page.raw().get::<Array<'_>>("Annots") else {
        return Vec::new();
    };
    notes
        .filter_iter::<Dict<'_>>()
        .take(5_000)
        .filter_map(|note| {
            if note.get::<Name<'_>>("Subtype")?.as_ref() != b"Link" {
                return None;
            }
            let action = note.get::<Dict<'_>>("A")?;
            let address = action.get::<PdfString<'_>>("URI")?;
            let address = Url::parse(std::str::from_utf8(address.as_bytes()).ok()?).ok()?;
            let spot = note.get::<PdfRect>("Rect")?;
            let spot = Rect::new(spot.x0, spot.y0, spot.x1, spot.y1);
            matches!(address.scheme(), "http" | "https" | "mailto")
                .then(|| (place.transform_rect_bbox(spot), address))
        })
        .collect()
}
