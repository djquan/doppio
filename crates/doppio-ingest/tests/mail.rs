#![allow(clippy::unwrap_used)]

use doppio_ingest::article::ImageRewriter;
use doppio_ingest::mail::{Mail, read, read_text};
use url::Url;

struct Proxy;

impl ImageRewriter for Proxy {
    fn rewrite(&self, image: &Url) -> String {
        format!("/img/{image}")
    }
}

fn path(name: &str) -> String {
    format!("{}/tests/fixtures/mails/{name}", env!("CARGO_MANIFEST_DIR"))
}

fn raw(name: &str) -> Vec<u8> {
    std::fs::read(path(name)).unwrap()
}

fn mail(name: &str) -> Mail {
    read(&raw(name), &Proxy).unwrap()
}

/// The body with one block on a line, to compare and to read.
fn lines(mail: &Mail) -> String {
    let mut html = mail.body.html.clone();
    for end in [
        "</p>",
        "</h1>",
        "</h2>",
        "</h3>",
        "</tr>",
        "</li>",
        "</figure>",
        "</pre>",
        "</table>",
        "</ul>",
        "</ol>",
        "</blockquote>",
        "<hr>",
    ] {
        html = html.replace(end, &format!("{end}\n"));
    }
    html
}

fn reads_as_expected(name: &str) {
    let expected = std::fs::read_to_string(path(&format!("{name}.html"))).unwrap();
    assert_eq!(lines(&mail(&format!("{name}.eml"))), expected, "{name}");
}

/// The body of a mail that is only this HTML.
fn html(html: &str) -> String {
    of_html(html).map_or_else(String::new, |mail| mail.body.html)
}

fn of_html(html: &str) -> Option<Mail> {
    let raw = format!(
        "From: a@b.example\r\nSubject: A subject\r\nContent-Type: text/html; charset=utf-8\r\n\r\n{html}"
    );
    read(raw.as_bytes(), &Proxy)
}

fn text(body: &str) -> String {
    let raw = format!("From: a@b.example\r\nSubject: A subject\r\n\r\n{body}");
    read(raw.as_bytes(), &Proxy).unwrap().body.html
}

const LONG: &str =
    "This is a paragraph that is long enough to be what a reader came for, and then some.";

#[test]
fn a_substack_mail_reads_as_the_post() {
    reads_as_expected("substack");
}

#[test]
fn a_mailchimp_mail_reads_as_an_article_with_its_real_table() {
    reads_as_expected("mailchimp");
}

#[test]
fn a_beehiiv_mail_reads_as_an_article_with_its_lists_and_real_table() {
    reads_as_expected("beehiiv");
}

#[test]
fn a_technical_newsletter_keeps_the_table_and_the_spacing_in_its_code() {
    reads_as_expected("field_notes");
}

#[test]
fn plain_text_wrapped_by_hand_reads_as_paragraphs() {
    reads_as_expected("plain_wrapped");
}

#[test]
fn flowed_plain_text_joins_its_soft_lines_and_keeps_the_others() {
    reads_as_expected("plain_flowed");
}

#[test]
fn a_base64_mail_labelled_latin1_keeps_its_windows_1252_letters() {
    reads_as_expected("latin1_base64");
}

#[test]
fn a_shift_jis_mail_is_read() {
    reads_as_expected("shift_jis");
}

#[test]
fn a_company_mail_reads_in_one_column_without_its_inline_logo_and_attachment() {
    reads_as_expected("company_no_message_id");
}

#[test]
fn a_mail_that_breaks_the_rules_is_still_read() {
    reads_as_expected("malformed");
}

#[test]
fn a_hostile_mail_is_reduced_to_its_text() {
    reads_as_expected("hostile");
}

