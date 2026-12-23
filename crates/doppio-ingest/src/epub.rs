//! EPUB files: a zip with a list of chapters in reading order. The chapters become one body.

use std::collections::{HashMap, HashSet};
use std::io::{Cursor, Read};

use dom_query::{Document, NodeRef};
use percent_encoding::percent_decode_str;
use quick_xml::events::{BytesStart, Event};
use quick_xml::reader::Reader;
use url::Url;
use zip::ZipArchive;

use crate::article::{self, BOOK_SCHEME, Body, ImageRewriter};
use crate::charset::decode_text;
use crate::depth::{VOID, is_one_of, name_end, tag_end, tame};
use crate::xml::unescape;

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum EpubError {
    #[error("this book is copy-protected")]
    Protected,
    #[error("this book is too large")]
    TooLarge,
    #[error("this file is not an EPUB that Doppio can read")]
    Unreadable,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Book {
    pub title: Option<String>,
    pub author: Option<String>,
    pub publisher: Option<String>,
    pub published_at: Option<i64>,
    pub excerpt: String,
    /// Where the picture of its cover is. [`picture`] takes this.
    pub cover: Option<Url>,
    pub body: Body,
}

/// The most that one file in a book may unpack to, and all that are read together.
const MAX_FILE: u64 = 20_000_000;
const MAX_ALL: u64 = 150_000_000;
const MAX_CHAPTERS: usize = 5_000;
const MAX_ELEMENTS: usize = 200_000;

/// The text of a book. `images` is given addresses inside the book, which [`picture`] takes.
pub fn read(bytes: &[u8], images: &dyn ImageRewriter) -> Result<Book, EpubError> {
    let mut files = Files::open(bytes)?;
    if is_protected(&mut files) {
        return Err(EpubError::Protected);
    }
    let package = Package::find(&mut files)?;
    let chapters = chapters(&mut files, &package);
    if files.over {
        return Err(EpubError::TooLarge);
    }
    let body = article::measured(join(&chapters, images));
    if body.text.trim().is_empty() && !body.html.contains("<img") {
        return Err(EpubError::Unreadable);
    }
    let excerpt = match package.description() {
        Some(description) => article::excerpt(&description),
        None => article::excerpt_of(&body),
    };
    Ok(Book {
        title: package.title(),
        author: package.author(),
        publisher: article::non_empty(package.first("publisher"), article::MAX_AUTHOR_CHARS),
        published_at: package.date(),
        excerpt,
        cover: package.cover(),
        body,
    })
}

/// A picture in a book, as the file has it.
pub fn picture(bytes: &[u8], address: &Url) -> Option<Vec<u8>> {
    Files::open(bytes).ok()?.get(&path_of(address)?)
}

// ---- the zip ----

struct Files<'b> {
    zip: ZipArchive<Cursor<&'b [u8]>>,
    left: u64,
    /// Something was larger than is allowed.
    over: bool,
}

impl<'b> Files<'b> {
    fn open(bytes: &'b [u8]) -> Result<Self, EpubError> {
        let zip = ZipArchive::new(Cursor::new(bytes)).map_err(|_| EpubError::Unreadable)?;
        Ok(Self {
            zip,
            left: MAX_ALL,
            over: false,
        })
    }

    fn get(&mut self, path: &str) -> Option<Vec<u8>> {
        let at = self.zip.index_for_name(path).or_else(|| {
            let same = |name: &str| name.eq_ignore_ascii_case(path);
            self.names().iter().position(|name| same(name))
        })?;
        let limit = MAX_FILE.min(self.left);
        let mut out = Vec::new();
        let file = self.zip.by_index(at).ok()?;
        file.take(limit + 1).read_to_end(&mut out).ok()?;
        let size = out.len() as u64;
        if size > limit {
            self.over = true;
            return None;
        }
        self.left -= size;
        Some(out)
    }

    fn names(&self) -> Vec<String> {
        self.zip
            .file_names()
            .map(|name| name.map(|name| name.into_owned()).unwrap_or_default())
            .collect()
    }

