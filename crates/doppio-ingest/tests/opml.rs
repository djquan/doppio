#![allow(clippy::unwrap_used)]

use doppio_ingest::opml::{Outline, parse, write};

fn outline(feed: &str, title: Option<&str>, site: Option<&str>, folder: Option<&str>) -> Outline {
    Outline {
        feed_url: feed.into(),
        site_url: site.map(Into::into),
        title: title.map(Into::into),
        folder: folder.map(Into::into),
    }
}

#[test]
fn a_flat_list_of_feeds_is_read_in_order() {
    let xml = r#"<?xml version="1.0"?>
<opml version="2.0"><head><title>x</title></head><body>
<outline type="rss" text="One" xmlUrl="https://one.test/feed" htmlUrl="https://one.test/"/>
<outline type="rss" text="Two" xmlUrl="https://two.test/feed"/>
</body></opml>"#;
    assert_eq!(
        parse(xml).unwrap(),
        vec![
            outline(
                "https://one.test/feed",
                Some("One"),
                Some("https://one.test/"),
                None
            ),
            outline("https://two.test/feed", Some("Two"), None, None),
        ]
    );
}

#[test]
fn feeds_inside_a_folder_carry_the_folder_name() {
    let xml = r#"<opml><body>
<outline text="Tech"><outline text="A" xmlUrl="https://a.test/f"/><outline text="B" xmlUrl="https://b.test/f"/></outline>
<outline text="C" xmlUrl="https://c.test/f"/>
</body></opml>"#;
    let got = parse(xml).unwrap();
    assert_eq!(got[0].folder.as_deref(), Some("Tech"));
    assert_eq!(got[1].folder.as_deref(), Some("Tech"));
    assert_eq!(got[2].folder, None);
}

#[test]
fn the_nearest_folder_wins_when_folders_nest() {
    let xml = r#"<opml><body>
<outline text="Outer"><outline text="Inner"><outline text="A" xmlUrl="https://a.test/f"/></outline>
<outline text="B" xmlUrl="https://b.test/f"/></outline>
</body></opml>"#;
    let got = parse(xml).unwrap();
    assert_eq!(got[0].folder.as_deref(), Some("Inner"));
    assert_eq!(got[1].folder.as_deref(), Some("Outer"));
}

#[test]
fn a_nameless_folder_falls_back_to_the_enclosing_one() {
    let xml = r#"<opml><body>
<outline text="Named"><outline><outline text="A" xmlUrl="https://a.test/f"/></outline></outline>
</body></opml>"#;
    assert_eq!(parse(xml).unwrap()[0].folder.as_deref(), Some("Named"));
}

#[test]
fn a_folder_closed_with_an_empty_element_does_not_leak() {
    let xml = r#"<opml><body>
<outline text="Empty"/>
<outline text="A" xmlUrl="https://a.test/f"/>
</body></opml>"#;
    assert_eq!(parse(xml).unwrap()[0].folder, None);
}

#[test]
fn title_beats_text_and_text_is_the_fallback() {
    let xml = r#"<opml><body>
<outline title="Title" text="Text" xmlUrl="https://a.test/f"/>
<outline text="Only text" xmlUrl="https://b.test/f"/>
<outline xmlUrl="https://c.test/f"/>
</body></opml>"#;
    let got = parse(xml).unwrap();
    assert_eq!(got[0].title.as_deref(), Some("Title"));
    assert_eq!(got[1].title.as_deref(), Some("Only text"));
    assert_eq!(got[2].title, None);
}

#[test]
fn attribute_names_are_case_insensitive() {
    let xml = r#"<OPML><BODY><OUTLINE TEXT="Shout" XMLURL="https://a.test/f" HTMLURL="https://a.test/"/>
<outline xmlurl="https://b.test/f" htmlurl="https://b.test/"/></BODY></OPML>"#;
    let got = parse(xml).unwrap();
    assert_eq!(got[0].feed_url, "https://a.test/f");
    assert_eq!(got[0].site_url.as_deref(), Some("https://a.test/"));
    assert_eq!(got[0].title.as_deref(), Some("Shout"));
    assert_eq!(got[1].feed_url, "https://b.test/f");
}

