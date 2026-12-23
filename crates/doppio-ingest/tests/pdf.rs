#![allow(clippy::unwrap_used)]

use dom_query::Document;
use doppio_ingest::pdf::{FigurePlace, LinePlace, PdfError, PdfText, draw, read};

const PAPER: &[u8] = include_bytes!("fixtures/pdf/paper.pdf");

fn address(place: &FigurePlace) -> String {
    format!("/figure/{}", place.page)
}

fn text(bytes: &[u8]) -> PdfText {
    read(bytes, &address).unwrap()
}

/// The blocks of a body, each as its tag and its words.
fn blocks(pdf: &PdfText) -> Vec<(String, String)> {
    Document::fragment(pdf.body.html.as_str())
        .select("p, h2, h3, h4, h5, li, pre, table, figure")
        .iter()
        .map(|block| {
            let tag = block.nodes()[0].node_name().unwrap().to_string();
            (tag, block.text().trim().to_owned())
        })
        .collect()
}

fn paragraph(pdf: &PdfText, start: &str) -> String {
    let all = blocks(pdf);
    let found = all.iter().find(|(_, text)| text.starts_with(start));
    found
        .unwrap_or_else(|| panic!("no block starts with {start:?} in {all:#?}"))
        .1
        .clone()
}

fn words_at(text: &str, place: &LinePlace) -> String {
    let units: Vec<u16> = text.encode_utf16().collect();
    String::from_utf16(&units[place.start..place.end]).unwrap()
}

/// A PDF with the given drawing on each page, 400 by 400 points, in fonts every reader has.
fn hand_made(pages: &[&str]) -> Vec<u8> {
    with_extras(pages, "", "")
}

fn with_extras(pages: &[&str], page_entries: &str, trailer: &str) -> Vec<u8> {
    let kids: Vec<String> = (0..pages.len())
        .map(|n| format!("{} 0 R", 6 + n * 2))
        .collect();
    let font = |name: &str| format!("<< /Type /Font /Subtype /Type1 /BaseFont /{name} >>");
    let mut objects = vec![
        "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
        format!("<< /Type /Pages /Count {} /Kids [{}] >>", pages.len(), kids.join(" ")),
        font("Helvetica"),
        font("Courier"),
        "<< /Type /XObject /Subtype /Image /Width 2 /Height 1 /ColorSpace /DeviceRGB \
         /BitsPerComponent 8 /Filter /ASCIIHexDecode /Length 13 >>\nstream\nFF00000000FF>\nendstream"
            .to_owned(),
    ];
    for (n, drawing) in pages.iter().enumerate() {
        objects.push(format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 400 400] /Contents {} 0 R {page_entries} \
             /Resources << /Font << /F 3 0 R /M 4 0 R >> /XObject << /I 5 0 R >> >> >>",
            7 + n * 2
        ));
        objects.push(format!(
            "<< /Length {} >>\nstream\n{drawing}\nendstream",
            drawing.len()
        ));
    }
    let mut out = "%PDF-1.4\n".to_owned();
    let mut places = Vec::new();
    for (n, object) in objects.iter().enumerate() {
        places.push(out.len());
        out.push_str(&format!("{} 0 obj\n{object}\nendobj\n", n + 1));
    }
    let table = out.len();
    out.push_str(&format!(
        "xref\n0 {}\n0000000000 65535 f \n",
        places.len() + 1
    ));
    for place in &places {
        out.push_str(&format!("{place:010} 00000 n \n"));
    }
    out.push_str(&format!(
        "trailer\n<< /Size {} /Root 1 0 R {trailer} >>\nstartxref\n{table}\n%%EOF\n",
        places.len() + 1
    ));
    out.into_bytes()
}

/// Draws `words` with its first letter at `x`, `y` from the bottom left.
fn at(x: u32, y: u32, size: u32, words: &str) -> String {
    format!("BT /F {size} Tf {x} {y} Td ({words}) Tj ET\n")
}

#[test]
fn a_paper_in_two_columns_is_read_down_each_column() {
    let pdf = text(PAPER);
    let headings: Vec<String> = blocks(&pdf)
        .into_iter()
        .filter(|(tag, _)| tag.starts_with('h'))
        .map(|(_, text)| text)
        .collect();
    assert_eq!(
        headings,
        [
            "1 The trouble",
            "2 What helps",
            "3 A small trial",
            "4 On length",
            "5 In the end"
        ]
    );
    assert_eq!(
        paragraph(&pdf, "The fault is easy"),
        "The fault is easy to miss. The words are all there, a search still finds them, and only \
         somebody who reads the result notices that the sentences have been cut in half and dealt \
         like cards."
    );
}