    fn elements(&mut self, path: &str) -> Option<Vec<Element>> {
        let bytes = self.get(path)?;
        Some(elements(&decode_text(&bytes, None)))
    }
}

fn address_of(path: &str) -> Option<Url> {
    let mut url = Url::parse(&format!("{BOOK_SCHEME}:/")).ok()?;
    url.set_path(path);
    Some(url)
}

fn path_of(address: &Url) -> Option<String> {
    let path = address.path().strip_prefix('/')?;
    (address.scheme() == BOOK_SCHEME)
        .then(|| percent_decode_str(path).decode_utf8_lossy().into_owned())
}

/// Fonts are often scrambled in books that anybody may read. Everything else is a lock.
fn is_protected(files: &mut Files<'_>) -> bool {
    const FONTS: &[&str] = &[
        "http://www.idpf.org/2008/embedding",
        "http://ns.adobe.com/pdf/enc#RC",
    ];
    let Some(all) = files.elements("META-INF/encryption.xml") else {
        return false;
    };
    all.iter()
        .filter(|e| e.name == "EncryptionMethod")
        .filter(|e| {
            e.parent
                .is_some_and(|parent| all[parent].name == "EncryptedData")
        })
        .any(|e| {
            !e.attr("Algorithm")
                .is_some_and(|name| FONTS.contains(&name))
        })
}

// ---- XML ----

struct Element {
    /// Without its namespace prefix.
    name: String,
    attrs: Vec<(String, String)>,
    text: String,
    parent: Option<usize>,
}

impl Element {
    fn attr(&self, name: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    }
}

fn local(name: &str) -> &str {
    name.rsplit(':').next().unwrap_or(name)
}

fn element(start: &BytesStart<'_>, parent: Option<usize>) -> Element {
    Element {
        name: local(start.name().as_ref()).to_owned(),
        attrs: start
            .attributes()
            .with_checks(false)
            .flatten()
            .map(|attr| (local(attr.key.as_ref()).to_owned(), unescape(&attr.value)))
            .collect(),
        text: String::new(),
        parent,
    }
}

/// The elements of a small XML file, in the order they start. What comes after an error is left out.
fn elements(xml: &str) -> Vec<Element> {
    let mut reader = Reader::from_str(xml);
    let config = reader.config_mut();
    config.allow_dangling_amp = true;
    config.check_end_names = false;
    let mut out: Vec<Element> = Vec::new();
    let mut open: Vec<usize> = Vec::new();
    while let Ok(event) = reader.read_event() {
        let text = match event {
            Event::Eof => break,
            Event::Start(start) => {
                open.push(out.len());
                out.push(element(&start, open.iter().rev().nth(1).copied()));
                String::new()
            }
            Event::Empty(start) => {
                out.push(element(&start, open.last().copied()));
                String::new()
            }
            Event::End(_) => {
                open.pop();
                String::new()
            }
            Event::Text(text) => unescape(&text),
            Event::CData(text) => text.to_string(),
            Event::GeneralRef(name) => unescape(&format!("&{};", &*name)),
            _ => String::new(),
        };
        if let Some(element) = open.last().and_then(|at| out.get_mut(*at)) {
            element.text.push_str(&text);
        }
        if out.len() > MAX_ELEMENTS {
            break;
        }
    }
    out
}

// ---- the package ----

/// The file that says what is in the book.
struct Package {
    base: Url,
    elements: Vec<Element>,
}

impl Package {
    fn find(files: &mut Files<'_>) -> Result<Self, EpubError> {
        let named = files.elements("META-INF/container.xml").and_then(|all| {
            all.into_iter()
                .find(|e| e.name == "rootfile" && e.attr("full-path").is_some())
                .and_then(|e| e.attr("full-path").map(str::to_owned))
        });
        let path = named
            .or_else(|| {
                let mut names = files.names().into_iter();
                names.find(|name| name.to_ascii_lowercase().ends_with(".opf"))
            })
            .ok_or(EpubError::Unreadable)?;
        Ok(Self {
            elements: files.elements(&path).ok_or(EpubError::Unreadable)?,
            base: address_of(&path).ok_or(EpubError::Unreadable)?,
        })
    }

