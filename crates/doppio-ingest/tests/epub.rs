#![allow(clippy::unwrap_used)]

mod support;

use std::io::{Cursor, Write};

use dom_query::Document;
use doppio_ingest::article::ImageRewriter;
use doppio_ingest::epub::{Book, EpubError, picture, read};
use url::Url;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

use support::CpuTime;

struct Shown;

impl ImageRewriter for Shown {
    fn rewrite(&self, image: &Url) -> String {
        format!("/shown/{image}")
    }
}

fn zipped(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    let packed = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    for (name, bytes) in files {
        zip.start_file(*name, packed).unwrap();
        zip.write_all(bytes).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

const CONTAINER: &str = r#"<?xml version="1.0"?>
<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container">
<rootfiles><rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/></rootfiles>
</container>"#;

fn chapter(body: &str) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<!DOCTYPE html>\n\
         <html xmlns=\"http://www.w3.org/1999/xhtml\" xmlns:epub=\"http://www.idpf.org/2007/ops\">\
         <head><title/><link rel=\"stylesheet\" href=\"a.css\"/><style>p {{ color: red }}</style>\
         </head>\n<body>{body}</body></html>"
    )
}

/// A book whose chapters are `c1.xhtml`, `c2.xhtml` and so on, next to its package.
struct Draft {
    metadata: String,
    manifest: String,
    chapters: Vec<String>,
    more: Vec<(String, Vec<u8>)>,
}

impl Draft {
    fn new(chapters: &[&str]) -> Self {
        Self {
            metadata: "<dc:title>A Book</dc:title>".to_owned(),
            manifest: String::new(),
            chapters: chapters.iter().map(|body| chapter(body)).collect(),
            more: Vec::new(),
        }
    }

    fn metadata(mut self, xml: &str) -> Self {
        self.metadata = xml.to_owned();
        self
    }

    fn manifest(mut self, xml: &str) -> Self {
        self.manifest.push_str(xml);
        self
    }

    fn file(mut self, name: &str, bytes: impl Into<Vec<u8>>) -> Self {
        self.more.push((name.to_owned(), bytes.into()));
        self
    }

    fn bytes(&self) -> Vec<u8> {
        let numbers = 1..=self.chapters.len();
        let items: String = numbers
            .clone()
            .map(|n| {
                format!(
                    "<item id=\"c{n}\" href=\"c{n}.xhtml\" media-type=\"application/xhtml+xml\"/>"
                )
            })
            .collect();
        let spine: String = numbers
            .map(|n| format!("<itemref idref=\"c{n}\"/>"))
            .collect();
        let package = format!(
            "<?xml version=\"1.0\"?><package xmlns=\"http://www.idpf.org/2007/opf\" version=\"3.0\">\
             <metadata xmlns:dc=\"http://purl.org/dc/elements/1.1/\" \
             xmlns:opf=\"http://www.idpf.org/2007/opf\">{}</metadata>\
             <manifest>{items}{}</manifest><spine>{spine}</spine></package>",
            self.metadata, self.manifest
        );
        let names: Vec<String> = (1..=self.chapters.len())
            .map(|n| format!("OEBPS/c{n}.xhtml"))
            .collect();
        let mut files: Vec<(&str, &[u8])> = vec![
            ("mimetype", b"application/epub+zip"),
            ("META-INF/container.xml", CONTAINER.as_bytes()),
            ("OEBPS/content.opf", package.as_bytes()),
        ];
        files.extend(
            names
                .iter()
                .zip(&self.chapters)
                .map(|(name, html)| (name.as_str(), html.as_bytes())),
        );
        files.extend(
            self.more
                .iter()
                .map(|(name, bytes)| (name.as_str(), bytes.as_slice())),
        );
        zipped(&files)
    }

    fn read(&self) -> Book {
        read(&self.bytes(), &Shown).unwrap()
    }
}

fn texts(book: &Book, what: &str) -> Vec<String> {
    Document::fragment(book.body.html.as_str())
        .select(what)
        .iter()
        .map(|node| node.text().to_string())
        .collect()
}

#[test]
fn the_chapters_of_a_book_become_one_body_in_reading_order() {
    let mut book = Draft::new(&["<h1>One</h1><p>First.</p>", "<h1>Two</h1><p>Second.</p>"]);
    assert_eq!(
        texts(&book.read(), "h1, p"),
        ["One", "First.", "Two", "Second."]
    );
    book.chapters.swap(0, 1);
    assert_eq!(
        texts(&book.read(), "h1, p"),
        ["Two", "Second.", "One", "First."]
    );
    let body = book.read().body;
    assert_eq!(
        body.text,
        Document::fragment(body.html.as_str()).text().to_string()
    );
    assert!(!body.html.contains("color"), "{}", body.html);
}