#[test]
fn the_head_of_a_mail_says_who_sent_it_and_when_and_where_it_is_on_the_web() {
    let head = |name: &str| {
        let mail = mail(name);
        (
            mail.message_id.unwrap_or_default(),
            mail.sender.unwrap_or_default(),
            mail.sender_name.unwrap_or_default(),
            mail.title,
            mail.sent_at.unwrap_or_default(),
            mail.url.map(String::from).unwrap_or_default(),
        )
    };
    let owned = |a: &str, b: &str, c: &str, d: &str, e: i64, f: &str| {
        (a.into(), b.into(), c.into(), d.into(), e, f.into())
    };
    assert_eq!(
        head("substack.eml"),
        owned(
            "20261204070158.3.a91f22c0b1d5e3b7@mg1.substack.com",
            "spans@substack.com",
            "Ines Marlow from Spans",
            "The bridge that would not stand still",
            1_796_367_718_000,
            "https://open.substack.com/pub/spans/p/the-bridge-that-would-not?utm_source=post-email-title&publication_id=48213&post_id=17755&isFreemail=true&r=1x2y3",
        )
    );
    assert_eq!(
        head("mailchimp.eml"),
        owned(
            "9f8e7d6c5b.0c1d2e3f4a.20261201090001.1a2b3c4d5e.77aa88bb@mail7.atl111.rsgsv.net",
            "hello@hollowaybread.example",
            "Holloway Bread Club",
            "Winter hours, a new oven \u{1f35e}",
            1_796_115_603_000,
            "https://us7.campaign-archive.com/?e=0c1d2e3f4a&u=9f8e7d6c5b&id=1a2b3c4d5e",
        )
    );
    assert_eq!(
        head("latin1_base64.eml"),
        owned(
            "2026-49.stadtblatt@stadtblatt.example",
            "newsletter@stadtblatt.example",
            "Stadtblatt f\u{fc}r M\u{fc}nster",
            "\u{dc}ber Nacht: 30 cm Schnee",
            1_796_185_800_000,
            "https://www.stadtblatt.example/newsletter/2026-49",
        )
    );
    assert_eq!(
        head("shift_jis.eml"),
        owned(
            "204@kissa.example",
            "tayori@kissa.example",
            "\u{55ab}\u{8336}\u{5e97}\u{3060}\u{3088}\u{308a}",
            "\u{55ab}\u{8336}\u{5e97}\u{3060}\u{3088}\u{308a} \u{7b2c}204\u{53f7}",
            1_795_748_400_000,
            "https://kissa.example/mail/204",
        )
    );
    assert_eq!(
        head("malformed.eml"),
        owned(
            "",
            "tuesday@club.example",
            "Tuesday Club",
            "Minutes, mostly caf\u{e9} talk",
            0,
            ""
        )
    );
    assert_eq!(mail("company_no_message_id.eml").message_id, None);
}

#[test]
fn a_name_and_a_subject_cannot_turn_the_text_around_them() {
    let mail = mail("hostile.eml");
    let name = mail.sender_name.unwrap();
    assert!(!name.contains('\u{202e}') && !mail.title.contains('\u{202e}'));
    assert_eq!(mail.sent_at, None, "a date in the year 9999 is no date");
}

#[test]
fn the_excerpt_is_the_first_real_text() {
    for (name, start) in [
        ("substack.eml", "On the morning of 10 June 2000"),
        ("mailchimp.eml", "From January we open an hour later"),
        ("beehiiv.eml", "Good morning. Rates from Shanghai"),
        ("latin1_base64.eml", "Guten Morgen! In der Nacht"),
        ("company_no_message_id.eml", "Two things changed."),
    ] {
        let excerpt = mail(name).excerpt;
        assert!(excerpt.starts_with(start), "{name}: {excerpt}");
    }
}

#[test]
fn hidden_text_is_not_shown() {
    for hidden in [
        r#"<div style="display:none">HIDDEN</div>"#,
        r#"<div style="DISPLAY: None !important">HIDDEN</div>"#,
        r#"<div style="display: /* inbox preview */ none ! important">HIDDEN</div>"#,
        r#"<div style="max-height:0;overflow:hidden">HIDDEN</div>"#,
        r#"<div style="height:0px;overflow:hidden"><p>HIDDEN</p></div>"#,
        r#"<span style="visibility:hidden">HIDDEN</span>"#,
        r#"<span style="opacity:0">HIDDEN</span>"#,
        r#"<span style="font-size:0">HIDDEN</span>"#,
        r#"<div style="font:0/0 a">HIDDEN</div>"#,
        r#"<div style="position:absolute;left:-9999px">HIDDEN</div>"#,
        r#"<style><!-- .pre{display:none} --></style><p class="pre">HIDDEN</p>"#,
        r#"<span style="font-size:1px;color:#fff">HIDDEN</span>"#,
        r#"<p hidden>HIDDEN</p>"#,
        r#"<style>.pre { display: none }</style><p class="a pre">HIDDEN</p>"#,
        r#"<style>div.pre, #x { display: none }</style><p id="x">HIDDEN</p>"#,
    ] {
        assert_eq!(
            html(&format!("{hidden}<p>{LONG}</p>")),
            format!("<p>{LONG}</p>"),
            "{hidden}"
        );
    }
}