#[test]
fn a_paper_brings_its_title_author_and_date() {
    let pdf = text(PAPER);
    assert_eq!(pdf.title.as_deref(), Some("Reading Pages in Order"));
    assert!(pdf.published_at.is_some_and(|at| at > 1_700_000_000_000));
    assert!(
        !blocks(&pdf)
            .iter()
            .any(|(_, text)| text == "Reading Pages in Order"),
        "the title is shown above the text already"
    );
    assert_eq!(pdf.pages.len(), 2);
}

#[test]
fn every_paragraph_of_the_paper_comes_out_whole_across_columns_and_pages() {
    let source = Document::from(include_str!("fixtures/pdf/paper.html"));
    let pdf = text(PAPER);
    let found: Vec<String> = blocks(&pdf).into_iter().map(|(_, text)| text).collect();
    for paragraph in source
        .select(".cols p, .cols li, .cols h2, .cols figcaption")
        .iter()
    {
        let wanted = paragraph.text().replace('\u{ad}', "");
        assert!(found.contains(&wanted), "{wanted:?} is not in {found:#?}");
    }
}

#[test]
fn running_heads_and_page_numbers_are_left_out() {
    let numbered = |n: usize| {
        let body = format!("Page {n} says something of its own here.");
        [
            at(150, 385, 8, "The Running Head"),
            at(40, 200, 12, &body),
            at(195, 12, 8, &n.to_string()),
        ]
        .concat()
    };
    let pages: Vec<String> = (1..=4).map(numbered).collect();
    let pages: Vec<&str> = pages.iter().map(String::as_str).collect();
    let pdf = text(&hand_made(&pages));
    let said: Vec<String> = blocks(&pdf).into_iter().map(|(_, text)| text).collect();
    assert_eq!(
        said,
        (1..=4)
            .map(|n| format!("Page {n} says something of its own here."))
            .collect::<Vec<_>>()
    );
}

#[test]
fn a_link_a_figure_a_table_a_list_and_code_keep_their_form() {
    let pdf = text(PAPER);
    let doc = Document::fragment(pdf.body.html.as_str());
    let link = doc.select("a");
    assert_eq!(&*link.text(), "the longer account");
    assert_eq!(
        link.attr("href").as_deref(),
        Some("https://example.com/gutters?a=1&b=2")
    );
    assert_eq!(
        doc.select("figure img").attr("src").as_deref(),
        Some("/figure/1")
    );
    let rows: Vec<Vec<String>> = doc
        .select("tr")
        .iter()
        .map(|row| {
            row.select("td")
                .iter()
                .map(|cell| cell.text().trim().to_owned())
                .collect()
        })
        .collect();
    assert_eq!(
        rows,
        [
            ["Reader", "Pages", "Whole"],
            ["Top down", "120", "11"],
            ["By columns", "120", "116"],
            ["By hand", "120", "120"]
        ]
    );
    assert_eq!(doc.select("ul > li").length(), 3);
    assert_eq!(
        &*doc.select("pre").text(),
        "for piece in page:\n    if crosses(piece):\n        flush()\n    else:\n        place(piece)"
    );
}

#[test]
fn every_place_names_the_words_that_are_drawn_there() {
    let pdf = text(PAPER);
    let first = &pdf.pages[0];
    let line = first
        .lines
        .iter()
        .find(|line| words_at(&pdf.body.text, line).starts_with("A page is made for the eye."))
        .unwrap();
    assert!(
        line.x > 0.05 && line.x + line.width < 0.5,
        "left column: {line:?}"
    );
    assert!(
        line.y > 0.1 && line.y < 0.3 && line.height < 0.03,
        "{line:?}"
    );
    let mut end = 0;
    for line in pdf.pages.iter().flat_map(|page| &page.lines) {
        assert!(line.start < line.end);
        assert!(line.end <= pdf.body.text.encode_utf16().count());
        assert!((0.0..=1.0).contains(&line.x) && (0.0..=1.0).contains(&line.y));
        end = end.max(line.end);
    }
    assert!(end + 2 >= pdf.body.text.trim_end().encode_utf16().count());
}

#[test]
fn a_word_cut_at_the_end_of_a_line_is_joined_unless_it_always_has_a_hyphen() {
    let page = [
        at(40, 300, 12, "This sentence is long enough to be inter-"),
        at(40, 286, 12, "rupted, and a well-known word is also well-"),
        at(40, 272, 12, "known when a line ends inside it."),
    ]
    .concat();
    assert_eq!(
        blocks(&text(&hand_made(&[&page])))[0].1,
        "This sentence is long enough to be interrupted, and a well-known word is also well-known \
         when a line ends inside it."
    );
}

#[test]
fn letters_without_drawn_spaces_become_words() {
    let page =
        "BT /F 12 Tf 40 300 Td [(Words)-300(set)-300(apart)-300(by)-20(their)-300(places)] TJ ET";
    assert_eq!(
        blocks(&text(&hand_made(&[page])))[0].1,
        "Words set apart bytheir places"
    );
}