    fn named(&self, name: &str) -> impl Iterator<Item = &Element> {
        self.elements.iter().filter(move |e| e.name == name)
    }

    fn first(&self, name: &str) -> Option<String> {
        self.named(name)
            .map(|e| e.text.trim().to_owned())
            .find(|text| !text.is_empty())
    }

    fn title(&self) -> Option<String> {
        article::non_empty(self.first("title"), article::MAX_TITLE_CHARS)
    }

    fn author(&self) -> Option<String> {
        let role = |e: &Element| {
            let refined = e.attr("id").and_then(|id| {
                let of = format!("#{id}");
                self.named("meta")
                    .find(|m| m.attr("refines") == Some(&of) && m.attr("property") == Some("role"))
                    .map(|m| m.text.trim().to_owned())
            });
            e.attr("role").map(str::to_owned).or(refined)
        };
        let writers: Vec<&str> = self
            .named("creator")
            .filter(|e| role(e).is_none_or(|role| role == "aut"))
            .map(|e| e.text.trim())
            .filter(|name| !name.is_empty())
            .collect();
        let all = if writers.is_empty() {
            self.first("creator")?
        } else {
            writers.join(", ")
        };
        article::non_empty(Some(all), article::MAX_AUTHOR_CHARS)
    }

    fn description(&self) -> Option<String> {
        let text = article::paragraphs(&tame(&self.first("description")?));
        (!text.is_empty()).then_some(text)
    }

    /// Often only a year. Calibre writes the year 101 when it does not know.
    fn date(&self) -> Option<i64> {
        let dates = || self.named("date").filter(|e| !e.text.trim().is_empty());
        let date = dates()
            .find(|e| e.attr("event") == Some("publication"))
            .or_else(|| dates().find(|e| e.attr("event").is_none()))?;
        let text = date.text.trim();
        let year: u32 = text.get(..4)?.parse().ok()?;
        let whole = match text.len() {
            4 => format!("{text}-01-01"),
            7 => format!("{text}-01"),
            _ => text.to_owned(),
        };
        (year >= 1000).then(|| article::parse_time(&whole))?
    }

    fn item(&self, id: &str) -> Option<&Element> {
        self.named("item").find(|e| e.attr("id") == Some(id))
    }

    fn address(&self, item: &Element) -> Option<Url> {
        self.base.join(item.attr("href")?).ok()
    }

    fn has(item: &Element, property: &str) -> bool {
        item.attr("properties")
            .is_some_and(|all| all.split_ascii_whitespace().any(|p| p == property))
    }

    fn cover(&self) -> Option<Url> {
        let by_name = || {
            let id = self
                .named("meta")
                .find(|e| e.attr("name") == Some("cover"))?
                .attr("content")?;
            self.item(id)
        };
        let is_picture = |item: &&Element| {
            item.attr("media-type")
                .is_some_and(|kind| kind.starts_with("image/"))
        };
        self.named("item")
            .find(|item| Self::has(item, "cover-image"))
            .or_else(by_name)
            .filter(is_picture)
            .and_then(|item| self.address(item))
    }