#[test]
fn entities_in_attributes_are_decoded() {
    let xml = r#"<opml><body><outline text="Tom &amp; Jerry &#8230; &quot;fun&quot; &#x1F600;" xmlUrl="https://a.test/f?a=1&amp;b=2"/></body></opml>"#;
    let got = parse(xml).unwrap();
    assert_eq!(
        got[0].title.as_deref(),
        Some("Tom & Jerry \u{2026} \"fun\" \u{1F600}")
    );
    assert_eq!(got[0].feed_url, "https://a.test/f?a=1&b=2");
}

#[test]
fn a_bare_ampersand_in_a_url_is_kept() {
    let xml = r#"<opml><body><outline text="x" xmlUrl="https://a.test/f?a=1&b=2"/></body></opml>"#;
    assert_eq!(parse(xml).unwrap()[0].feed_url, "https://a.test/f?a=1&b=2");
}

#[test]
fn external_entities_are_never_expanded() {
    let xml = r#"<?xml version="1.0"?>
<!DOCTYPE opml [<!ENTITY xxe SYSTEM "file:///etc/passwd"><!ENTITY big "AAAAAAAAAA">]>
<opml><body><outline text="&xxe;&big;" xmlUrl="https://a.test/f"/></body></opml>"#;
    let got = parse(xml).unwrap();
    let title = got[0].title.clone().unwrap();
    assert!(!title.contains("root:"), "{title}");
    assert!(!title.contains("AAAA"), "{title}");
}

#[test]
fn a_billion_laughs_document_stays_small() {
    let mut dtd = String::from("<!ENTITY a0 \"lol\">");
    for i in 1..10 {
        let prev = format!("&a{};", i - 1).repeat(10);
        dtd.push_str(&format!("<!ENTITY a{i} \"{prev}\">"));
    }
    let xml = format!(
        r#"<?xml version="1.0"?><!DOCTYPE opml [{dtd}]><opml><body><outline text="&a9;" xmlUrl="https://a.test/f"/></body></opml>"#
    );
    let got = parse(&xml).unwrap();
    assert!(got[0].title.as_deref().unwrap_or("").len() < 100);
}

#[test]
fn outlines_without_a_feed_url_are_not_feeds() {
    let xml = r#"<opml><body><outline text="Just text"/><outline text="Blank" xmlUrl="  "/></body></opml>"#;
    assert!(parse(xml).unwrap().is_empty());
}

#[test]
fn the_feed_url_is_trimmed_but_otherwise_left_alone() {
    let xml = "<opml><body><outline text=\"x\" xmlUrl=\"  javascript:alert(1)  \"/></body></opml>";
    assert_eq!(parse(xml).unwrap()[0].feed_url, "javascript:alert(1)");
}

#[test]
fn a_feed_outline_that_has_children_does_not_become_a_folder() {
    let xml = r#"<opml><body><outline text="F" xmlUrl="https://f.test/f"><outline text="G" xmlUrl="https://g.test/f"/></outline></body></opml>"#;
    let got = parse(xml).unwrap();
    assert_eq!(got.len(), 2);
    assert_eq!(got[1].folder, None);
}

#[test]
fn names_are_cut_at_200_characters() {
    let long = "\u{1f600}".repeat(300);
    let xml = format!(
        r#"<opml><outline text=" {long}"><outline title="{long}" xmlUrl="https://a.test/f"/></outline></opml>"#
    );
    let cut = "\u{1f600}".repeat(200);
    assert_eq!(
        parse(&xml).unwrap(),
        [outline("https://a.test/f", Some(&cut), None, Some(&cut))]
    );
}

#[test]
fn a_feed_outline_inside_a_folder_passes_the_folder_on() {
    let xml = r#"<opml><outline text="Tech"><outline xmlUrl="https://a.test/f"><outline><outline xmlUrl="https://b.test/f"/></outline></outline></outline><outline xmlUrl="https://c.test/f"/></opml>"#;
    let folders: Vec<_> = parse(xml).unwrap().into_iter().map(|o| o.folder).collect();
    assert_eq!(folders, [Some("Tech".into()), Some("Tech".into()), None]);
}

#[test]
fn a_file_may_have_5000_feeds_and_reading_stops_at_the_next() {
    let feeds = |n: usize| "<outline xmlUrl='https://a.test/f'/>".repeat(n);
    assert_eq!(
        parse(&format!("<opml>{}</opml>", feeds(5000)))
            .unwrap()
            .len(),
        5000
    );
    let err = parse(&format!("<opml>{}</broken", feeds(5001))).unwrap_err();
    assert_eq!(err.to_string(), "at most 5000 feeds in one file");
}