#[test]
fn a_page_with_only_a_picture_has_no_text_and_can_still_be_drawn() {
    let scan = "q 400 0 0 400 0 0 cm /I Do Q";
    let bytes = hand_made(&[scan]);
    let pdf = text(&bytes);
    assert_eq!(pdf.body.text, "");
    assert_eq!(pdf.body.html, "");
    assert_eq!((pdf.pages[0].width, pdf.pages[0].height), (400.0, 400.0));
    let whole = FigurePlace {
        page: 1,
        x: 0.0,
        y: 0.0,
        width: 1.0,
        height: 1.0,
    };
    let png = draw(&bytes, &whole, 200).unwrap();
    assert_eq!(size_of_png(&png), (200, 200));
}

#[test]
fn text_that_a_scanner_recognized_is_read_from_behind_the_picture() {
    let scan = "q 400 0 0 400 0 0 cm /I Do Q\nBT 3 Tr /F 12 Tf 40 300 Td (Recognized words) Tj ET";
    let pdf = text(&hand_made(&[scan]));
    assert_eq!(
        blocks(&pdf),
        [("p".to_owned(), "Recognized words".to_owned())]
    );
}

#[test]
fn a_part_of_a_page_is_drawn_alone_and_in_its_own_shape() {
    let bytes = hand_made(&["q 400 0 0 400 0 0 cm /I Do Q"]);
    let part = |x| FigurePlace {
        page: 1,
        x,
        y: 0.0,
        width: 0.25,
        height: 0.5,
    };
    let red = draw(&bytes, &part(0.0), 100).unwrap();
    let blue = draw(&bytes, &part(0.75), 100).unwrap();
    assert_eq!(size_of_png(&red), (100, 200));
    assert_ne!(red, blue);
    assert_eq!(
        draw(
            &bytes,
            &FigurePlace {
                page: 2,
                ..part(0.0)
            },
            100
        ),
        None
    );
    assert_eq!(
        draw(
            &bytes,
            &FigurePlace {
                page: 0,
                ..part(0.0)
            },
            100
        ),
        None
    );
    assert_eq!(
        draw(
            &bytes,
            &FigurePlace {
                width: 0.0,
                ..part(0.0)
            },
            100
        ),
        None
    );
    let nowhere = FigurePlace {
        x: f64::NAN,
        width: f64::INFINITY,
        ..part(0.0)
    };
    assert_eq!(draw(&bytes, &nowhere, 100), None);
}

#[test]
fn a_page_as_large_as_a_wall_is_drawn_smaller() {
    let bytes = hand_made(&["q 400 0 0 400 0 0 cm /I Do Q"]);
    let whole = FigurePlace {
        page: 1,
        x: 0.0,
        y: 0.0,
        width: 1.0,
        height: 1.0,
    };
    let (width, height) = size_of_png(&draw(&bytes, &whole, 20_000).unwrap());
    assert!(width * height <= 12_100_000, "{width} by {height}");
}

fn size_of_png(png: &[u8]) -> (u32, u32) {
    assert!(png.starts_with(b"\x89PNG"));
    let number = |at: usize| u32::from_be_bytes(png[at..at + 4].try_into().unwrap());
    (number(16), number(20))
}

#[test]
fn markup_in_a_pdf_is_text_and_a_script_address_is_not_a_link() {
    let note = "/Annots [<< /Type /Annot /Subtype /Link /Rect [30 290 200 320] \
                /A << /S /URI /URI (javascript:alert\\(1\\)) >> >>]";
    let page = at(40, 300, 12, "<img src=x onerror=alert\\(1\\)> & <script>");
    let pdf = text(&with_extras(&[&page], note, ""));
    assert_eq!(
        pdf.body.text.trim(),
        "<img src=x onerror=alert(1)> & <script>"
    );
    assert_eq!(
        pdf.body.html.trim(),
        "<p>&lt;img src=x onerror=alert(1)&gt; &amp; &lt;script&gt;</p>"
    );
}

#[test]
fn a_stamp_along_the_margin_does_not_cut_into_the_text() {
    let page = [
        "BT /F 14 Tf 0 1 -1 0 20 100 Tm (stamped sideways) Tj ET\n".to_owned(),
        at(40, 300, 12, "The text goes on over"),
        at(40, 286, 12, "two lines undisturbed."),
    ]
    .concat();
    assert_eq!(
        blocks(&text(&hand_made(&[&page])))[0].1,
        "The text goes on over two lines undisturbed."
    );
}

