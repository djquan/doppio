#![allow(clippy::unwrap_used)]

mod support;

use std::cell::RefCell;

use dom_query::Document;
use doppio_ingest::article::{Body, ImageRewriter, excerpt, excerpt_of, extract, sanitize};
use url::Url;

use support::CpuTime;

struct Proxy {
    seen: RefCell<Vec<String>>,
}

impl Proxy {
    fn new() -> Self {
        Proxy {
            seen: RefCell::new(Vec::new()),
        }
    }
}

impl ImageRewriter for Proxy {
    fn rewrite(&self, image: &Url) -> String {
        self.seen.borrow_mut().push(image.to_string());
        format!("/img/{}", image.as_str().replace(['/', ':'], "_"))
    }
}

fn base() -> Url {
    Url::parse("https://site.test/blog/post").unwrap()
}

fn clean(html: &str) -> Body {
    sanitize(html, Some(&base()), &Proxy::new())
}

fn read_fixture(path: &str) -> String {
    let full = format!("{}/tests/fixtures/{path}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read_to_string(&full).unwrap_or_else(|e| panic!("{full}: {e}"))
}

fn text_content(html: &str) -> String {
    Document::fragment(html).text().to_string()
}

const ALLOWED_TAGS: &[&str] = &[
    "html",
    "a",
    "abbr",
    "address",
    "article",
    "aside",
    "b",
    "bdi",
    "bdo",
    "blockquote",
    "br",
    "caption",
    "cite",
    "code",
    "col",
    "colgroup",
    "dd",
    "del",
    "details",
    "dfn",
    "div",
    "dl",
    "dt",
    "em",
    "figcaption",
    "figure",
    "footer",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "header",
    "hgroup",
    "hr",
    "i",
    "img",
    "ins",
    "kbd",
    "li",
    "main",
    "mark",
    "ol",
    "p",
    "pre",
    "q",
    "rp",
    "rt",
    "ruby",
    "s",
    "samp",
    "section",
    "small",
    "span",
    "strike",
    "strong",
    "sub",
    "summary",
    "sup",
    "table",
    "tbody",
    "td",
    "tfoot",
    "th",
    "thead",
    "time",
    "tr",
    "tt",
    "u",
    "ul",
    "var",
    "wbr",
];

const ALLOWED_ATTRS: &[&str] = &[
    "href", "rel", "src", "alt", "width", "height", "colspan", "rowspan", "scope", "span", "start",
    "reversed", "value", "datetime", "lang", "dir", "title",
];

/// Walks what a browser would build from `body.html` and fails on anything that could run or load.
fn assert_clean(body: &Body) {
    let doc = Document::fragment(body.html.as_str());
    for node in doc.select("*").nodes() {
        let name = node.node_name().unwrap().to_string();
        assert!(
            ALLOWED_TAGS.contains(&name.as_str()),
            "tag <{name}> survived in {}",
            body.html
        );
        for attr in node.attrs() {
            let attr_name = attr.name.local.to_string();
            let value = attr.value.to_string();
            assert!(
                ALLOWED_ATTRS.contains(&attr_name.as_str()),
                "attribute {attr_name} survived in {}",
                body.html
            );
            let lower = value.to_ascii_lowercase();
            if attr_name == "href" {
                assert!(
                    lower.starts_with("http://")
                        || lower.starts_with("https://")
                        || lower.starts_with("mailto:"),
                    "href {value} in {}",
                    body.html
                );
            }
            if attr_name == "src" {
                assert!(
                    name == "img" && value.starts_with("/img/"),
                    "src {value} on {name} in {}",
                    body.html
                );
            }
        }
        if name == "a" {
            assert_eq!(
                node.attr("rel").as_deref(),
                Some("noopener noreferrer"),
                "{}",
                body.html
            );
        }
    }
    assert_eq!(
        body.text,
        text_content(&body.html),
        "text differs from textContent of {}",
        body.html
    );
}

// ---- bodies a browser will also parse ----

fn body_fixtures() -> Vec<String> {
    let dir = format!("{}/tests/fixtures/bodies", env!("CARGO_MANIFEST_DIR"));
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .filter_map(|e| {
            e.ok()?
                .path()
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
        })
        .collect();
    names.sort();
    names.dedup();
    names
}

#[test]
fn every_body_fixture_has_the_canonical_text_its_sibling_file_says() {
    let names = body_fixtures();
    assert!(names.len() >= 10);
    for name in names {
        let html = read_fixture(&format!("bodies/{name}.html"));
        let txt = read_fixture(&format!("bodies/{name}.txt"));
        assert_eq!(text_content(&html), txt, "{name}");
    }
}

#[test]
fn sanitizing_a_stored_body_gives_the_same_html_and_text() {
    let not_stable = ["figure_with_image", "pre_leading_newline"];
    for name in body_fixtures()
        .iter()
        .filter(|n| !not_stable.contains(&n.as_str()))
    {
        let html = read_fixture(&format!("bodies/{name}.html"));
        let txt = read_fixture(&format!("bodies/{name}.txt"));
        let body = clean(&html);
        assert_eq!(body.html, html, "{name}");
        assert_eq!(body.text, txt, "{name}");
    }
}

#[test]
fn the_text_of_a_body_is_computed_from_the_html_that_is_returned() {
    let body = clean("<pre>\n\n\nthree newlines</pre><p>x</p>");
    assert_eq!(body.text, text_content(&body.html));
}

#[test]
fn a_newline_right_after_pre_is_dropped_the_way_a_browser_drops_it() {
    let body = clean("<pre>\nabc</pre>");
    assert_eq!(body.text, "abc");
    assert_eq!(text_content(&body.html), "abc");
}

#[test]
fn emoji_and_entities_survive_into_the_canonical_text() {
    let body = clean("<p>a&amp;b &#x1F600; &lt;tag&gt; caf&eacute;</p>");
    assert_eq!(body.text, "a&b \u{1F600} <tag> caf\u{e9}");
}

#[test]
fn the_word_count_counts_words_in_the_text() {
    assert_eq!(
        clean("<p>one two</p><p>three  four\nfive</p>").word_count,
        5
    );
    assert_eq!(
        clean("<h1>a</h1><p>b</p><ul><li>c</li><li>d</li></ul>").word_count,
        4
    );
    assert_eq!(clean("").word_count, 0);
}

#[test]
fn nested_tables_keep_their_text_in_order() {
    let body = clean("<table><tr><td>a<table><tr><td>b</td></tr></table>c</td></tr></table>");
    assert_eq!(body.text, "abc");
    assert!(body.html.matches("<table>").count() == 2);
}

// ---- what is kept ----

#[test]
fn structure_the_reader_needs_is_kept() {
    let html = concat!(
        "<h1>T</h1><h2>S</h2><p>p</p><blockquote>q</blockquote><pre><code>c</code></pre><ul><li>u</li></ul><ol start=\"3\"><li>o</li></ol>",
        "<table><thead><tr><th colspan=\"2\">h</th></tr></thead><tbody><tr><td>d</td><td>e</td></tr></tbody></table>",
        "<figure><figcaption>cap</figcaption></figure><details><summary>s</summary>d</details><hr>"
    );
    let body = clean(html);
    for tag in [
        "<h1>",
        "<h2>",
        "<blockquote>",
        "<pre>",
        "<code>",
        "<ul>",
        "<ol start=\"3\">",
        "<table>",
        "<thead>",
        "<th colspan=\"2\">",
        "<figure>",
        "<figcaption>",
        "<details>",
        "<summary>",
        "<hr>",
    ] {
        assert!(body.html.contains(tag), "{tag} missing from {}", body.html);
    }
    assert_clean(&body);
}

#[test]
fn style_class_id_and_data_attributes_are_removed() {
    let body = clean(
        r#"<p style="color:red" class="x" id="y" data-a="1" aria-label="z" onclick="a()" lang="en">t</p>"#,
    );
    assert_eq!(body.html, r#"<p lang="en">t</p>"#);
}

#[test]
fn comments_are_removed() {
    assert_eq!(clean("<p>a<!-- secret -->b</p>").html, "<p>ab</p>");
}

#[test]
fn layout_tags_without_value_are_unwrapped_and_their_text_stays() {
    let body = clean("<nobr><font color=red>kept</font></nobr><span>s</span>");
    assert_eq!(body.html, "kept<span>s</span>");
}

#[test]
fn blocks_that_are_not_kept_still_keep_their_words_apart() {
    for tag in ["center", "nav", "form", "fieldset", "search"] {
        let body = clean(&format!("<{tag}>One</{tag}><{tag}>Two</{tag}>"));
        assert_eq!(body.html, "<div>One</div><div>Two</div>", "{tag}");
        assert_eq!(body.word_count, 2, "{tag}");
    }
    for tag in ["menu", "dir"] {
        let body = clean(&format!("<{tag}><li>One</li><li>Two</li></{tag}>"));
        assert_eq!(body.html, "<ul><li>One</li><li>Two</li></ul>", "{tag}");
    }
    let table = clean("<table><form><tr><td>x</td></tr></form></table>");
    assert_eq!(
        table.html,
        "<table><tbody><tr><td>x</td></tr></tbody></table>"
    );
}

#[test]
fn a_body_never_starts_with_a_byte_order_mark() {
    for html in [
        "\u{feff}One",
        "\u{feff}\u{feff}<p>One</p>",
        "<nobr>\u{feff}One</nobr>",
    ] {
        let body = clean(html);
        assert!(!body.html.starts_with('\u{feff}'), "{html:?}");
        assert_eq!(body.text, "One", "{html:?}");
    }
}

#[test]
fn form_controls_are_removed_but_prose_around_them_stays() {
    let body = clean(
        r#"<form action="/x"><label>Name</label><input name="a" value="v"><select><option>opt</option></select><button>Subscribe now</button><textarea>draft</textarea><p>The article text.</p></form>"#,
    );
    assert_eq!(body.text.trim(), "NameThe article text.");
    assert!(
        !body.html.contains("<form")
            && !body.html.contains("<input")
            && !body.html.contains("<button")
    );
}

#[test]
fn svg_math_canvas_audio_and_video_are_removed_with_their_content() {
    let body = clean(
        "<p>a</p><svg><title>svgtitle</title><text>svgtext</text></svg><math><mi>mathtext</mi></math><canvas>fallback</canvas><video src=x>videofallback</video><audio>audiofallback</audio><p>b</p>",
    );
    assert_eq!(body.text, "ab");
}

#[test]
fn script_and_style_content_never_reaches_the_text() {
    let body =
        clean("<p>a</p><script>var secret = 1;</script><style>.x{color:red}</style><p>b</p>");
    assert_eq!(body.text, "ab");
}

#[test]
fn a_full_html_document_is_reduced_to_its_body() {
    let body = clean(
        "<!DOCTYPE html><html><head><title>T</title><meta charset=utf-8></head><body><p>x</p></body></html>",
    );
    assert_eq!(body.html, "<p>x</p>");
}

// ---- links ----

#[test]
fn relative_links_become_absolute_against_the_base() {
    let body = clean(
        r#"<a href="/a">1</a><a href="b">2</a><a href="../c?x=1&amp;y=2#f">3</a><a href="//other.test/d">4</a>"#,
    );
    assert!(
        body.html.contains(r#"href="https://site.test/a""#),
        "{}",
        body.html
    );
    assert!(body.html.contains(r#"href="https://site.test/blog/b""#));
    assert!(
        body.html
            .contains(r#"href="https://site.test/c?x=1&amp;y=2#f""#)
    );
    assert!(body.html.contains(r#"href="https://other.test/d""#));
    assert_clean(&body);
}

#[test]
fn every_link_gets_noopener_noreferrer_whatever_it_had_before() {
    let body = clean(
        r#"<a href="https://x.test" rel="opener" target="_blank">x</a><a href="https://y.test">y</a>"#,
    );
    assert_eq!(body.html.matches(r#"rel="noopener noreferrer""#).count(), 2);
    assert!(!body.html.contains("target"));
    assert!(!body.html.contains("opener\""));
}

#[test]
fn mailto_links_are_kept() {
    let body = clean(r#"<a href="mailto:a@b.test">mail</a>"#);
    assert!(body.html.contains(r#"href="mailto:a@b.test""#));
}

#[test]
fn links_with_other_schemes_lose_the_anchor_and_keep_the_text() {
    for href in [
        "javascript:alert(1)",
        "data:text/html,<b>x</b>",
        "ftp://x.test/f",
        "file:///etc/passwd",
        "tel:+15551234",
        "blob:https://x.test/uuid",
        "vbscript:msgbox(1)",
        "about:blank",
    ] {
        let body = clean(&format!(r#"<p><a href="{href}">label</a></p>"#));
        assert_eq!(body.html, "<p>label</p>", "{href}");
    }
}

#[test]
fn obfuscated_javascript_urls_are_refused() {
    for href in [
        " javascript:alert(1)",
        "JaVaScRiPt:alert(1)",
        "java\tscript:alert(1)",
        "java\nscript:alert(1)",
        "&#106;avascript:alert(1)",
        "&#x6A;avascript&#58;alert(1)",
        "\u{1}javascript:alert(1)",
        "javascript&colon;alert(1)",
    ] {
        let body = clean(&format!(r#"<a href="{href}">x</a>"#));
        assert_clean(&body);
        assert!(!body.html.contains("<a"), "{href:?} gave {}", body.html);
    }
}

#[test]
fn an_anchor_with_no_href_is_unwrapped() {
    assert_eq!(clean(r##"<a name="top">t</a><a>u</a>"##).html, "tu");
}

#[test]
fn without_a_base_only_absolute_links_survive() {
    let body = sanitize(
        r#"<a href="/rel">r</a><a href="https://abs.test/x">a</a>"#,
        None,
        &Proxy::new(),
    );
    assert!(!body.html.contains("/rel"));
    assert!(body.html.contains(r#"href="https://abs.test/x""#));
}

#[test]
fn a_fragment_only_link_points_at_the_base_page() {
    let body = clean(r##"<a href="#note">n</a>"##);
    assert!(
        body.html
            .contains(r#"href="https://site.test/blog/post#note""#),
        "{}",
        body.html
    );
}

// ---- images ----

fn images_of(html: &str) -> (Body, Vec<String>) {
    let proxy = Proxy::new();
    let body = sanitize(html, Some(&base()), &proxy);
    let seen = proxy.seen.into_inner();
    (body, seen)
}

#[test]
fn an_image_is_loaded_through_the_rewriter_with_its_absolute_address() {
    let (body, seen) = images_of(r#"<img src="/media/a.png" alt="A" title="T">"#);
    assert_eq!(seen, ["https://site.test/media/a.png"]);
    assert_eq!(
        body.html,
        r#"<img src="/img/https___site.test_media_a.png" alt="A" title="T">"#
    );
    assert_clean(&body);
}

#[test]
fn a_data_src_is_used_when_src_is_a_placeholder_data_uri() {
    let (body, seen) = images_of(
        r#"<img src="data:image/gif;base64,R0lGODlhAQABAAAAACw=" data-src="https://cdn.test/real.jpg">"#,
    );
    assert_eq!(seen, ["https://cdn.test/real.jpg"]);
    assert!(body.html.contains("/img/https___cdn.test_real.jpg"));
}

#[test]
fn a_data_src_is_used_when_src_looks_like_a_placeholder_file() {
    let (_, seen) = images_of(r#"<img src="/img/placeholder.gif" data-src="/real/one.jpg">"#);
    assert_eq!(seen, ["https://site.test/real/one.jpg"]);
}

#[test]
fn a_real_src_wins_over_a_lazy_attribute() {
    let (_, seen) = images_of(r#"<img src="/real.jpg" data-src="/other.jpg">"#);
    assert_eq!(seen, ["https://site.test/real.jpg"]);
}

#[test]
fn other_lazy_load_attributes_are_understood() {
    for attr in [
        "data-lazy-src",
        "data-original",
        "data-actualsrc",
        "data-hi-res-src",
    ] {
        let (_, seen) = images_of(&format!(r#"<img src="" {attr}="/lazy.jpg">"#));
        assert_eq!(seen, ["https://site.test/lazy.jpg"], "{attr}");
    }
}

#[test]
fn a_lazy_address_may_have_spaces_and_may_be_a_list_of_candidates() {
    for (value, expected) in [
        ("/img/my photo.jpg", "https://site.test/img/my%20photo.jpg"),
        (
            "/w_800,h_600/a b.jpg",
            "https://site.test/w_800,h_600/a%20b.jpg",
        ),
        (
            "/small.jpg 400w, /large.jpg 900w",
            "https://site.test/large.jpg",
        ),
        ("/one.jpg 1x, /two.jpg", "https://site.test/one.jpg"),
    ] {
        let (_, seen) = images_of(&format!(r#"<img src="" data-src="{value}">"#));
        assert_eq!(seen, [expected], "{value}");
    }
}

#[test]
fn an_image_with_only_a_srcset_gets_a_real_src() {
    let (body, seen) =
        images_of(r#"<img srcset="/a-400.jpg 400w, /a-900.jpg 900w, /a-2400.jpg 2400w">"#);
    assert_eq!(seen, ["https://site.test/a-900.jpg"]);
    assert!(!body.html.contains("srcset"));
}

#[test]
fn a_density_srcset_prefers_double_density() {
    let (_, seen) = images_of(r#"<img data-srcset="/a.jpg 1x, /a2.jpg 2x, /a3.jpg 3x">"#);
    assert_eq!(seen, ["https://site.test/a2.jpg"]);
}

#[test]
fn a_srcset_url_with_commas_is_not_split() {
    let (_, seen) =
        images_of(r#"<img srcset="/cdn/w_400,h_300/a.jpg 400w, /cdn/w_900,h_700/a.jpg 900w">"#);
    assert_eq!(seen, ["https://site.test/cdn/w_900,h_700/a.jpg"]);
}

#[test]
fn a_picture_with_only_source_elements_yields_an_image() {
    let (body, seen) = images_of(
        r#"<picture><source srcset="/a.webp 1x" type="image/webp"><img alt="x"></picture>"#,
    );
    assert_eq!(seen, ["https://site.test/a.webp"]);
    assert!(!body.html.contains("picture") && !body.html.contains("source"));
}

#[test]
fn the_real_image_inside_noscript_replaces_a_lazy_placeholder() {
    let (body, seen) = images_of(
        r#"<p><img class="lazy" src="/blank.gif"><noscript><img src="/photo.jpg"></noscript></p>"#,
    );
    assert_eq!(seen, ["https://site.test/photo.jpg"]);
    assert_eq!(body.html.matches("<img").count(), 1);
}

#[test]
fn noscript_without_an_image_is_dropped() {
    assert_eq!(
        clean("<p>a</p><noscript>Please enable JavaScript</noscript>").text,
        "a"
    );
}

#[test]
fn tracking_pixels_are_dropped_without_calling_the_rewriter() {
    for tag in [
        r#"<img src="https://t.test/p.gif" width="1" height="1">"#,
        r#"<img src="https://t.test/p.gif" width="1px" height="1px">"#,
        r#"<img src="https://t.test/p.gif" width="0" height="0">"#,
        r#"<img src="https://t.test/p.gif" height="1">"#,
        r#"<img src="https://t.test/p.gif" width="1">"#,
        r#"<img src="https://t.test/p.gif" style="display: none">"#,
        r#"<img src="https://t.test/p.gif" hidden>"#,
        r#"<img src="https://t.test/p.gif" style="/* beacon */ display:none">"#,
        r#"<img src="https://t.test/p.gif" style="visibility: /* email */ hidden ! important">"#,
    ] {
        let (body, seen) = images_of(tag);
        assert!(seen.is_empty(), "{tag}");
        assert_eq!(body.html, "", "{tag}");
    }
}

#[test]
fn a_thin_divider_image_is_not_a_pixel() {
    let (body, seen) = images_of(r#"<img src="/line.png" width="600" height="1">"#);
    assert_eq!(seen.len(), 1, "{}", body.html);
}

#[test]
fn an_image_with_no_usable_source_is_removed() {
    for tag in [
        r#"<img>"#,
        r#"<img src="">"#,
        r#"<img src="data:image/png;base64,AAAA">"#,
        r#"<img src="javascript:alert(1)">"#,
        r#"<img src="blob:https://x.test/u">"#,
        r#"<img src="ftp://x.test/a.png">"#,
    ] {
        let (body, seen) = images_of(tag);
        assert_eq!(body.html, "", "{tag}");
        assert!(seen.is_empty());
    }
}

#[test]
fn no_remote_loading_attribute_survives_on_an_image() {
    let (body, _) = images_of(
        r##"<img src="/a.png" srcset="/b.png 2x" sizes="100vw" data-src="/c.png" data-srcset="/d.png" loading="lazy" decoding="async" longdesc="/e" lowsrc="/f" ismap usemap="#m" crossorigin="anonymous" referrerpolicy="no-referrer" fetchpriority="high" style="background:url(/g)" class="c" id="i" onerror="x()" onload="y()">"##,
    );
    assert_eq!(body.html, r#"<img src="/img/https___site.test_a.png">"#);
}

#[test]
fn width_and_height_are_kept_only_when_they_are_sane_numbers() {
    let (body, _) = images_of(r#"<img src="/a.png" width="640" height="360">"#);
    assert!(
        body.html.contains(r#"width="640" height="360""#),
        "{}",
        body.html
    );
    let (body, _) = images_of(r#"<img src="/a.png" width="99999999" height="abc">"#);
    assert!(
        !body.html.contains("width") && !body.html.contains("height"),
        "{}",
        body.html
    );
}

#[test]
fn without_a_base_a_relative_image_is_dropped() {
    let proxy = Proxy::new();
    let body = sanitize(
        r#"<img src="/a.png"><img src="https://x.test/b.png">"#,
        None,
        &proxy,
    );
    assert_eq!(proxy.seen.into_inner(), ["https://x.test/b.png"]);
    assert_eq!(body.html.matches("<img").count(), 1);
}

#[test]
fn a_protocol_relative_image_takes_the_scheme_of_the_base() {
    let (_, seen) = images_of(r#"<img src="//cdn.test/a.png">"#);
    assert_eq!(seen, ["https://cdn.test/a.png"]);
}

#[test]
fn an_attacker_cannot_smuggle_an_image_path_that_skips_the_rewriter() {
    let (body, seen) = images_of(r#"<img src="/img/https___evil.test_x.png">"#);
    assert_eq!(seen, ["https://site.test/img/https___evil.test_x.png"]);
    assert_clean(&body);
}

// ---- video iframes ----

#[test]
fn a_youtube_iframe_becomes_a_plain_link() {
    let body = clean(
        r#"<iframe width="560" src="https://www.youtube.com/embed/dQw4w9WgXcQ?rel=0" title="Never gonna" allowfullscreen></iframe>"#,
    );
    assert_eq!(
        body.html,
        r#"<a href="https://www.youtube.com/watch?v=dQw4w9WgXcQ" rel="noopener noreferrer">Never gonna</a>"#
    );
    assert_clean(&body);
}

#[test]
fn youtube_nocookie_and_protocol_relative_embeds_are_understood() {
    let body = clean(r#"<iframe src="//www.youtube-nocookie.com/embed/abcDEF_-123"></iframe>"#);
    assert!(
        body.html
            .contains(r#"href="https://www.youtube.com/watch?v=abcDEF_-123""#),
        "{}",
        body.html
    );
    assert!(body.text.contains("YouTube"));
}

#[test]
fn a_youtube_playlist_embed_links_to_the_playlist() {
    let body =
        clean(r#"<iframe src="https://www.youtube.com/embed/videoseries?list=PLabc123"></iframe>"#);
    assert!(
        body.html
            .contains(r#"href="https://www.youtube.com/playlist?list=PLabc123""#),
        "{}",
        body.html
    );
}

#[test]
fn a_vimeo_iframe_becomes_a_plain_link() {
    let body = clean(
        r#"<iframe src="https://player.vimeo.com/video/123456789?h=abc" title="My film"></iframe>"#,
    );
    assert!(
        body.html.contains(r#"href="https://vimeo.com/123456789""#),
        "{}",
        body.html
    );
    assert_eq!(body.text, "My film");
}

#[test]
fn a_video_title_cannot_inject_markup() {
    let body = clean(
        r#"<iframe src="https://www.youtube.com/embed/abcdefghijk" title='"><img src=x onerror=alert(1)>'></iframe>"#,
    );
    assert_clean(&body);
    assert!(
        body.text.contains("onerror"),
        "the title is text, not markup: {}",
        body.html
    );
}

#[test]
fn other_iframes_are_removed_entirely() {
    for tag in [
        r#"<iframe src="https://evil.test/x"></iframe>"#,
        r#"<iframe srcdoc="<script>alert(1)</script>"></iframe>"#,
        r#"<iframe src="javascript:alert(1)"></iframe>"#,
        r#"<iframe src="https://www.youtube.com.evil.test/embed/abcdefghijk"></iframe>"#,
        r#"<iframe src="https://evil.test/?u=https://www.youtube.com/embed/abcdefghijk"></iframe>"#,
        r#"<iframe src="https://www.youtube.com/embed/<script>"></iframe>"#,
        r#"<iframe>fallback text</iframe>"#,
    ] {
        assert_eq!(clean(tag).html, "", "{tag}");
    }
}

// ---- the XSS corpus ----

const XSS: &[&str] = &[
    "<script>alert(1)</script>",
    "<SCRIPT SRC=https://evil.test/x.js></SCRIPT>",
    "<img src=x onerror=alert(1)>",
    "<img src=\"x\" onerror=\"alert(1)\" onload=\"alert(2)\">",
    "<svg onload=alert(1)>",
    "<svg><script>alert(1)</script></svg>",
    "<svg><a xlink:href=\"javascript:alert(1)\"><text>x</text></a></svg>",
    "<svg><animate onbegin=alert(1) attributeName=x dur=1s>",
    "<svg><foreignObject><body xmlns=\"http://www.w3.org/1999/xhtml\"><script>alert(1)</script><p onclick=\"alert(2)\">c</p></body></foreignObject></svg>",
    "<math><mtext><table><mglyph><style><!--</style><img title=\"--&gt;&lt;img src=1 onerror=alert(1)&gt;\">",
    "<math><mi xlink:href=\"javascript:alert(1)\">x</mi></math>",
    "<math href=\"javascript:alert(1)\">x</math>",
    "<noscript><p title=\"</noscript><img src=x onerror=alert(1)>\">",
    "<form><math><mtext></form><form><mglyph><style></math><img src onerror=alert(1)>",
    "<svg></p><style><a id=\"</style><img src=1 onerror=alert(1)>\">",
    "<table><caption><svg><style><a title=\"</style><img src=x onerror=alert(1)>\">",
    "<xmp><p title=\"</xmp><img src=x onerror=alert(1)>\">",
    "<textarea><img src=x onerror=alert(1)></textarea>",
    "<title><img src=x onerror=alert(1)></title>",
    "<style><img src=x onerror=alert(1)></style>",
    "<iframe srcdoc=\"<script>alert(1)</script>\"></iframe>",
    "<iframe src=\"javascript:alert(1)\"></iframe>",
    "<object data=\"javascript:alert(1)\"></object>",
    "<embed src=\"javascript:alert(1)\">",
    "<applet code=x></applet>",
    "<base href=\"javascript:/a/-alert(1)///////\">",
    "<meta http-equiv=\"refresh\" content=\"0;url=javascript:alert(1)\">",
    "<link rel=stylesheet href=\"https://evil.test/x.css\">",
    "<div style=\"background:url(javascript:alert(1))\">x</div>",
    "<div style=\"width:expression(alert(1))\">x</div>",
    "<p onmouseover=\"alert(1)\">hover</p>",
    "<a href=\"javascript:alert(1)\">x</a>",
    "<a href=\"data:text/html;base64,PHNjcmlwdD5hbGVydCgxKTwvc2NyaXB0Pg==\">x</a>",
    "<a href=\"https://x.test\" onclick=\"alert(1)\" target=\"_blank\">x</a>",
    "<img src=\"javascript:alert(1)\">",
    "<img src=\"data:image/svg+xml,<svg onload=alert(1)>\">",
    "<img src=x:alert(alt) onerror=eval(src) alt=0>",
    "<form action=\"javascript:alert(1)\"><input type=submit></form>",
    "<button formaction=\"javascript:alert(1)\">x</button>",
    "<input autofocus onfocus=alert(1)>",
    "<details open ontoggle=alert(1)>x</details>",
    "<video><source onerror=alert(1)></video>",
    "<audio src=x onerror=alert(1)></audio>",
    "<marquee onstart=alert(1)>x</marquee>",
    "<body onload=alert(1)>x",
    "<isindex action=javascript:alert(1)>",
    "<!--><img src=x onerror=alert(1)>-->",
    "<!--[if IE]><img src=x onerror=alert(1)><![endif]-->",
    "<![CDATA[<img src=x onerror=alert(1)>]]>",
    "<?php echo 1; ?><img src=x onerror=alert(1)>",
    "<plaintext><img src=x onerror=alert(1)>",
    "<listing><img src=x onerror=alert(1)></listing>",
    "<template><img src=x onerror=alert(1)></template>",
    "<select><template><style></select><img src=x onerror=alert(1)></template></select>",
    "<a href=\"https://x.test\"><a href=\"javascript:alert(1)\">nested</a></a>",
    "<p id=\"a\" name=\"b\" class=\"c\"><b><i>mis</b>nested</i></p>",
    "<svg><desc><![CDATA[</desc><script>alert(1)</script>]]></svg>",
    "<math><annotation-xml encoding=\"text/html\"><script>alert(1)</script></annotation-xml></math>",
    "<scr<script>ipt>alert(1)</scr</script>ipt>",
    "<IMG SRC=&#x6A&#x61&#x76&#x61&#x73&#x63&#x72&#x69&#x70&#x74&#x3A&#x61&#x6C&#x65&#x72&#x74&#x28&#x31&#x29>",
    "<img src=`javascript:alert(1)`>",
    "<img/src=x/onerror=alert(1)>",
    "<a href=\"&#14;javascript:alert(1)\">x</a>",
    "<p title=\"\"><script>alert(1)</script>\">x</p>",
    "<a href=\"https://x.test/\" rel=\"opener\" ping=\"https://evil.test/ping\">x</a>",
    "<table background=\"javascript:alert(1)\"><tr><td background=\"https://evil.test/b.png\">x</td></tr></table>",
    "<blockquote cite=\"javascript:alert(1)\">x</blockquote>",
    "<q cite=\"https://evil.test/c\">x</q>",
    "<object><param name=src value=\"javascript:alert(1)\"></object>",
    "<frameset><frame src=\"javascript:alert(1)\"></frameset>",
    "<keygen autofocus onfocus=alert(1)>",
    "<dialog open onclose=alert(1)>x</dialog>",
    "<bgsound src=\"javascript:alert(1)\">",
    "<style>@import 'https://evil.test/x.css';</style><p>x</p>",
    "<p><style><p></style><img src=x onerror=alert(1)></p>",
];

#[test]
fn the_xss_corpus_leaves_nothing_that_can_run_or_load() {
    for payload in XSS {
        let (body, seen) = images_of(payload);
        assert_clean(&body);
        for url in seen {
            assert!(
                url.starts_with("http://") || url.starts_with("https://"),
                "{payload}: {url}"
            );
        }
    }
}

#[test]
fn the_xss_corpus_is_also_safe_inside_an_article_page() {
    for payload in XSS {
        let filler = "<p>Lorem ipsum dolor sit amet, consectetur adipiscing elit, sed do eiusmod tempor incididunt ut labore et dolore magna aliqua. </p>".repeat(8);
        let page = format!(
            "<html><head><title>t</title></head><body><article>{filler}{payload}{filler}</article></body></html>"
        );
        if let Some(article) = extract(&page, &base(), &Proxy::new()) {
            assert_clean(&article.body);
        }
    }
}

#[test]
fn sanitizing_twice_never_reintroduces_anything() {
    for payload in XSS {
        let once = clean(payload);
        let twice = clean(&once.html);
        assert_clean(&twice);
    }
}

#[test]
fn a_mutation_xss_payload_is_inert_after_the_browser_parses_it_again() {
    let body = clean(
        "<math><mtext><table><mglyph><style><!--</style><img title=\"--&gt;&lt;img src=1 onerror=alert(1)&gt;\">",
    );
    let reparsed = Document::fragment(Document::fragment(body.html.as_str()).inner_html());
    assert_eq!(reparsed.select("[onerror]").length(), 0);
    assert_eq!(reparsed.select("img").length(), 0, "{}", body.html);
}

// ---- hostile sizes ----

#[test]
fn deeply_nested_markup_is_flattened_not_overflowed() {
    for open in [
        "<div>",
        "<span>",
        "<b>",
        "<blockquote>",
        "<ul><li>",
        "<table><tr><td>",
        "<section><p>",
    ] {
        let html = format!("{}core text{}", open.repeat(400_000 / open.len()), "");
        let started = CpuTime::start();
        let body = clean(&html);
        assert!(body.text.contains("core text"), "{open}");
        assert!(
            started.elapsed().as_secs() < 30,
            "{open} took {:?}",
            started.elapsed()
        );
        let depth = body.html.matches(open.split('>').next().unwrap()).count();
        assert!(depth <= 400, "{open} kept {depth} levels");
    }
}

#[test]
fn a_five_megabyte_pathological_document_is_processed_in_linear_time() {
    let five = 5_000_000;
    let shapes = [
        format!(
            "{}x{}",
            "<div>".repeat(five / 11),
            "</div>".repeat(five / 11)
        ),
        "<a href=x><a href=y>".repeat(five / 20),
        "<table><b><tr><td>x</table>".repeat(five / 27),
        "<b><p>x</b>".repeat(five / 11),
        "<li>x".repeat(five / 5),
        "a&".repeat(five / 2),
        "<".repeat(five / 4),
    ];
    std::thread::scope(|threads| {
        for html in &shapes {
            threads.spawn(move || {
                let started = CpuTime::start();
                let body = clean(html);
                assert_eq!(body.text, text_content(&body.html));
                assert!(
                    started.elapsed().as_secs() < 60,
                    "{:?} took {:?}",
                    &html[..20],
                    started.elapsed()
                );
            });
        }
    });
}

#[test]
fn a_page_with_hundreds_of_thousands_of_elements_is_extracted_or_declined_without_hanging() {
    let page = format!(
        "<html><body><article>{}</article></body></html>",
        "<p>Some words in a paragraph here.</p>".repeat(140_000)
    );
    let started = CpuTime::start();
    let _ = extract(&page, &base(), &Proxy::new());
    assert!(
        started.elapsed().as_secs() < 60,
        "took {:?}",
        started.elapsed()
    );
}

#[test]
fn garbage_input_never_panics() {
    for input in [
        "",
        "<",
        "<<<>>>",
        "&",
        "&#xFFFFFFFF;",
        "&#0;",
        "\u{0}",
        "<a href=",
        "<img src=\"",
        "</p></p></div>",
        "\u{feff}<p>bom</p>",
        "<p>\u{ffff}</p>",
        "<!--",
        "<![CDATA[",
        "<svg",
        "<a href='\u{0}x'>",
    ] {
        let body = clean(input);
        assert_eq!(body.text, text_content(&body.html), "{input:?}");
        let _ = extract(input, &base(), &Proxy::new());
    }
}

// ---- excerpt ----

#[test]
fn a_short_text_is_its_own_excerpt_with_whitespace_collapsed() {
    assert_eq!(excerpt("  Hello \n\n  world\t!  "), "Hello world !");
}

#[test]
fn the_excerpt_of_a_body_keeps_its_paragraphs_apart() {
    let body = clean("<p>First paragraph.</p><p>Second paragraph.</p>");
    assert_eq!(body.text, "First paragraph.Second paragraph.");
    assert_eq!(excerpt_of(&body), "First paragraph. Second paragraph.");
}

#[test]
fn an_empty_text_has_an_empty_excerpt() {
    assert_eq!(excerpt(""), "");
    assert_eq!(excerpt("  \n "), "");
}

#[test]
fn a_long_text_is_cut_at_a_word_with_an_ellipsis() {
    let text = "word ".repeat(200);
    let e = excerpt(&text);
    assert!(e.ends_with('\u{2026}'));
    assert!(e.chars().count() <= 201, "{}", e.chars().count());
    assert!(e.trim_end_matches('\u{2026}').ends_with("word"));
}

#[test]
fn an_excerpt_never_splits_a_character() {
    let text = "\u{1F600}".repeat(500);
    let e = excerpt(&text);
    assert!(e.starts_with('\u{1F600}'));
    assert!(e.ends_with('\u{2026}'));
}

#[test]
fn a_long_unbroken_word_is_cut_hard() {
    let e = excerpt(&"x".repeat(1000));
    assert_eq!(e.chars().count(), 201);
}

// ---- whole pages ----

fn blog() -> doppio_ingest::article::Article {
    let page = read_fixture("pages/blog_post.html");
    extract(
        &page,
        &Url::parse("https://slowpour.test/2024/03/small-batches").unwrap(),
        &Proxy::new(),
    )
    .expect("an article")
}

#[test]
fn the_article_of_a_page_is_extracted_without_the_page_furniture() {
    let a = blog();
    assert!(a.body.text.contains("Small batches teach you more"));
    assert!(a.body.text.contains("What I would do differently"));
    for junk in [
        "Related posts",
        "Privacy",
        "All rights reserved",
        "Archive",
        "tracked",
        "injected",
        "display: none",
    ] {
        assert!(
            !a.body.text.contains(junk),
            "{junk} leaked into {:?}",
            a.body.text
        );
    }
}

#[test]
fn a_field_report_keeps_its_measurements_and_quotable_text() {
    use doppio_ingest::anchor::{locate, slice};

    let proxy = Proxy::new();
    let page = read_fixture("pages/field_report.html");
    let body = extract(&page, &base(), &proxy).unwrap().body;
    assert_clean(&body);
    assert_eq!(body.text, text_content(&body.html));
    for part in [
        "<figcaption>The new gauge at low water.</figcaption>",
        "<th>New pier</th>",
        "<td>06:00</td><td>41</td><td>58</td>",
        "<pre><code>if abs(old - new) &gt; 5:\n    check_mount()</code></pre>",
        "The bracket is bolted to the outside of the railing.",
    ] {
        assert!(body.html.contains(part), "missing {part} in {}", body.html);
    }
    assert_eq!(*proxy.seen.borrow(), ["https://site.test/photos/pier.jpg"]);
    for junk in ["Join the club", "Seasonal vacancies"] {
        assert!(!body.text.contains(junk));
    }
    let quote = "marked the new waterline with blue paint";
    let span = locate(&body.text, quote, "", "").unwrap();
    assert_eq!(slice(&body.text, span), Some(quote));
}

#[test]
fn page_metadata_is_read() {
    let a = blog();
    assert_eq!(a.title.as_deref(), Some("Notes on Brewing Small Batches"));
    assert_eq!(a.site_name.as_deref(), Some("The Slow Pour"));
    assert_eq!(a.author.as_deref(), Some("Mara Quill"));
    assert_eq!(
        a.image,
        Some(Url::parse("https://slowpour.test/media/hero.jpg").unwrap())
    );
    assert_eq!(a.published_at, Some(1_709_641_800_000));
}

#[test]
fn page_links_and_images_are_absolute_and_safe() {
    let a = blog();
    assert_clean(&a.body);
    assert!(
        a.body
            .html
            .contains(r#"href="https://slowpour.test/guides/scales""#),
        "{}",
        a.body.html
    );
    assert!(
        a.body
            .html
            .contains(r#"href="https://example.test/tools?id=7&amp;ref=blog""#)
    );
    assert!(
        a.body
            .html
            .contains("/img/https___slowpour.test_media_pot-1280.jpg")
            || a.body
                .html
                .contains("/img/https___slowpour.test_media_pot.jpg")
    );
    assert!(!a.body.html.contains("tracker.test"));
    assert!(!a.body.html.contains("srcset") && !a.body.html.contains("onerror"));
}

#[test]
fn the_excerpt_comes_from_the_body_text() {
    let a = blog();
    assert!(
        a.excerpt
            .contains("Mara Quill Small batches teach you more"),
        "{}",
        a.excerpt
    );
    assert_eq!(a.excerpt, excerpt_of(&a.body));
    assert!(a.excerpt.chars().count() <= 201);
}

#[test]
fn json_ld_supplies_author_site_date_and_image() {
    let page = read_fixture("pages/ld_json_article.html");
    let a = extract(
        &page,
        &Url::parse("https://harbor.test/news/lights").unwrap(),
        &Proxy::new(),
    )
    .expect("an article");
    assert_eq!(
        a.title.as_deref(),
        Some("Harbor lights return after repairs")
    );
    assert_eq!(a.author.as_deref(), Some("Ines Okafor"));
    assert_eq!(a.site_name.as_deref(), Some("Harbor Ledger"));
    assert_eq!(a.published_at, Some(1_700_438_400_000));
    assert_eq!(
        a.image,
        Some(Url::parse("https://cdn.example.test/lights.jpg").unwrap())
    );
    assert!(a.body.text.contains("lights along the old harbor wall"));
}

#[test]
fn a_login_page_has_no_article() {
    let page = read_fixture("pages/login_wall.html");
    assert!(extract(&page, &base(), &Proxy::new()).is_none());
}

#[test]
fn empty_and_non_html_input_has_no_article() {
    for input in [
        "",
        "   ",
        "{\"json\": true}",
        "just some words",
        "<html></html>",
        "\u{0}\u{1}\u{2}",
        "%PDF-1.4 binary",
    ] {
        assert!(
            extract(input, &base(), &Proxy::new()).is_none(),
            "{input:?}"
        );
    }
}

#[test]
fn a_page_whose_only_text_is_script_has_no_article() {
    let page = "<html><body><script>var a = 'a long long long long text ".to_string()
        + &"x".repeat(2000)
        + "';</script></body></html>";
    assert!(extract(&page, &base(), &Proxy::new()).is_none());
}

#[test]
fn a_date_only_publish_time_is_read_as_midnight_utc() {
    let page = r#"<html><head><meta property="article:published_time" content="2020-02-29"></head><body><article><p>PLACEHOLDER</p></article></body></html>"#
        .replace("PLACEHOLDER", &"Words in a sentence that is long enough to count as content. ".repeat(20));
    let a = extract(&page, &base(), &Proxy::new()).expect("an article");
    assert_eq!(a.published_at, Some(1_582_934_400_000));
}

#[test]
fn an_unreadable_publish_time_is_none() {
    for value in [
        "yesterday",
        "2020-13-01",
        "2020-02-30",
        "2020-02-29T25:00:00Z",
        "",
    ] {
        let page = format!(
            r#"<html><head><meta property="article:published_time" content="{value}"></head><body><article><p>{}</p></article></body></html>"#,
            "Words in a sentence that is long enough to count as content. ".repeat(20)
        );
        let a = extract(&page, &base(), &Proxy::new()).expect("an article");
        assert_eq!(a.published_at, None, "{value:?}");
    }
}

#[test]
fn a_publish_time_with_an_offset_and_fraction_is_converted_to_utc() {
    let page = format!(
        r#"<html><head><meta property="article:published_time" content="2021-01-01T00:30:00.250-05:00"></head><body><article><p>{}</p></article></body></html>"#,
        "Words in a sentence that is long enough to count as content. ".repeat(20)
    );
    let a = extract(&page, &base(), &Proxy::new()).expect("an article");
    assert_eq!(a.published_at, Some(1_609_479_000_250));
}

#[test]
fn a_hostile_image_meta_tag_is_not_taken_as_the_article_image() {
    for value in [
        "javascript:alert(1)",
        "data:image/png;base64,AAAA",
        "ftp://x.test/a.png",
    ] {
        let page = format!(
            r#"<html><head><meta property="og:image" content="{value}"></head><body><article><p>{}</p></article></body></html>"#,
            "Words in a sentence that is long enough to count as content. ".repeat(20)
        );
        let a = extract(&page, &base(), &Proxy::new()).expect("an article");
        assert_eq!(a.image, None, "{value}");
    }
}

#[test]
fn a_very_long_title_and_author_are_capped() {
    let page = format!(
        r#"<html><head><title>{}</title><meta name="author" content="{}"></head><body><article><p>{}</p></article></body></html>"#,
        "T".repeat(3000),
        "A".repeat(3000),
        "Words in a sentence that is long enough to count as content. ".repeat(20)
    );
    let a = extract(&page, &base(), &Proxy::new()).expect("an article");
    assert!(a.title.as_ref().unwrap().chars().count() <= 500);
    assert!(a.author.as_ref().unwrap().chars().count() <= 200);
}

#[test]
fn the_canonical_text_of_an_extracted_article_is_locatable_by_anchor() {
    use doppio_ingest::anchor::{context, locate, slice};
    let a = blog();
    let quote = "a kitchen scale that reads to the gram";
    let span = locate(&a.body.text, quote, "", "")
        .or_else(|| {
            locate(
                &a.body.text,
                "A kitchen scale that reads to the gram",
                "",
                "",
            )
        })
        .unwrap();
    assert_eq!(slice(&a.body.text, span).unwrap().to_lowercase(), quote);
    let (prefix, suffix) = context(&a.body.text, span);
    assert_eq!(
        locate(
            &a.body.text,
            slice(&a.body.text, span).unwrap(),
            &prefix,
            &suffix
        ),
        Some(span)
    );
}

#[test]
fn lazy_photos_replace_blank_frames_and_picture_placeholders() {
    for tag in [
        r#"<img src="about:blank" data-src="/coast.jpg">"#,
        r#"<img src="ABOUT:blank" data-srcset="/coast.jpg 900w">"#,
        r#"<picture><source srcset="/coast.jpg 900w"><img src="/blank.gif"></picture>"#,
        r#"<picture><source data-lazy-srcset="/coast.jpg 900w"><img src="about:blank"></picture>"#,
    ] {
        let (body, seen) = images_of(tag);
        assert_eq!(seen, ["https://site.test/coast.jpg"], "{tag}");
        assert_clean(&body);
    }
}

#[test]
fn a_tracking_fallback_does_not_erase_the_preceding_photo() {
    let (body, seen) = images_of(
        r#"<img src="/shore.jpg" alt="Shore"><noscript><img src="/measure" width="1" height="1"></noscript>"#,
    );
    assert_eq!(seen, ["https://site.test/shore.jpg"]);
    assert!(body.html.contains("Shore"));
    assert_clean(&body);
}

#[test]
fn hidden_images_are_not_requested_when_the_style_spans_lines() {
    let (_, seen) = images_of(
        "<img src='/measure' style='display:\n none !important'><img src='/pixel' style='visibility:\thidden'>",
    );
    assert!(seen.is_empty());
}

#[test]
fn hiding_the_back_face_of_a_photo_keeps_the_front_visible() {
    let (body, seen) = images_of(
        r#"<img src="/bridge.jpg" style="backface-visibility: hidden">
           <img src="/river.jpg" style="-webkit-backface-visibility:hidden">
           <img src="/counter" style="backface-visibility:hidden; VISIBILITY: hidden !important">
           <img src="/hidden" style="content-visibility: hidden">"#,
    );
    assert_eq!(
        seen,
        [
            "https://site.test/bridge.jpg",
            "https://site.test/river.jpg"
        ]
    );
    assert_clean(&body);
}

#[test]
fn a_noscript_copy_does_not_erase_a_photos_description() {
    for attrs in [r#"alt="""#, "hidden", r#"width="1" height="1""#] {
        let (body, seen) = images_of(&format!(
            r#"<img src="/pier.jpg" alt="Pier at sunset"><noscript><img src="/pier.jpg" {attrs}></noscript>"#,
        ));
        assert_eq!(seen, ["https://site.test/pier.jpg"], "{attrs}");
        assert!(body.html.contains("Pier at sunset"), "{attrs}");
        assert_clean(&body);
    }
}

#[test]
fn a_photo_and_its_noscript_copy_appear_only_once() {
    let (body, seen) =
        images_of(r#"<img src="/pier.jpg"><noscript><img src="/pier.jpg" alt="Pier"></noscript>"#);
    assert_eq!(seen, ["https://site.test/pier.jpg"]);
    assert!(body.html.contains("Pier"));
}

#[test]
fn a_lazy_photo_survives_an_unrelated_noscript_counter() {
    let (_, seen) = images_of(
        r#"<img src="/blank.gif" data-src="/bay.jpg"><noscript><img src="/counter" width="1"></noscript>"#,
    );
    assert_eq!(seen, ["https://site.test/bay.jpg"]);
}