    /// The names that the contents give to chapters.
    fn labels(&self, files: &mut Files<'_>) -> HashMap<String, String> {
        let mut out = HashMap::new();
        let mut name = |base: &Url, href: &str, label: &str| {
            let label = article::non_empty(Some(label.to_owned()), article::MAX_TITLE_CHARS);
            if let (Some(path), Some(label)) =
                (base.join(href).ok().and_then(|u| path_of(&u)), label)
            {
                out.entry(path).or_insert(label);
            }
        };
        if let Some(nav) = self.named("item").find(|item| Self::has(item, "nav"))
            && let Some(at) = self.address(nav)
            && let Some(bytes) = path_of(&at).and_then(|path| files.get(&path))
        {
            let html = as_html(&decode_text(&bytes, None));
            let doc = Document::fragment(&*tame(&html));
            for list in doc.select("nav").nodes().iter().take(1) {
                for a in list.descendants_it().filter(|node| node.is("a")) {
                    if let Some(href) = a.attr("href") {
                        name(&at, &href, &a.text());
                    }
                }
            }
        }
        let ncx = |item: &&Element| item.attr("media-type") == Some("application/x-dtbncx+xml");
        if let Some(at) = self
            .named("item")
            .find(ncx)
            .and_then(|item| self.address(item))
            && let Some(all) = path_of(&at).and_then(|path| files.elements(&path))
        {
            let mut label = "";
            for e in &all {
                let of = e.parent.map(|parent| all[parent].name.as_str());
                match (e.name.as_str(), of) {
                    ("text", Some("navLabel")) => label = &e.text,
                    ("content", Some("navPoint")) => {
                        name(&at, e.attr("src").unwrap_or_default(), label);
                    }
                    _ => {}
                }
            }
        }
        out
    }
}

// ---- chapters ----

struct Chapter {
    address: Url,
    path: String,
    html: String,
    label: Option<String>,
}

fn chapters(files: &mut Files<'_>, package: &Package) -> Vec<Chapter> {
    let labels = package.labels(files);
    let mut seen = HashSet::new();
    let is_text = |item: &&Element| {
        item.attr("media-type")
            .is_some_and(|kind| kind.contains("html"))
    };
    package
        .named("itemref")
        .filter_map(|e| package.item(e.attr("idref")?))
        .filter(is_text)
        .filter(|item| !Package::has(item, "nav"))
        .filter_map(|item| {
            let address = package.address(item)?;
            let path = path_of(&address)?;
            if !seen.insert(path.clone()) {
                return None;
            }
            let bytes = files.get(&path)?;
            Some(Chapter {
                address,
                html: as_html(&decode_text(&bytes, None)),
                label: labels.get(&path).cloned(),
                path,
            })
        })
        .take(MAX_CHAPTERS)
        .collect()
}

/// Books are XHTML, where `<a id="x"/>` is whole. In HTML it would stay open.
fn as_html(xhtml: &str) -> String {
    let mut out = String::with_capacity(xhtml.len() + xhtml.len() / 50);
    let mut rest = xhtml;
    while let Some(at) = rest.find('<') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let past = |end: &str| rest.find(end).map_or(rest.len(), |at| at + end.len());
        let end = if rest.starts_with("<!--") {
            past("-->")
        } else if let Some(data) = rest.strip_prefix("<![CDATA[") {
            let end = past("]]>");
            out.push_str(&article::escape(
                &data[..data.find("]]>").unwrap_or(data.len())],
            ));
            rest = &rest[end..];
            continue;
        } else if rest[1..].starts_with(|c: char| c.is_ascii_alphabetic()) {
            let end = tag_end(rest, 1);
            let name = &rest[1..name_end(rest, 1)];
            if let Some(open) = rest[..end].strip_suffix("/>")
                && !is_one_of(name, VOID)
            {
                out.push_str(&format!("{open}></{name}>"));
                rest = &rest[end..];
                continue;
            }
            end
        } else {
            1
        };
        out.push_str(&rest[..end]);
        rest = &rest[end..];
    }
    out.push_str(rest);
    out
}

/// A place that a link in the book leads to: a chapter, or an element in it.
type Place = (usize, Option<String>);

