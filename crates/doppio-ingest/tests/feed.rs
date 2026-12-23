#![allow(clippy::unwrap_used)]

mod support;

use doppio_ingest::feed::{FeedError, discover, parse};
use url::Url;

use support::CpuTime;

fn fixture(name: &str) -> Vec<u8> {
    let path = format!("{}/tests/fixtures/feeds/{name}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read(&path).unwrap_or_else(|e| panic!("{path}: {e}"))
}

fn url(s: &str) -> Url {
    Url::parse(s).unwrap()
}

fn feed_at(xml: &str) -> doppio_ingest::feed::Feed {
    parse(xml.as_bytes(), &url("https://example.test/feed.xml")).unwrap()
}

fn rss(items: &str) -> String {
    format!(
        r#"<?xml version="1.0"?><rss version="2.0"><channel><title>t</title><link>https://example.test/</link><description>d</description>{items}</channel></rss>"#
    )
}

#[test]
fn rss_0_91_items_are_read() {
    let feed = parse(&fixture("rss091.xml"), &url("http://oldschool.test/rss")).unwrap();
    assert_eq!(feed.title.as_deref(), Some("Old School Notes"));
    assert_eq!(feed.site_url, Some(url("http://oldschool.test/")));
    assert_eq!(feed.entries.len(), 2);
    assert_eq!(feed.entries[0].title, "First note");
    assert!(
        feed.entries[0].html.contains("<b>bold</b>"),
        "{}",
        feed.entries[0].html
    );
}

#[test]
fn a_relative_item_link_resolves_against_the_feed_address() {
    let feed = parse(&fixture("rss091.xml"), &url("http://oldschool.test/rss")).unwrap();
    let second = feed
        .entries
        .iter()
        .find(|e| e.title == "Second note")
        .unwrap();
    assert_eq!(second.url, Some(url("http://oldschool.test/notes/2")));
}

#[test]
fn rss_0_92_items_are_read() {
    let feed = parse(&fixture("rss092.xml"), &url("http://ninetytwo.test/rss")).unwrap();
    assert_eq!(feed.entries.len(), 1);
    assert_eq!(feed.entries[0].guid, "http://ninetytwo.test/a");
    assert_eq!(feed.entries[0].published_at, Some(1_283_790_000_000));
}

#[test]
fn rss_1_0_prefers_content_encoded_over_the_description() {
    let feed = parse(&fixture("rss10.xml"), &url("http://rdf.test/index.rdf")).unwrap();
    assert_eq!(feed.title.as_deref(), Some("RDF Site Summary"));
    let entry = &feed.entries[0];
    assert!(entry.html.contains("<em>full</em>"), "{}", entry.html);
    assert!(!entry.html.contains("Teaser"));
    assert_eq!(entry.author.as_deref(), Some("Rae Dee"));
    assert_eq!(entry.published_at, Some(1_614_834_367_000));
}

#[test]
fn rss_2_0_prefers_content_encoded_and_reads_the_creator() {
    let feed = parse(&fixture("rss20.xml"), &url("https://two.test/feed")).unwrap();
    assert_eq!(feed.title.as_deref(), Some("Two Point Oh & Friends"));
    let full = feed
        .entries
        .iter()
        .find(|e| e.guid == "two-full-1")
        .unwrap();
    assert!(full.html.contains("<b>story</b>"));
    assert!(!full.html.contains("Just the teaser"));
    assert_eq!(full.author.as_deref(), Some("Una Two"));
    assert_eq!(full.url, Some(url("https://two.test/posts/full")));
}

#[test]
fn an_escaped_description_is_html_when_there_is_no_full_body() {
    let feed = parse(&fixture("rss20.xml"), &url("https://two.test/feed")).unwrap();
    let teaser = feed
        .entries
        .iter()
        .find(|e| e.guid == "two-teaser-2")
        .unwrap();
    assert!(teaser.html.contains("<i>markup</i>"), "{}", teaser.html);
}

#[test]
fn entries_come_newest_first() {
    let feed = parse(&fixture("rss20.xml"), &url("https://two.test/feed")).unwrap();
    let guids: Vec<_> = feed.entries.iter().map(|e| e.guid.as_str()).collect();
    assert_eq!(
        guids,
        [
            "https://two.test/posts/permalink",
            "two-teaser-2",
            "two-full-1"
        ]
    );
}

#[test]
fn a_permalink_guid_stands_in_for_a_missing_link() {
    let feed = parse(&fixture("rss20.xml"), &url("https://two.test/feed")).unwrap();
    let entry = &feed.entries[0];
    assert_eq!(entry.url, Some(url("https://two.test/posts/permalink")));
}

#[test]
fn a_media_thumbnail_is_the_entry_image() {
    let feed = parse(&fixture("rss20.xml"), &url("https://two.test/feed")).unwrap();
    let teaser = feed
        .entries
        .iter()
        .find(|e| e.guid == "two-teaser-2")
        .unwrap();
    assert_eq!(teaser.image, Some(url("https://two.test/thumbs/t.png")));
}

#[test]
fn without_a_thumbnail_the_first_real_image_in_the_body_is_used() {
    let feed = parse(&fixture("rss20.xml"), &url("https://two.test/feed")).unwrap();
    let full = feed
        .entries
        .iter()
        .find(|e| e.guid == "two-full-1")
        .unwrap();
    assert_eq!(full.image, Some(url("https://two.test/img/pic.jpg")));
}

#[test]
fn a_tracking_pixel_is_not_chosen_as_the_entry_image() {
    let xml = rss(
        r#"<item><title>t</title><guid>g</guid><description>&lt;img src="https://t.test/p.gif" width="1" height="1"&gt;&lt;img src="https://t.test/real.jpg"&gt;</description></item>"#,
    );
    assert_eq!(
        feed_at(&xml).entries[0].image,
        Some(url("https://t.test/real.jpg"))
    );
}

#[test]
fn atom_content_beats_the_summary() {
    let feed = parse(
        &fixture("atom.xml"),
        &url("https://atom.test/blog/feed.atom"),
    )
    .unwrap();
    let one = feed
        .entries
        .iter()
        .find(|e| e.guid == "tag:atom.test,2022:one")
        .unwrap();
    assert!(
        one.html.contains("<strong>content</strong>"),
        "{}",
        one.html
    );
    assert!(!one.html.contains("Short summary"));
}

#[test]
fn atom_picks_the_alternate_link_not_replies_or_enclosures() {
    let feed = parse(
        &fixture("atom.xml"),
        &url("https://atom.test/blog/feed.atom"),
    )
    .unwrap();
    let one = feed
        .entries
        .iter()
        .find(|e| e.guid == "tag:atom.test,2022:one")
        .unwrap();
    assert_eq!(one.url, Some(url("https://atom.test/blog/posts/one")));
}

#[test]
fn atom_feed_level_author_and_site_link_are_inherited() {
    let feed = parse(
        &fixture("atom.xml"),
        &url("https://atom.test/blog/feed.atom"),
    )
    .unwrap();
    assert_eq!(feed.site_url, Some(url("https://atom.test/blog/")));
    let one = feed
        .entries
        .iter()
        .find(|e| e.guid == "tag:atom.test,2022:one")
        .unwrap();
    assert_eq!(one.author.as_deref(), Some("Eve Atom"));
    let two = feed
        .entries
        .iter()
        .find(|e| e.guid == "tag:atom.test,2022:two")
        .unwrap();
    assert_eq!(two.author.as_deref(), Some("Own Author"));
}

#[test]
fn atom_published_beats_updated_and_updated_is_the_fallback() {
    let feed = parse(
        &fixture("atom.xml"),
        &url("https://atom.test/blog/feed.atom"),
    )
    .unwrap();
    let one = feed
        .entries
        .iter()
        .find(|e| e.guid == "tag:atom.test,2022:one")
        .unwrap();
    assert_eq!(one.published_at, Some(1_651_712_523_000));
    let two = feed
        .entries
        .iter()
        .find(|e| e.guid == "tag:atom.test,2022:two")
        .unwrap();
    assert_eq!(two.published_at, Some(1_651_885_323_000));
}

#[test]
fn atom_titles_lose_their_markup_and_entities() {
    let feed = parse(
        &fixture("atom.xml"),
        &url("https://atom.test/blog/feed.atom"),
    )
    .unwrap();
    assert_eq!(feed.title.as_deref(), Some("Atom & Eve"));
    let two = feed
        .entries
        .iter()
        .find(|e| e.guid == "tag:atom.test,2022:two")
        .unwrap();
    assert_eq!(two.title, "An xhtml title");
}

#[test]
fn atom_plain_text_content_is_escaped_into_paragraphs() {
    let feed = parse(
        &fixture("atom.xml"),
        &url("https://atom.test/blog/feed.atom"),
    )
    .unwrap();
    let three = feed
        .entries
        .iter()
        .find(|e| e.guid == "tag:atom.test,2022:three")
        .unwrap();
    assert_eq!(
        three.html,
        "<p>Line one &lt;not a tag&gt;</p><p>Second paragraph</p>"
    );
}

#[test]
fn atom_xhtml_content_keeps_its_markup() {
    let feed = parse(
        &fixture("atom.xml"),
        &url("https://atom.test/blog/feed.atom"),
    )
    .unwrap();
    let two = feed
        .entries
        .iter()
        .find(|e| e.guid == "tag:atom.test,2022:two")
        .unwrap();
    assert!(two.html.contains("<em>xhtml</em>"), "{}", two.html);
}

#[test]
fn json_feed_is_read() {
    let feed = parse(
        &fixture("jsonfeed.json"),
        &url("https://json.test/feed.json"),
    )
    .unwrap();
    assert_eq!(feed.title.as_deref(), Some("Json Feed Example"));
    assert_eq!(feed.site_url, Some(url("https://json.test/")));
    let first = feed.entries.iter().find(|e| e.guid == "json-1").unwrap();
    assert!(first.html.contains("<b>json</b>"));
    assert_eq!(first.image, Some(url("https://json.test/img/1.png")));
    assert_eq!(first.published_at, Some(1_672_628_645_000));
}

#[test]
fn json_feed_text_only_items_become_paragraphs_and_get_a_derived_title() {
    let feed = parse(
        &fixture("jsonfeed.json"),
        &url("https://json.test/feed.json"),
    )
    .unwrap();
    let second = feed.entries.iter().find(|e| e.guid == "json-2").unwrap();
    assert!(
        second.html.contains("<p>Only text here</p>"),
        "{}",
        second.html
    );
    assert_eq!(second.title, "Only text here Second paragraph");
}

#[test]
fn markup_in_the_text_of_a_json_feed_says_nothing_about_the_feed() {
    let item = |id: usize, html: &str| format!(r#"{{"id":"{id}","content_html":"{html}"}}"#);
    let breaks = (0..300).map(|n| item(n, "one<br>two")).collect::<Vec<_>>();
    let php = (0..300)
        .map(|n| item(n, r"<p>one<\/p>"))
        .collect::<Vec<_>>();
    let header = [item(1, "<header><h1>Hello</h1></header><p>one</p>")];
    for (items, entries) in [(&breaks[..], 200), (&php[..], 200), (&header[..], 1)] {
        for start in ["", " \n", "\u{feff}", "\u{feff}\n"] {
            let feed = format!(
                r#"{start}{{"version":"https://jsonfeed.org/version/1.1","title":"t","items":[{}]}}"#,
                items.join(",")
            );
            assert_eq!(
                feed_at(&feed).entries.len(),
                entries,
                "{start:?} {}",
                items[0]
            );
        }
    }
}

#[test]
fn something_in_braces_that_is_no_feed_is_malformed_even_if_it_has_a_page_in_it() {
    let err = parse(br#"{"a":"<html>"}"#, &url("https://x.test/")).unwrap_err();
    assert!(matches!(err, FeedError::Malformed(_)), "{err}");
}

#[test]
fn a_web_page_is_reported_as_html_not_as_a_broken_feed() {
    let err = parse(&fixture("html_page.html"), &url("https://x.test/")).unwrap_err();
    assert!(matches!(err, FeedError::IsHtml), "{err}");
}

#[test]
fn a_page_without_a_doctype_is_still_html() {
    let err = parse(b"  <HTML><body>hi</body></HTML>", &url("https://x.test/")).unwrap_err();
    assert!(matches!(err, FeedError::IsHtml));
}

#[test]
fn a_feed_that_mentions_html_in_a_description_is_not_html() {
    let xml = rss(
        r#"<item><title>t</title><guid>g</guid><description>&lt;html&gt;&lt;body&gt;x&lt;/body&gt;&lt;/html&gt;</description></item>"#,
    );
    assert!(parse(xml.as_bytes(), &url("https://x.test/")).is_ok());
}

#[test]
fn garbage_is_malformed_not_a_panic() {
    for bytes in [
        &b""[..],
        b"hello",
        b"{",
        b"{\"a\":1}",
        b"<rss",
        b"<?xml",
        b"\xff\xfe\x00",
        b"<rss><channel><item>",
    ] {
        let _ = parse(bytes, &url("https://x.test/"));
    }
    assert!(matches!(
        parse(b"hello", &url("https://x.test/")),
        Err(FeedError::Malformed(_))
    ));
}

#[test]
fn a_latin1_feed_with_a_declaration_is_decoded() {
    let feed = parse(&fixture("latin1.xml"), &url("http://latin.test/rss")).unwrap();
    assert_eq!(feed.title.as_deref(), Some("Caf\u{e9} Latin"));
    assert_eq!(feed.entries[0].title, "Cr\u{e8}me br\u{fb}l\u{e9}e");
}

#[test]
fn a_feed_that_says_utf8_but_is_latin1_is_still_read() {
    let feed = parse(&fixture("liar_utf8.xml"), &url("http://liar.test/rss")).unwrap();
    assert_eq!(feed.entries.len(), 1);
    assert!(feed.entries[0].title.starts_with("Cr"));
}

#[test]
fn a_latin1_feed_without_a_declaration_is_still_read() {
    let feed = parse(&fixture("no_prolog_latin1.xml"), &url("http://np.test/rss")).unwrap();
    assert_eq!(feed.entries.len(), 1);
}

#[test]
fn a_utf16_feed_with_a_byte_order_mark_is_decoded() {
    let feed = parse(&fixture("utf16.xml"), &url("http://u16.test/rss")).unwrap();
    assert_eq!(feed.title.as_deref(), Some("Sixteen \u{4e2d}\u{6587}"));
}

#[test]
fn a_utf8_byte_order_mark_is_tolerated() {
    let mut bytes = vec![0xef, 0xbb, 0xbf];
    bytes.extend(rss(r#"<item><title>t</title><guid>g</guid></item>"#).as_bytes());
    assert_eq!(
        parse(&bytes, &url("https://x.test/"))
            .unwrap()
            .entries
            .len(),
        1
    );
}

#[test]
fn items_without_a_guid_use_their_link() {
    let xml = rss(r#"<item><title>t</title><link>https://example.test/a</link></item>"#);
    assert_eq!(feed_at(&xml).entries[0].guid, "https://example.test/a");
}

#[test]
fn items_with_neither_guid_nor_link_get_a_stable_digest_of_title_and_date() {
    let feed = parse(&fixture("noguid_nolink.xml"), &url("https://anon.test/rss")).unwrap();
    let again = parse(&fixture("noguid_nolink.xml"), &url("https://anon.test/rss")).unwrap();
    assert_eq!(feed, again);
    let guids: Vec<_> = feed.entries.iter().map(|e| e.guid.clone()).collect();
    assert!(guids.iter().all(|g| g.starts_with("doppio:")), "{guids:?}");
}

#[test]
fn two_items_with_the_same_title_on_different_dates_get_different_guids() {
    let feed = parse(&fixture("noguid_nolink.xml"), &url("https://anon.test/rss")).unwrap();
    let same: Vec<_> = feed
        .entries
        .iter()
        .filter(|e| e.title == "Same title")
        .collect();
    assert_eq!(same.len(), 2);
    assert_ne!(same[0].guid, same[1].guid);
}

#[test]
fn an_item_with_only_a_body_still_gets_a_guid_and_a_title_from_it() {
    let feed = parse(&fixture("noguid_nolink.xml"), &url("https://anon.test/rss")).unwrap();
    let bare = feed
        .entries
        .iter()
        .find(|e| e.html.contains("only this body"))
        .unwrap();
    assert!(bare.guid.starts_with("doppio:"));
    assert_eq!(bare.title, "No title, no date, no link, only this body");
}

#[test]
fn a_completely_empty_item_is_dropped() {
    let feed = parse(&fixture("noguid_nolink.xml"), &url("https://anon.test/rss")).unwrap();
    assert_eq!(feed.entries.len(), 3);
}

#[test]
fn non_http_item_links_are_dropped() {
    let feed = parse(
        &fixture("dangerous_links.xml"),
        &url("https://bad.test/rss"),
    )
    .unwrap();
    let by_guid = |g: &str| feed.entries.iter().find(|e| e.guid == g).unwrap();
    assert_eq!(by_guid("g1").url, None);
    assert_eq!(by_guid("g2").url, None);
    assert_eq!(by_guid("g3").url, Some(url("https://ok.test/a")));
    assert_eq!(by_guid("g4").url, Some(url("https://bad.test/up/there")));
}

#[test]
fn a_non_http_site_link_is_dropped() {
    let feed = parse(
        &fixture("dangerous_links.xml"),
        &url("https://bad.test/rss"),
    )
    .unwrap();
    assert_eq!(feed.site_url, None);
}

#[test]
fn a_javascript_guid_is_never_taken_as_the_url() {
    let xml =
        rss(r#"<item><title>t</title><guid isPermaLink="true">javascript:alert(1)</guid></item>"#);
    assert_eq!(feed_at(&xml).entries[0].url, None);
}

#[test]
fn titles_are_capped_at_500_characters_and_authors_at_200() {
    let xml = rss(&format!(
        r#"<item><title>{}</title><guid>g</guid><dc:creator xmlns:dc="http://purl.org/dc/elements/1.1/">{}</dc:creator></item>"#,
        "t".repeat(2000),
        "a".repeat(900)
    ));
    let entry = &feed_at(&xml).entries[0];
    assert_eq!(entry.title.chars().count(), 500);
    assert_eq!(entry.author.as_ref().unwrap().chars().count(), 200);
}

#[test]
fn capping_never_splits_a_character() {
    let xml = rss(&format!(
        r#"<item><title>{}</title><guid>g</guid></item>"#,
        "\u{1F600}".repeat(600)
    ));
    assert_eq!(feed_at(&xml).entries[0].title.chars().count(), 500);
}

#[test]
fn entities_in_titles_are_decoded_once_and_tags_are_removed() {
    let xml = rss(
        r#"<item><title>Tom &amp;amp; Jerry &lt;b&gt;bold&lt;/b&gt; &amp;#8217;s</title><guid>g</guid></item>"#,
    );
    assert_eq!(feed_at(&xml).entries[0].title, "Tom & Jerry bold \u{2019}s");
}

#[test]
fn a_title_that_is_plainly_less_than_stays() {
    let xml = rss(r#"<item><title>1 &lt; 2 and 3 &gt; 2</title><guid>g</guid></item>"#);
    assert_eq!(feed_at(&xml).entries[0].title, "1 < 2 and 3 > 2");
}

#[test]
fn a_title_keeps_what_only_looks_like_a_tag() {
    let title = |feed: &str| feed_at(feed).entries[0].title.clone();
    let expected = "Why Vec<T> beats </T> and Map<K, V> for <my-tag>";
    let escaped = "Why Vec&lt;T&gt; beats &lt;/T&gt; and Map&lt;K, V&gt; for &lt;my-tag&gt;";
    assert_eq!(
        title(&rss(&format!(
            "<item><title>{escaped}</title><guid>g</guid></item>"
        ))),
        expected
    );
    assert_eq!(
        title(&format!(
            r#"<feed xmlns="http://www.w3.org/2005/Atom"><entry><id>g</id><title type="text">{escaped}</title></entry></feed>"#
        )),
        expected
    );
    assert_eq!(
        title(&format!(
            r#"{{"version":"https://jsonfeed.org/version/1","title":"t","items":[{{"id":"g","title":"{expected}"}}]}}"#
        )),
        expected
    );
}

#[test]
fn an_author_loses_the_address_in_angle_brackets() {
    let xml = rss("<item><guid>g</guid><author>Jane Doe &lt;jane@site.test&gt;</author></item>");
    assert_eq!(feed_at(&xml).entries[0].author.as_deref(), Some("Jane Doe"));
}

#[test]
fn an_item_known_by_its_title_keeps_its_guid_when_the_title_is_read_better() {
    let guid = |title: &str| {
        let item = format!(
            "<item><title>{title}</title><pubDate>Mon, 07 Dec 2026 10:00:00 GMT</pubDate></item>"
        );
        feed_at(&rss(&item)).entries[0].guid.clone()
    };
    assert_eq!(guid("Why Vec&lt;T&gt; beats"), guid("Why Vec beats"));
}

#[test]
fn at_most_200_entries_are_kept_and_they_are_the_newest() {
    let items: String = (0..350)
        .map(|i| {
            format!(
                r#"<item><title>n{i}</title><guid>g{i}</guid><pubDate>{}</pubDate></item>"#,
                date(i)
            )
        })
        .collect();
    let feed = feed_at(&rss(&items));
    assert_eq!(feed.entries.len(), 200);
    assert_eq!(feed.entries[0].guid, "g349");
    assert_eq!(feed.entries[199].guid, "g150");
}

fn date(i: i64) -> String {
    let secs = 1_600_000_000 + i * 60;
    let days = secs / 86_400;
    let rem = secs % 86_400;
    let (y, m, d) = civil(days);
    format!(
        "{}, {d:02} {} {y} {:02}:{:02}:{:02} GMT",
        ["Thu", "Fri", "Sat", "Sun", "Mon", "Tue", "Wed"][(days % 7) as usize],
        MONTHS[(m - 1) as usize],
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

fn civil(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

#[test]
fn undated_entries_keep_feed_order_after_dated_ones() {
    let xml = rss(
        r#"<item><title>u1</title><guid>u1</guid></item><item><title>d</title><guid>d</guid><pubDate>Tue, 02 Mar 2021 10:00:00 GMT</pubDate></item><item><title>u2</title><guid>u2</guid></item>"#,
    );
    let guids: Vec<_> = feed_at(&xml).entries.into_iter().map(|e| e.guid).collect();
    assert_eq!(guids, ["d", "u1", "u2"]);
}

#[test]
fn a_repeated_guid_is_kept_once() {
    let xml = rss(
        r#"<item><title>a</title><guid>same</guid></item><item><title>b</title><guid>same</guid></item>"#,
    );
    let feed = feed_at(&xml);
    assert_eq!(feed.entries.len(), 1);
    assert_eq!(feed.entries[0].title, "a");
}

#[test]
fn script_in_a_body_is_passed_through_for_the_sanitizer_to_deal_with() {
    let xml = rss(
        r#"<item><title>t</title><guid>g</guid><description><![CDATA[<script>alert(1)</script><p>x</p>]]></description></item>"#,
    );
    assert!(feed_at(&xml).entries[0].html.contains("<p>x</p>"));
}

#[test]
fn a_feed_with_no_title_has_none() {
    let xml = r#"<?xml version="1.0"?><rss version="2.0"><channel><link>https://x.test/</link><description>d</description></channel></rss>"#;
    assert_eq!(feed_at(xml).title, None);
}

#[test]
fn a_feed_with_a_huge_nested_structure_is_refused_not_overflowed() {
    let depth = 100_000;
    let xml = format!(
        r#"<?xml version="1.0"?><rss version="2.0"><channel><title>t</title><item><title>x</title><guid>g</guid><description>{}{}</description></item></channel></rss>"#,
        "<a>".repeat(depth),
        "</a>".repeat(depth)
    );
    assert!(matches!(
        parse(xml.as_bytes(), &url("https://x.test/")),
        Err(FeedError::Malformed(_))
    ));
}

#[test]
fn deeply_nested_html_inside_cdata_is_not_counted_as_xml_nesting() {
    let deep = format!("{}x{}", "<div>".repeat(5000), "</div>".repeat(5000));
    let xml = rss(&format!(
        r#"<item><title>t</title><guid>g</guid><description><![CDATA[{deep}]]></description></item>"#
    ));
    assert_eq!(feed_at(&xml).entries.len(), 1);
}

#[test]
fn a_five_megabyte_feed_parses_in_reasonable_time() {
    let body = "word ".repeat(1000);
    let items: String = (0..1000)
        .map(|i| {
            format!(
                "<item><title>n{i}</title><guid>g{i}</guid><description>{body}</description></item>"
            )
        })
        .collect();
    let started = CpuTime::start();
    let feed = feed_at(&rss(&items));
    assert_eq!(feed.entries.len(), 200);
    assert!(
        started.elapsed().as_secs() < 20,
        "took {:?}",
        started.elapsed()
    );
}

#[test]
fn feed_discovery_finds_rss_atom_and_json_links_in_page_order() {
    let html = r#"<html><head>
<link rel="alternate" type="application/atom+xml" title="Atom" href="/atom.xml">
<link rel="alternate" type="application/rss+xml" title=" Main   feed " href="https://other.test/rss">
<link rel="alternate" type="application/feed+json" href="feed.json">
<link rel="stylesheet" href="/s.css">
<link rel="alternate" type="text/html" href="/fr/">
</head><body></body></html>"#;
    let found = discover(html, &url("https://site.test/blog/post"));
    let urls: Vec<_> = found.iter().map(|f| f.url.as_str()).collect();
    assert_eq!(
        urls,
        [
            "https://site.test/atom.xml",
            "https://other.test/rss",
            "https://site.test/blog/feed.json"
        ]
    );
    assert_eq!(found[1].title.as_deref(), Some("Main feed"));
    assert_eq!(found[2].title, None);
}

#[test]
fn discovery_matches_rel_and_type_case_insensitively_and_with_parameters() {
    let html = r#"<LINK REL="Alternate Feed" TYPE="Application/RSS+XML; charset=utf-8" HREF="/f">"#;
    assert_eq!(discover(html, &url("https://s.test/")).len(), 1);
}

#[test]
fn discovery_honours_a_base_element() {
    let html = r#"<head><base href="https://cdn.test/dir/"><link rel="alternate" type="application/rss+xml" href="f.xml"></head>"#;
    assert_eq!(
        discover(html, &url("https://s.test/")).first().unwrap().url,
        url("https://cdn.test/dir/f.xml")
    );
}

#[test]
fn discovery_drops_duplicates_and_unsafe_links() {
    let html = r#"<head>
<link rel="alternate" type="application/rss+xml" href="/f">
<link rel="alternate" type="application/atom+xml" href="/f">
<link rel="alternate" type="application/rss+xml" href="javascript:alert(1)">
<link rel="alternate" type="application/rss+xml" href="data:text/xml,x">
<link rel="alternate" type="application/rss+xml" href="">
</head>"#;
    let found = discover(html, &url("https://s.test/"));
    assert_eq!(found.len(), 1);
}

#[test]
fn discovery_on_a_page_with_no_feeds_finds_nothing() {
    assert!(discover("<html><body>nothing</body></html>", &url("https://s.test/")).is_empty());
    assert!(discover("", &url("https://s.test/")).is_empty());
}

#[test]
fn discovery_is_capped() {
    let links: String = (0..100)
        .map(|i| format!(r#"<link rel="alternate" type="application/rss+xml" href="/f{i}">"#))
        .collect();
    assert_eq!(discover(&links, &url("https://s.test/")).len(), 20);
}

#[test]
fn discovery_survives_five_megabytes_of_nesting() {
    let html = format!(
        "{}{}",
        "<div>".repeat(500_000),
        r#"<link rel="alternate" type="application/rss+xml" href="/f">"#
    );
    let started = CpuTime::start();
    let found = discover(&html, &url("https://s.test/"));
    assert_eq!(found.len(), 1);
    assert!(
        started.elapsed().as_secs() < 20,
        "took {:?}",
        started.elapsed()
    );
}