#[test]
fn a_book_brings_its_title_authors_publisher_date_and_description() {
    let book = Draft::new(&["<p>Text.</p>"])
        .metadata(
            "<dc:title> The  Coffee &amp; Tea Book </dc:title>\
             <dc:creator opf:role=\"aut\">Ann Example</dc:creator>\
             <dc:creator opf:role=\"ill\">Bo Draws</dc:creator>\
             <dc:creator id=\"c3\">Cy Writes</dc:creator>\
             <meta refines=\"#c3\" property=\"role\">aut</meta>\
             <dc:creator id=\"c4\">Di Edits</dc:creator>\
             <meta refines=\"#c4\" property=\"role\">edt</meta>\
             <dc:publisher>Small Press</dc:publisher>\
             <dc:date opf:event=\"modification\">2020-01-01</dc:date>\
             <dc:date opf:event=\"publication\">2011</dc:date>\
             <dc:description>&lt;p&gt;About &lt;b&gt;beans&lt;/b&gt;.&lt;/p&gt;</dc:description>",
        )
        .read();
    assert_eq!(book.title.as_deref(), Some("The Coffee & Tea Book"));
    assert_eq!(book.author.as_deref(), Some("Ann Example, Cy Writes"));
    assert_eq!(book.publisher.as_deref(), Some("Small Press"));
    assert_eq!(book.published_at, Some(1_293_840_000_000));
    assert_eq!(book.excerpt, "About beans.");
}

#[test]
fn a_date_nobody_knows_is_left_out() {
    let with_date = |date: &str| {
        Draft::new(&["<p>Text.</p>"])
            .metadata(&format!("<dc:date>{date}</dc:date>"))
            .read()
            .published_at
    };
    assert_eq!(with_date("0101-01-01T00:00:00+00:00"), None);
    assert_eq!(with_date("sometime"), None);
    assert_eq!(with_date("\u{e9}\u{e9}"), None);
    assert_eq!(with_date("2011-01"), Some(1_293_840_000_000));
    assert_eq!(with_date("2011-01-01T00:00:00Z"), Some(1_293_840_000_000));
}

#[test]
fn an_empty_element_does_not_swallow_what_follows() {
    let book = Draft::new(&[
        "<p><a id=\"page1\"/>Before <i/>and <span class='x>y'/>after.</p><div/><p>Next.<br/>Line</p>\
         <script src=\"a.js\"/><p><![CDATA[1 < 2 & 3]]></p>",
    ])
    .read();
    assert_eq!(
        texts(&book, "p"),
        ["Before and after.", "Next.Line", "1 < 2 & 3"]
    );
    let doc = Document::fragment(book.body.html.as_str());
    assert_eq!(
        doc.select("a, i p, span p, div p").length(),
        0,
        "{}",
        book.body.html
    );
}

#[test]
fn notes_and_contents_lead_to_their_places_in_the_book() {
    let book = Draft::new(&[
        "<p id=\"unused\">See <a href=\"c2.xhtml#note1\">1</a>, <a href=\"c2.xhtml\">next</a>, \
         <a href=\"#here\">here</a>, <a href=\"c2.xhtml#lost\">lost</a>, \
         <a href=\"gone.xhtml\">gone</a>, <a href=\"https://example.com/\">out</a>.</p>\
         <a id=\"here\"/><p>There.</p>",
        "<p id=\"note1\">A note. <a href=\"c1.xhtml#here\">back</a></p>",
    ])
    .read();
    let doc = Document::fragment(book.body.html.as_str());
    let leads_to = |text: &str| {
        let link = doc.select("a").iter().find(|a| &*a.text() == text).unwrap();
        let href = link.attr("href").unwrap().to_string();
        let id = href.strip_prefix('#').unwrap().to_owned();
        let found = doc.select(&format!("[id=\"{id}\"]"));
        assert_eq!(found.length(), 1, "{href} in {}", book.body.html);
        found.nodes()[0]
    };
    assert!(leads_to("1").text().starts_with("A note."));
    assert!(leads_to("next").is("section"));
    assert_eq!(leads_to("next").id, leads_to("lost").id);
    assert_eq!(leads_to("here").id, leads_to("back").id);
    assert!(!book.body.html.contains("unused"));
    assert!(!doc.select("a").iter().any(|a| &*a.text() == "gone"));
    assert!(book.body.html.contains("href=\"https://example.com/\""));
}