fn join(chapters: &[Chapter], images: &dyn ImageRewriter) -> String {
    let by_path: HashMap<&str, usize> = chapters
        .iter()
        .enumerate()
        .map(|(n, chapter)| (chapter.path.as_str(), n))
        .collect();
    let mut ids: Vec<HashSet<String>> = Vec::new();
    let mut links: Vec<Place> = Vec::new();
    for chapter in chapters {
        let doc = Document::fragment(&*tame(&chapter.html));
        ids.push(marked(&doc).into_iter().map(|(id, _)| id).collect());
        for a in doc.select("a[href]").nodes() {
            links.extend(place(a, chapter, &by_path));
        }
    }
    // A link to an element that is not there leads to its chapter.
    let settle = |(n, id): Place| (n, id.filter(|id| ids[n].contains(id)));
    let mut anchors = HashMap::<Place, usize>::new();
    for link in links {
        let next = anchors.len() + 1;
        anchors.entry(settle(link)).or_insert(next);
    }

    let mut out = String::new();
    for (n, chapter) in chapters.iter().enumerate() {
        let shape = |doc: &Document| {
            drawings_to_images(doc);
            for a in doc.select("a[href]").nodes() {
                if let Some(link) = place(a, chapter, &by_path) {
                    let to = anchors.get(&settle(link)).copied().unwrap_or_default();
                    a.set_attr("href", &format!("#{}", article::anchor(to)));
                }
            }
            for (id, node) in marked(doc) {
                match anchors.get(&(n, Some(id))) {
                    Some(to) => {
                        node.set_attr("id", &article::anchor(*to));
                        if node.is("a") && !node.has_attr("href") {
                            node.rename("span");
                        }
                    }
                    None => node.remove_attr("id"),
                }
            }
            if let Some(label) = &chapter.label {
                name_chapter(doc, label);
            }
        };
        let html = article::clean(&chapter.html, Some(&chapter.address), images, &shape);
        match anchors.get(&(n, None)) {
            Some(to) => out.push_str(&format!("<section id=\"{}\">", article::anchor(*to))),
            None => out.push_str("<section>"),
        }
        out.push_str(html.trim());
        out.push_str("</section>\n");
    }
    out
}

/// Every element that a link can lead to, by its id.
fn marked(doc: &Document) -> Vec<(String, NodeRef<'_>)> {
    doc.select("[id], a[name]")
        .nodes()
        .iter()
        .filter_map(|node| {
            let id = node.attr("id").or_else(|| node.attr("name"))?;
            Some((id.to_string(), *node))
        })
        .collect()
}

fn place(a: &NodeRef<'_>, chapter: &Chapter, by_path: &HashMap<&str, usize>) -> Option<Place> {
    let to = chapter.address.join(a.attr("href")?.trim()).ok()?;
    let n = *by_path.get(path_of(&to)?.as_str())?;
    let id = to
        .fragment()
        .map(|id| percent_decode_str(id).decode_utf8_lossy().into_owned())
        .filter(|id| !id.is_empty());
    Some((n, id))
}

/// Covers are often a picture inside a drawing, so that it fills the page.
fn drawings_to_images(doc: &Document) {
    for svg in doc.select("svg").nodes() {
        let images: String = svg
            .descendants_it()
            .filter(|node| node.is("image"))
            .filter_map(|image| image.attr("href").or_else(|| image.attr("xlink:href")))
            .map(|src| format!("<img src=\"{}\" alt=\"\">", article::escape(&src)))
            .collect();
        if !images.is_empty() {
            svg.replace_with_html(images);
        }
    }
}

/// Gives a chapter that has no heading the name it has in the contents.
fn name_chapter(doc: &Document, label: &str) {
    let squash = |text: &str| -> String {
        text.chars()
            .filter(|c| c.is_alphanumeric())
            .flat_map(char::to_lowercase)
            .collect()
    };
    if doc.select("h1, h2, h3, h4, h5, h6").exists() {
        return;
    }
    let said = squash(label);
    let blocks = doc.select("p, div");
    let first = blocks
        .nodes()
        .iter()
        .filter(|block| !block.descendants_it().any(|node| node.is("p, div")))
        .find(|block| !block.text().trim().is_empty());
    match first {
        Some(first) if squash(&first.text()) == said => first.rename("h2"),
        Some(_) => doc
            .select("html")
            .nodes()
            .iter()
            .for_each(|root| root.prepend_html(format!("<h2>{}</h2>", article::escape(label)))),
        None => {}
    }
}