#[test]
fn what_only_a_phone_or_no_rule_hides_is_shown() {
    for shown in [
        r#"<style>@media (max-width:480px) { .wide { display:none } }</style><p class="wide">SHOWN</p>"#,
        r#"<style>.x p { display:none }</style><p class="x">SHOWN</p>"#,
        r#"<style>.x { display:none }</style><p class="x" style="display:block">SHOWN</p>"#,
        r#"<div style="font-size:0"><p style="font-size:14px">SHOWN</p></div>"#,
        r#"<noscript><p>SHOWN</p></noscript>"#,
        r#"<p style="font:400 16px/1.5 Georgia, serif">SHOWN</p>"#,
        r#"<div style="font-size:0"><p style="font:bold 14px arial;font-weight:400">SHOWN</p></div>"#,
        r#"<p style="position:absolute;left:0;top:-4px">SHOWN</p>"#,
    ] {
        assert_eq!(html(shown), "<p>SHOWN</p>", "{shown}");
    }
}

#[test]
fn padding_goes_and_joined_emoji_and_soft_hyphens_stay() {
    let pad = "\u{200c}\u{a0}\u{34f}\u{ad}".repeat(30);
    assert_eq!(
        html(&format!("<p>Before{pad}after</p>")),
        "<p>Before after</p>"
    );
    assert_eq!(html(&format!("<p>{pad}</p><p>Text</p>")), "<p>Text</p>");
    let family = "\u{1f469}\u{200d}\u{1f469}\u{200d}\u{1f467} and Donau\u{ad}dampf";
    assert_eq!(
        html(&format!("<p>{family}</p>")),
        format!("<p>{family}</p>")
    );
}

#[test]
fn images_that_count_or_make_space_go_and_real_ones_stay() {
    for gone in [
        r#"<img src="https://t.example/a.png" width="1" height="1">"#,
        r#"<img src="https://t.example/a.png" style="width:1px;height:1px">"#,
        r#"<img src="https://t.example/a.png" width="600" height="8">"#,
        r#"<img src="https://t.example/wf/open?upn=abc">"#,
        r#"<img src="https://t.example/spacer.gif">"#,
        r#"<img src="https://t.example/pixel/a8f3e2">"#,
        r#"<img src="https://t.example/p/1x1.gif?u=7">"#,
        r#"<img src="cid:logo@x" alt="Logo">"#,
        r#"<img src="epub:/images/cover.png" width="600">"#,
        r#"<img src="data:image/png;base64,AAAA">"#,
        r#"<img src="icons/x.png">"#,
        r#"<img src="https://t.example/icon.png" width="24" alt="Icon">"#,
    ] {
        assert_eq!(
            html(&format!("<p>{LONG}</p>{gone}")),
            format!("<p>{LONG}</p>"),
            "{gone}"
        );
    }
    let photo = html(
        r#"<img src="//t.example/photo.jpg" width="600" height="100%" alt="A &quot;photo&quot;">"#,
    );
    assert_eq!(
        photo,
        r#"<p><img src="/img/https://t.example/photo.jpg" alt="A &quot;photo&quot;" width="600"></p>"#
    );
}