#[test]
fn a_chapter_without_a_heading_gets_its_name_from_the_contents() {
    let nav = "<nav epub:type=\"toc\"><ol><li><a href=\"c1.xhtml\">The <i>Start</i></a></li>\
               <li><a href=\"c2.xhtml\">Two</a></li><li><a href=\"c3.xhtml#x\">Three</a></li></ol></nav>";
    let chapters = [
        "<p>It began.</p>",
        "<p class=\"title\">TWO</p><p>It went on.</p>",
        "<h3>3. Three</h3><p>It ended.</p>",
        "<p>A page without a name.</p>",
    ];
    let expected = ["The Start", "TWO", "3. Three"];
    let new = Draft::new(&chapters)
        .manifest("<item id=\"nav\" href=\"nav.xhtml\" properties=\"nav\" media-type=\"application/xhtml+xml\"/>")
        .file("OEBPS/nav.xhtml", chapter(nav));
    assert_eq!(texts(&new.read(), "h2, h3"), expected);
    let ncx = "<ncx><navMap><navPoint><navLabel><text>The Start</text></navLabel>\
               <content src=\"c1.xhtml\"/><navPoint><navLabel><text>Two</text></navLabel>\
               <content src=\"c2.xhtml\"/></navPoint></navPoint><navPoint><navLabel><text>Three</text>\
               </navLabel><content src=\"c3.xhtml#x\"/></navPoint></navMap></ncx>";
    let old = Draft::new(&chapters)
        .manifest("<item id=\"ncx\" href=\"toc.ncx\" media-type=\"application/x-dtbncx+xml\"/>")
        .file("OEBPS/toc.ncx", ncx);
    assert_eq!(texts(&old.read(), "h2, h3"), expected);
}

#[test]
fn the_contents_page_of_the_reading_program_is_not_part_of_the_text() {
    let mut book = Draft::new(&["<p>Text.</p>", "<nav><ol><li>Contents</li></ol></nav>"]).bytes();
    assert!(read(&book, &Shown).unwrap().body.text.contains("Contents"));
    let package = "<package><manifest><item id=\"a\" href=\"a.xhtml\" media-type=\"application/xhtml+xml\"/>\
                   <item id=\"n\" href=\"n.xhtml\" properties=\"scripted nav\" media-type=\"application/xhtml+xml\"/>\
                   </manifest><spine><itemref idref=\"n\"/><itemref idref=\"a\"/><itemref idref=\"a\"/></spine></package>";
    book = zipped(&[
        ("book.opf", package.as_bytes()),
        ("a.xhtml", chapter("<p>Text.</p>").as_bytes()),
        (
            "n.xhtml",
            chapter("<nav><a href=\"b.xhtml\">Contents</a></nav>").as_bytes(),
        ),
    ]);
    assert_eq!(read(&book, &Shown).unwrap().body.text.trim(), "Text.");
}

#[test]
fn pictures_and_the_cover_are_found_by_the_address_that_was_handed_out() {
    let cover = "<svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:xlink=\"http://www.w3.org/1999/xlink\">\
                 <image width=\"600\" xlink:href=\"../Images/co%20ver.jpg\"/></svg>";
    let draft = Draft::new(&[
        cover,
        "<p>A plate.</p><img src=\"../Images/plate.png\" alt=\"A plate\"/>\
         <img src=\"https://example.com/far.png\"/><img src=\"file:///etc/passwd\"/>",
    ])
    .metadata("<dc:title>Pictures</dc:title><meta name=\"cover\" content=\"img1\"/>")
    .manifest("<item id=\"img1\" href=\"../Images/co%20ver.jpg\" media-type=\"image/jpeg\"/>")
    .file("Images/co ver.jpg", "the cover")
    .file("Images/plate.png", "the plate");
    let bytes = draft.bytes();
    let book = read(&bytes, &Shown).unwrap();
    let doc = Document::fragment(book.body.html.as_str());
    let shown: Vec<String> = doc
        .select("img")
        .iter()
        .map(|img| {
            img.attr("src")
                .unwrap()
                .trim_start_matches("/shown/")
                .to_owned()
        })
        .collect();
    assert_eq!(shown.len(), 3, "{shown:?}");
    assert_eq!(shown[2], "https://example.com/far.png");
    let found = |address: &str| picture(&bytes, &Url::parse(address).unwrap());
    assert_eq!(found(&shown[0]).unwrap(), b"the cover");
    assert_eq!(found(&shown[1]).unwrap(), b"the plate");
    assert_eq!(picture(&bytes, &book.cover.unwrap()).unwrap(), b"the cover");
    assert_eq!(found("epub:/Images/none.png"), None);
    assert_eq!(found("https://example.com/Images/plate.png"), None);
}

#[test]
fn a_cover_that_is_a_page_and_not_a_picture_is_no_cover() {
    let book = Draft::new(&["<p>Text.</p>"])
        .metadata("<meta name=\"cover\" content=\"c1\"/>")
        .read();
    assert_eq!(book.cover, None);
}