#[test]
fn a_page_of_html_is_not_opml() {
    assert!(parse("<html><body><p>hi</p></body></html>").is_err());
}

#[test]
fn an_empty_string_is_not_opml() {
    assert!(parse("").is_err());
}

#[test]
fn a_feed_is_not_opml() {
    assert!(parse(r#"<rss version="2.0"><channel><title>x</title></channel></rss>"#).is_err());
}

#[test]
fn an_opml_file_with_no_outlines_is_an_empty_list() {
    assert_eq!(parse("<opml><body/></opml>").unwrap(), vec![]);
}

#[test]
fn unclosed_tags_are_an_error_not_a_panic() {
    let _ = parse("<opml><body><outline text=\"x\" xmlUrl=\"https://a.test/f\"");
    let _ = parse("<opml><body><outline");
    let _ = parse("<<<<>>>>");
}

#[test]
fn a_deeply_nested_list_does_not_overflow_the_stack() {
    let depth = 200_000;
    let xml = format!(
        "<opml><body>{}<outline text=\"x\" xmlUrl=\"https://a.test/f\"/>{}</body></opml>",
        "<outline text=\"f\">".repeat(depth),
        "</outline>".repeat(depth)
    );
    let got = parse(&xml).unwrap();
    assert_eq!(got.len(), 1);
}

#[test]
fn a_utf8_byte_order_mark_is_tolerated() {
    let xml = "\u{feff}<?xml version=\"1.0\"?><opml><body><outline text=\"x\" xmlUrl=\"https://a.test/f\"/></body></opml>";
    assert_eq!(parse(xml).unwrap().len(), 1);
}

#[test]
fn writing_then_parsing_gives_the_same_outlines() {
    let list = vec![
        outline(
            "https://a.test/f",
            Some("A & B <ok>"),
            Some("https://a.test/"),
            None,
        ),
        outline(
            "https://b.test/f?x=1&y=\"2\"",
            Some("B"),
            None,
            Some("Tech \u{1F600}"),
        ),
        outline("https://c.test/f", Some("C"), None, Some("Tech \u{1F600}")),
        outline(
            "https://d.test/f",
            Some("D"),
            Some("https://d.test/"),
            Some("News"),
        ),
    ];
    let xml = write("My feeds", &list);
    assert_eq!(parse(&xml).unwrap(), list);
}

#[test]
fn writing_a_feed_without_a_title_round_trips_as_none() {
    let list = vec![outline("https://a.test/f", None, None, None)];
    assert_eq!(parse(&write("x", &list)).unwrap(), list);
}

#[test]
fn written_opml_escapes_markup_in_titles() {
    let xml = write(
        "<script>",
        &[outline(
            "https://a.test/f",
            Some("\"><script>alert(1)</script>"),
            None,
            None,
        )],
    );
    assert!(!xml.contains("<script>"), "{xml}");
}

#[test]
fn control_characters_never_reach_the_written_file() {
    let xml = write(
        "t\u{0}",
        &[outline(
            "https://a.test/f",
            Some("a\u{1}b\u{b}c"),
            None,
            None,
        )],
    );
    assert!(
        !xml.chars()
            .any(|c| c < ' ' && !matches!(c, '\n' | '\t' | '\r'))
    );
    assert_eq!(parse(&xml).unwrap()[0].title.as_deref(), Some("abc"));
}

#[test]
fn an_empty_list_writes_a_valid_empty_file() {
    let xml = write("none", &[]);
    assert_eq!(parse(&xml).unwrap(), vec![]);
}

#[test]
fn a_thousand_feeds_round_trip() {
    let list: Vec<Outline> = (0..1000)
        .map(|i| {
            outline(
                &format!("https://h{i}.test/f"),
                Some(&format!("Feed {i}")),
                None,
                (i % 2 == 0).then_some("Even"),
            )
        })
        .collect();
    let back = parse(&write("big", &list)).unwrap();
    assert_eq!(back.len(), 1000);
    let mut left = list.clone();
    let mut right = back;
    left.sort_by(|a, b| a.feed_url.cmp(&b.feed_url));
    right.sort_by(|a, b| a.feed_url.cmp(&b.feed_url));
    assert_eq!(left, right);
}