#[test]
fn a_picture_is_not_a_counter_because_of_a_word_in_its_address() {
    for (address, size) in [
        ("uploads/pixel-10-review.jpg", ""),
        ("2026/pixel-art/cover.png", ""),
        ("pixel/cover.png", ""),
        ("photos/beacon-hill.jpg", ""),
        ("crop/1x1/600/photo.jpg", ""),
        ("open", r#" width="600""#),
    ] {
        let kept = html(&format!(
            r#"<img src="https://t.example/{address}"{size} alt="The bridge">"#
        ));
        assert!(kept.contains(address), "{address}: {kept}");
    }
}

#[test]
fn a_row_of_linked_icons_becomes_its_names() {
    let row: String = ["Mastodon", "Bluesky"]
        .iter()
        .map(|name| {
            format!(r#"<td><a href="https://{name}.example"><img src="https://t.example/i.png" width="24" alt="{name}"></a></td>"#)
        })
        .collect();
    let out = html(&format!("<table><tr>{row}</tr></table>"));
    assert!(out.contains(">Mastodon</a> \u{b7} <a"), "{out}");
}

#[test]
fn layout_tables_are_taken_apart_and_tables_of_data_are_kept() {
    let layout = format!(
        "<table><tr><td><table><tr><td>{LONG}</td></tr><tr><td>&nbsp;</td></tr></table></td><td><h2>Side</h2></td></tr></table>"
    );
    assert_eq!(html(&layout), format!("<p>{LONG}</p><h2>Side</h2>"));

    let data =
        "<table><tr><td>Rye</td><td>4.20</td></tr><tr><td>Spelt</td><td>4.80</td></tr></table>";
    assert_eq!(
        html(data),
        "<table><tbody><tr><td>Rye</td><td>4.20</td></tr><tr><td>Spelt</td><td>4.80</td></tr></tbody></table>"
    );
    let presented = data.replace("<table>", r#"<table role="presentation">"#);
    assert!(!html(&presented).contains("<table"));
    let two_columns = format!(
        "<table><tr><td>{LONG}{LONG}{LONG}</td><td>x</td></tr><tr><td>y</td><td>z</td></tr></table>"
    );
    assert!(!html(&two_columns).contains("<table"));
}

#[test]
fn lists_made_of_tables_become_lists() {
    let row = |mark: &str, text: &str| format!("<tr><td>{mark}</td><td>{text}</td></tr>");
    let bullets = format!(
        "<table>{}{}</table>",
        row("&bull;", "one"),
        row("&bull;", "two")
    );
    assert_eq!(html(&bullets), "<ul><li>one</li><li>two</li></ul>");
    let numbers = format!("<table>{}{}</table>", row("1.", "one"), row("2.", "two"));
    assert_eq!(html(&numbers), "<p>1. one</p><p>2. two</p>");
}

#[test]
fn nested_and_numbered_lists_are_kept() {
    assert_eq!(
        html(
            "<ol start=3><li>c<ul><li>i</li><li></li></ul></li><ul><li>ii</li></ul><li><p>d</p></li></ol>"
        ),
        r#"<ol start="3"><li>c<ul><li>i</li></ul><ul><li>ii</li></ul></li><li>d</li></ol>"#
    );
}

#[test]
fn two_line_breaks_begin_a_paragraph_and_one_does_not() {
    assert_eq!(
        html("<br><div>a<br>b<br> <br/>&nbsp;<br>c<br></div><br>"),
        "<p>a<br>b</p><p>c</p>"
    );
}

#[test]
fn large_short_text_becomes_a_heading_and_large_long_text_does_not() {
    let out = html(&format!(
        r#"<div style="font-size:28px">Big news</div><p>{LONG}</p><p>{LONG}</p>"#
    ));
    assert!(out.starts_with("<h2>Big news</h2><p>"), "{out}");
    let out = html(&format!(
        r#"<div style="font-size:28px">{LONG} {LONG}</div><p>{LONG}{LONG}{LONG}</p>"#
    ));
    assert!(!out.contains("<h2>"), "{out}");
}

#[test]
fn the_first_heading_goes_when_it_repeats_the_subject() {
    let out = of_html(&format!(
        r#"<h1><a href="https://w.example/post">A Subject!</a></h1><p>{LONG}</p><h1>A subject</h1>"#
    ))
    .unwrap();
    assert_eq!(out.body.html, format!("<p>{LONG}</p><h1>A subject</h1>"));
    assert_eq!(out.url.unwrap().as_str(), "https://w.example/post");
}

#[test]
fn right_to_left_text_keeps_its_direction() {
    let out = html(r#"<table dir="rtl"><tr><td>\u{0645}\u{0631}</td></tr></table>"#);
    assert!(out.starts_with(r#"<p dir="rtl">"#), "{out}");
}

#[test]
fn the_link_to_the_web_version_is_found_and_taken_out() {
    let link = |words: &str| format!(r#"<a href="https://w.example/1">{words}</a>"#);
    for line in [
        link("View in browser"),
        link("VIEW THIS EMAIL IN YOUR BROWSER"),
        link("Read&nbsp;Online"),
        link("Web Version"),
        link("Im Browser \u{f6}ffnen"),
        link("Voir la version en ligne"),
        link("Ver en el navegador"),
        link("Diese E-Mail im Browser anzeigen"),
        link("Lire cet e-mail dans votre navigateur"),
        link("Bekijk deze nieuwsbrief in je browser"),
        link("Visualizza questa email nel browser"),
        link("Ver este e-mail no seu navegador"),
        link("\u{30d6}\u{30e9}\u{30a6}\u{30b6}\u{3067}\u{8868}\u{793a}\u{3059}\u{308b}"),
        format!(
            "If this email isn\u{2019}t displayed correctly, {} to view it in your browser.",
            link("click here")
        ),
        format!(
            "Having trouble reading this? {}.",
            link("View it in your browser")
        ),
        format!(
            "Can't see this email in your browser? {}",
            link("Click here")
        ),
    ] {
        let mail = of_html(&format!("<p>{line}</p><p>{LONG}</p>")).unwrap();
        assert_eq!(mail.url.unwrap().as_str(), "https://w.example/1", "{line}");
        assert_eq!(mail.body.html, format!("<p>{LONG}</p>"), "{line}");
    }
    let mail = of_html(&format!(
        "<p>{} <a href=\"https://w.example/2\">Subscribe</a></p><p>{LONG}</p>",
        link("View in browser")
    ))
    .unwrap();
    assert_eq!(mail.url.unwrap().as_str(), "https://w.example/1");
    let mail = of_html(&format!(
        "<p>No. 7 | {}</p><p>{LONG}</p>",
        link("Read online")
    ))
    .unwrap();
    assert_eq!(mail.body.html, format!("<p>No. 7</p><p>{LONG}</p>"));
}

#[test]
fn a_link_that_is_about_something_else_is_not_the_web_version() {
    for line in [
        r#"<a href="https://w.example/1">The best browser of 2026</a>"#,
        r#"<a href="javascript:view()">View in browser</a>"#,
        r#"<a href="mailto:x@w.example">View in browser</a>"#,
    ] {
        let mail = of_html(&format!("<p>{line}</p><p>{LONG}</p>")).unwrap();
        assert_eq!(mail.url, None, "{line}");
    }
    for line in [
        r#"<a href="https://w.example/1">Running SQLite in your browser</a> - a long look at it."#,
        r#"Photopea edits photos entirely in your browser. <a href="https://w.example/1">Try it</a>."#,
        r#"The museum has put an online version of its catalogue up. <a href="https://w.example/1">See it here</a>."#,
        r#"The game is finished. <a href="https://w.example/1">Open it in your browser</a>."#,
        r#"<a href="https://w.example/1">Read online</a> what the harbour master said."#,
        "<a href=\"https://w.example/1\">\u{30d6}\u{30e9}\u{30a6}\u{30b6}\u{3067}\u{52d5}\u{304f}\u{30b2}\u{30fc}\u{30e0}</a>",
    ] {
        let mail = of_html(&format!("<p>{line}</p><p>{LONG}</p>")).unwrap();
        assert_eq!(mail.url, None, "{line}");
        assert_eq!(mail.body.html, html(&format!("<p>{line}</p><p>{LONG}</p>")));
        assert!(mail.body.html.contains("https://w.example/1"), "{line}");
    }
    let middle = format!(
        r#"{}<p><a href="https://w.example/1">Read online</a></p>{}"#,
        format!("<p>{LONG}</p>").repeat(20),
        format!("<p>{LONG}</p>").repeat(20)
    );
    assert_eq!(of_html(&middle).unwrap().url, None);
}

#[test]
fn addresses_in_plain_text_become_short_links_and_punctuation_stays_outside() {
    assert_eq!(
        text("See https://w.example/a_(b)?utm=1. And (http://www.w.example/)!"),
        concat!(
            r#"<p>See <a href="https://w.example/a_(b)?utm=1" rel="noopener noreferrer">w.example/a_(b)</a>. "#,
            r#"And (<a href="http://www.w.example/" rel="noopener noreferrer">w.example</a>)!</p>"#
        )
    );
}

#[test]
fn the_web_version_of_plain_text_is_the_address_next_to_its_words() {
    let of = |line: &str| {
        let raw = format!("From: a@b.example\r\nSubject: S\r\n\r\n{line}\r\n\r\n{LONG}\r\n");
        read(raw.as_bytes(), &Proxy).unwrap()
    };
    let found = of("View this email in your browser: https://w.example/1?u=2");
    assert_eq!(found.url.unwrap().as_str(), "https://w.example/1?u=2");
    assert_eq!(found.body.html.trim(), format!("<p>{LONG}</p>"));
    let other = of("Play chess in your browser: https://chess.example/");
    assert_eq!(other.url, None);
    assert!(other.body.html.contains("Play chess in your browser"));
}

#[test]
fn markup_in_plain_text_is_text() {
    assert_eq!(
        text("a <b>c</b> &amp; d"),
        "<p>a &lt;b&gt;c&lt;/b&gt; &amp;amp; d</p>"
    );
}

#[test]
fn short_lines_of_plain_text_stay_apart() {
    assert_eq!(
        text("Roses are red\r\nViolets are blue\r\n\r\nEnd"),
        "<p>Roses are red<br>Violets are blue</p><p>End</p>"
    );
}

fn alternative(plain: &str, html: &str) -> String {
    format!(
        "Subject: s\r\nContent-Type: multipart/alternative; boundary=b\r\n\r\n--b\r\nContent-Type: text/plain\r\n\r\n{plain}\r\n--b\r\nContent-Type: text/html\r\n\r\n{html}\r\n--b--\r\n"
    )
}

#[test]
fn a_mail_that_is_one_picture_gives_way_to_its_text() {
    let picture = r#"<img src="https://w.example/all-of-it.jpg" width="600">"#;
    let long = read(alternative(&LONG.repeat(3), picture).as_bytes(), &Proxy).unwrap();
    assert!(long.body.text.contains(LONG));
    let short = read(
        alternative("See the HTML version.", picture).as_bytes(),
        &Proxy,
    )
    .unwrap();
    assert!(short.body.html.contains("all-of-it.jpg"));
}

#[test]
fn the_html_is_preferred_and_the_text_can_be_asked_for() {
    let raw = alternative("From the text part", "<p>From the HTML part</p>");
    assert_eq!(
        read(raw.as_bytes(), &Proxy).unwrap().body.text,
        "From the HTML part"
    );
    assert_eq!(
        read_text(raw.as_bytes(), &Proxy).unwrap().body.text,
        "From the text part"
    );
}

#[test]
fn a_mail_with_nothing_to_read_is_none() {
    for raw in [
        "",
        "Subject: only a subject\r\n\r\n",
        "Subject: s\r\nContent-Type: application/pdf\r\n\r\n%PDF",
    ] {
        assert_eq!(read(raw.as_bytes(), &Proxy), None, "{raw}");
    }
    assert_eq!(
        of_html(r#"<img src="https://t.example/open?x" width="1">"#),
        None
    );
}

#[test]
fn a_mail_without_a_subject_is_named_after_its_text() {
    let raw = format!("From: a@b.example\r\n\r\n{LONG}");
    let title = read(raw.as_bytes(), &Proxy).unwrap().title;
    assert!(LONG.starts_with(&title) && title.len() > 40, "{title}");
}

#[test]
fn utf8_that_calls_itself_latin1_or_ascii_or_nothing_is_read_as_utf8() {
    for label in ["; charset=iso-8859-1", "; charset=us-ascii", ""] {
        let raw = format!("Content-Type: text/plain{label}\r\n\r\nna\u{ef}ve caf\u{e9}");
        assert_eq!(
            read(raw.as_bytes(), &Proxy).unwrap().body.text,
            "na\u{ef}ve caf\u{e9}"
        );
    }
    let raw = b"Content-Type: text/plain\r\n\r\ncaf\xe9 \x93x\x94";
    assert_eq!(
        read(raw, &Proxy).unwrap().body.text,
        "caf\u{e9} \u{201c}x\u{201d}"
    );
}

#[test]
fn an_address_that_is_none_is_not_a_sender() {
    for from in [
        "",
        "From: Someone\r\n",
        "From: \"x\" <nobody>\r\n",
        "From: <>\r\n",
    ] {
        let raw = format!("{from}\r\nText");
        assert_eq!(read(raw.as_bytes(), &Proxy).unwrap().sender, None, "{from}");
    }
    let raw = "Sender: List <LIST@b.example>\r\n\r\nText";
    assert_eq!(
        read(raw.as_bytes(), &Proxy).unwrap().sender.as_deref(),
        Some("list@b.example")
    );
}