#[test]
fn a_book_cannot_bring_a_script_or_an_id_of_the_app() {
    let book = Draft::new(&[
        "<p id=\"app\" onclick=\"x()\">Hi<script>alert(1)</script></p><a href=\"#app\">up</a>\
         <a href=\"javascript:alert(1)\">run</a><p id=\"doppio-1\">fake</p><p id=\"doppio-x\">fake</p>\
         <iframe src=\"https://evil.example/\"/><p>End.</p>",
    ])
    .read();
    let html = &book.body.html;
    for bad in ["script", "onclick", "\"app\"", "iframe", "evil", "doppio-x"] {
        assert!(!html.contains(bad), "{bad} in {html}");
    }
    assert_eq!(html.matches("id=\"doppio-1\"").count(), 1, "{html}");
    assert_eq!(texts(&book, "p"), ["Hi", "fake", "fake", "End."]);
}

#[test]
fn a_locked_book_is_told_apart_from_one_with_scrambled_fonts() {
    let with = |algorithm: &str| {
        let xml = format!(
            "<encryption xmlns:enc=\"http://www.w3.org/2001/04/xmlenc#\"><enc:EncryptedKey>\
             <enc:EncryptionMethod Algorithm=\"rsa\"/></enc:EncryptedKey><enc:EncryptedData>\
             <enc:EncryptionMethod Algorithm=\"{algorithm}\"/></enc:EncryptedData></encryption>"
        );
        read(
            &Draft::new(&["<p>Text.</p>"])
                .file("META-INF/encryption.xml", xml)
                .bytes(),
            &Shown,
        )
    };
    assert!(with("http://www.idpf.org/2008/embedding").is_ok());
    assert!(with("http://ns.adobe.com/pdf/enc#RC").is_ok());
    assert_eq!(
        with("http://www.w3.org/2001/04/xmlenc#aes128-cbc").unwrap_err(),
        EpubError::Protected
    );
}

#[test]
fn a_chapter_in_an_old_encoding_is_read() {
    let mut page = b"<?xml version=\"1.0\" encoding=\"windows-1252\"?><html><body><p>caf".to_vec();
    page.extend_from_slice(b"\xe9</p></body></html>");
    let package = "<package><manifest><item id=\"a\" href=\"A.HTM\" media-type=\"text/html\"/></manifest>\
                   <spine><itemref idref=\"a\"/></spine></package>";
    // The name is written in other letters than the package says, as on a disk that does not mind.
    let book = zipped(&[("book.opf", package.as_bytes()), ("a.htm", &page)]);
    assert_eq!(read(&book, &Shown).unwrap().body.text.trim(), "caf\u{e9}");
}

#[test]
fn what_is_not_a_book_is_refused() {
    let no_chapters = "<package><manifest/><spine/></package>";
    for bytes in [
        Vec::new(),
        b"PK\x03\x04 not a zip".to_vec(),
        zipped(&[("readme.txt", b"hello")]),
        zipped(&[("book.opf", no_chapters.as_bytes())]),
        Draft::new(&["<p> </p>"]).bytes(),
    ] {
        assert_eq!(read(&bytes, &Shown).unwrap_err(), EpubError::Unreadable);
    }
}

#[test]
fn a_file_that_unpacks_to_far_more_than_it_is_gets_refused() {
    let mut draft = Draft::new(&["<p>Text.</p>"]);
    draft.chapters.push(" ".repeat(21_000_000));
    let bytes = draft.bytes();
    assert!(bytes.len() < 100_000);
    assert_eq!(read(&bytes, &Shown).unwrap_err(), EpubError::TooLarge);
}

#[test]
fn damage_anywhere_in_a_book_never_panics() {
    let whole = Draft::new(&[
        "<h1>One</h1><p id=\"a\">First <a href=\"c2.xhtml#b\">x</a></p>",
        "<p id=\"b\">B</p>",
    ])
    .bytes();
    for at in (0..whole.len()).step_by(7) {
        let mut damaged = whole.clone();
        damaged[at] ^= 0x5a;
        let _ = read(&damaged, &Shown);
        let _ = read(&whole[..at], &Shown);
    }
}

#[test]
fn a_long_book_is_read_within_a_few_seconds() {
    let paragraph = format!(
        "<p>{}</p>",
        "Some words that go on for a while. ".repeat(12)
    );
    let body = format!(
        "<h2>Chapter</h2>{}<p><a href=\"c1.xhtml\">up</a></p>",
        paragraph.repeat(60)
    );
    let bodies = vec![body.as_str(); 100];
    let bytes = Draft::new(&bodies).bytes();
    let start = CpuTime::start();
    let book = read(&bytes, &Shown).unwrap();
    assert!(book.body.word_count > 500_000);
    let limit = if cfg!(debug_assertions) { 40 } else { 5 };
    assert!(start.elapsed().as_secs() < limit, "{:?}", start.elapsed());
}