#[test]
fn a_page_turned_on_its_side_is_read_the_right_way() {
    let page = "BT /F 12 Tf 0 1 -1 0 100 40 Tm (A table that is wide) Tj ET\n\
                BT /F 12 Tf 0 1 -1 0 114 40 Tm (was turned to fit.) Tj ET";
    let pdf = text(&hand_made(&[page]));
    assert_eq!(blocks(&pdf)[0].1, "A table that is wide was turned to fit.");
    // The first line runs up the page, 100 points from the left edge.
    let line = &pdf.pages[0].lines[0];
    assert_eq!(words_at(&pdf.body.text, line), "A table that is wide");
    assert!(line.height > 0.2 && line.width < 0.04, "{line:?}");
    assert!(
        (line.x..line.x + line.width).contains(&(98.0 / 400.0)),
        "{line:?}"
    );
    assert!((line.y + line.height - 0.9).abs() < 0.01, "{line:?}");
}

#[test]
fn a_file_name_or_the_name_of_a_program_is_not_a_title() {
    let page = at(40, 300, 12, "Only text.");
    let titled = |title: &str| {
        let info = format!("/Info << /Title ({title}) >>");
        text(&with_extras(&[&page], "", &info)).title
    };
    assert_eq!(titled("report-final.docx"), None);
    assert_eq!(titled("Microsoft Word - report"), None);
    assert_eq!(titled("untitled"), None);
    assert_eq!(
        titled("A Report on Reports"),
        Some("A Report on Reports".into())
    );
}

#[test]
fn a_protected_or_broken_file_is_told_apart() {
    let locked = with_extras(
        &["BT ET"],
        "",
        "/ID [<00> <00>] /Encrypt << /Filter /Standard /V 1 /R 2 /P -4 \
         /O <0000000000000000000000000000000000000000000000000000000000000000> \
         /U <0000000000000000000000000000000000000000000000000000000000000000> >>",
    );
    assert_eq!(read(&locked, &address).unwrap_err(), PdfError::Protected);
    for broken in [
        &b""[..],
        b"%PDF-1.7",
        b"<html>not a pdf</html>",
        &PAPER[..200],
    ] {
        assert_eq!(read(broken, &address).unwrap_err(), PdfError::Unreadable);
    }
}

#[test]
fn damage_anywhere_in_a_file_never_panics() {
    let step = PAPER.len() / 60;
    for at in (0..PAPER.len()).step_by(step) {
        let mut damaged = PAPER.to_vec();
        for byte in &mut damaged[at..(at + 40).min(PAPER.len())] {
            *byte ^= 0x5a;
        }
        let _ = read(&damaged, &address);
        let _ = read(&PAPER[..at], &address);
    }
}

/// `hand_made`, with the letters A and B standing for others.
fn with_letters(page: &str, a: &str, b: &str) -> Vec<u8> {
    let map = format!(
        "/CIDInit /ProcSet findresource begin begincmap 1 begincodespacerange <00> <FF> \
         endcodespacerange 2 beginbfchar <41> <{a}> <42> <{b}> endbfchar endcmap end"
    );
    let pdf = String::from_utf8(hand_made(&[page])).unwrap();
    let font = format!(
        "/BaseFont /Helvetica /ToUnicode 99 0 R >>\nendobj\n99 0 obj\n<< /Length {} >>\n\
         stream\n{map}\nendstream",
        map.len()
    );
    pdf.replace("/BaseFont /Helvetica >>", &font).into_bytes()
}

#[test]
fn a_search_finds_words_that_were_drawn_with_joined_letters() {
    let pdf = with_letters("BT /F 12 Tf 40 300 Td (Anal B) Tj ET", "FB01", "2F47");
    assert_eq!(blocks(&text(&pdf))[0].1, "final \u{65e5}");
}

#[test]
fn chinese_and_japanese_get_no_space_where_a_line_ends() {
    let (a, b) = ("A".repeat(35), "B".repeat(35));
    let latin = "and a line in Latin letters that is as long as they are";
    let pdf = with_letters(
        &format!(
            "BT /F 12 Tf 14 TL 40 300 Td ({a}) Tj T* ({a}) Tj T* ({latin}) Tj T* ({b}) Tj T* (BBB) Tj ET"
        ),
        "6F22",
        "D55C",
    );
    let (han, hangul) = ("\u{6f22}".repeat(70), "\u{d55c}".repeat(35));
    assert_eq!(
        blocks(&text(&pdf))[0].1,
        format!("{han} {latin} {hangul} {}", "\u{d55c}".repeat(3))
    );
}

#[test]
fn a_chinese_title_on_two_lines_gets_no_space() {
    let words = "BT /F 10 Tf 12 TL 40 200 Td (Some words of the text that follow it.) Tj T* (And more.) Tj ET";
    let pdf = with_letters(
        &format!("BT /F 20 Tf 24 TL 40 300 Td (AAAAAAAAAA) Tj T* (AAAA) Tj ET {words}"),
        "6F22",
        "D55C",
    );
    assert_eq!(text(&pdf).title.unwrap(), "\u{6f22}".repeat(14));
}
