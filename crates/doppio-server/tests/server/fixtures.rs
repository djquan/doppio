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
