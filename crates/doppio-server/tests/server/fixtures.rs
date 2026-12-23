//! Feeds and pages for the origin to serve.

pub struct Item<'a> {
    pub guid: &'a str,
    pub title: &'a str,
    pub link: &'a str,
    pub html: &'a str,
    pub date: &'a str,
}

pub fn rss(title: &str, items: &[Item<'_>]) -> String {
    let mut xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?><rss version=\"2.0\"><channel><title>{title}</title><link>https://site.test/</link>"
    );
    for item in items {
        xml += &format!(
            "<item><guid isPermaLink=\"false\">{}</guid><title>{}</title><link>{}</link><pubDate>{}</pubDate><description><![CDATA[{}]]></description></item>",
            item.guid, item.title, item.link, item.date, item.html
        );
    }
    xml + "</channel></rss>"
}

/// RFC 2822 dates a few days apart, newest for the lowest `n`.
pub fn date(n: u32) -> String {
    let day = 28_u32.saturating_sub(n).max(1);
    format!("Mon, {day:02} Dec 2026 10:00:00 GMT")
}

/// A paragraph of plain words, long enough that an extractor takes the page for an article.
pub fn words(seed: &str, count: usize) -> String {
    (0..count)
        .map(|n| format!("{seed}{}", n % 17))
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn article_page(title: &str, body_marker: &str) -> String {
    let paragraphs: String = (0..6)
        .map(|n| {
            format!(
                "<p>This is paragraph {n} of the article about {body_marker}. {}.</p>",
                words("lorem", 60)
            )
        })
        .collect();
    format!(
        "<!doctype html><html><head><meta charset=\"utf-8\"><title>{title}</title></head><body><nav><a href=\"/\">Home</a></nav><article><h1>{title}</h1>{paragraphs}</article><footer>copyright</footer></body></html>"
    )
}

/// A 1x1 PNG.
pub const PNG: &[u8] = &[
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1f, 0x15, 0xc4,
    0x89, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0xf8, 0xcf, 0xc0, 0xf0,
    0x1f, 0x00, 0x05, 0x00, 0x01, 0xff, 0x89, 0x99, 0x3d, 0x1d, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45,
    0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
];

/// A paper of four pages, printed by a browser.
pub const PAPER: &[u8] = include_bytes!("../../../doppio-ingest/tests/fixtures/pdf/paper.pdf");

/// A PDF of one page with one line. `trailer` adds entries to its trailer.
pub fn pdf(line: &str, trailer: &str) -> Vec<u8> {
    let drawing = format!("BT /F 12 Tf 40 300 Td ({line}) Tj ET");
    let objects = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
        "<< /Type /Pages /Count 1 /Kids [4 0 R] >>".to_owned(),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_owned(),
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 400 400] /Contents 5 0 R \
         /Resources << /Font << /F 3 0 R >> >> >>"
            .to_owned(),
        format!(
            "<< /Length {} >>\nstream\n{drawing}\nendstream",
            drawing.len()
        ),
    ];
    let mut out = "%PDF-1.4\n".to_owned();
    let mut table = "0000000000 65535 f \n".to_owned();
    for (n, object) in objects.iter().enumerate() {
        table.push_str(&format!("{:010} 00000 n \n", out.len()));
        out.push_str(&format!("{} 0 obj\n{object}\nendobj\n", n + 1));
    }
    let start = out.len();
    out.push_str(&format!(
        "xref\n0 6\n{table}trailer\n<< /Size 6 /Root 1 0 R {trailer} >>\nstartxref\n{start}\n%%EOF\n"
    ));
    out.into_bytes()
}

/// A book with a cover, a picture and one chapter for each of `chapters`.
pub fn epub(title: &str, chapters: &[&str], more: &[(&str, &str)]) -> Vec<u8> {
    let mut items = String::new();
    let mut spine = String::new();
    let mut files: Vec<(String, Vec<u8>)> = vec![
        ("mimetype".to_owned(), b"application/epub+zip".to_vec()),
        (
            "META-INF/container.xml".to_owned(),
            b"<container xmlns=\"urn:oasis:names:tc:opendocument:xmlns:container\"><rootfiles>\
              <rootfile full-path=\"OEBPS/content.opf\"/></rootfiles></container>"
                .to_vec(),
        ),
        ("OEBPS/the cover.png".to_owned(), PNG.to_vec()),
    ];
    for (n, chapter) in chapters.iter().enumerate() {
        items.push_str(&format!(
            "<item id=\"c{n}\" href=\"c{n}.xhtml\" media-type=\"application/xhtml+xml\"/>"
        ));
        spine.push_str(&format!("<itemref idref=\"c{n}\"/>"));
        files.push((
            format!("OEBPS/c{n}.xhtml"),
            format!("<html xmlns=\"http://www.w3.org/1999/xhtml\"><body>{chapter}</body></html>")
                .into_bytes(),
        ));
    }
    files.push((
        "OEBPS/content.opf".to_owned(),
        format!(
            "<package xmlns=\"http://www.idpf.org/2007/opf\"><metadata \
             xmlns:dc=\"http://purl.org/dc/elements/1.1/\"><dc:title>{title}</dc:title>\
             <dc:creator>Ada Roaster</dc:creator><dc:publisher>Bean Press</dc:publisher></metadata>\
             <manifest>{items}<item id=\"cover\" href=\"the%20cover.png\" media-type=\"image/png\" \
             properties=\"cover-image\"/></manifest><spine>{spine}</spine></package>"
        )
        .into_bytes(),
    ));
    files.extend(
        more.iter()
            .map(|(name, text)| ((*name).to_owned(), text.as_bytes().to_vec())),
    );
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, bytes) in files {
        zip.start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        std::io::Write::write_all(&mut zip, &bytes).unwrap();
    }
    zip.finish().unwrap().into_inner()
}
