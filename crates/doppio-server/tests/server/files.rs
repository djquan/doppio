//! PDF and EPUB files: sending them, saving their addresses, their pages, and how long they stay.

use std::path::{Path, PathBuf};
use std::time::Duration;

use doppio_server::store;
use doppio_server::test_support::{Account, Reply, TestServer, with_query};
use reqwest::{Method, StatusCode};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::fixtures::{Item, PAPER, PNG, article_page, date, epub, pdf, rss};
use crate::origin::{Origin, Route};

const DAY: i64 = 24 * 60 * 60 * 1000;

async fn send_as(account: &Account, id: Uuid, name: &str, bytes: &[u8]) -> Reply {
    let path = with_query(
        &format!("/documents/{id}/file"),
        &[("name", name), ("at", "5")],
    );
    account
        .send(account.request(Method::PUT, &path).body(bytes.to_vec()))
        .await
}

async fn send(account: &Account, name: &str, bytes: &[u8]) -> Reply {
    send_as(account, Uuid::now_v7(), name, bytes).await
}

fn id_of(document: &Value) -> Uuid {
    document["id"].as_str().unwrap().parse().unwrap()
}

/// The answer for an address on this server, such as that of a picture.
async fn fetch(
    server: &TestServer,
    account: &Account,
    path: &str,
) -> (StatusCode, String, Vec<u8>) {
    let reply = server
        .client
        .get(format!("{}{path}", server.base()))
        .bearer_auth(&account.token)
        .send()
        .await
        .unwrap();
    let kind = reply.headers()["content-type"].to_str().unwrap().to_owned();
    (reply.status(), kind, reply.bytes().await.unwrap().to_vec())
}

fn stored(dir: &Path) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.is_file())
        .collect();
    files.sort();
    files
}

/// The files the server has, and the copies it made.
fn on_disk(server: &TestServer) -> (usize, usize) {
    (
        stored(&server.dir.join("files")).len(),
        stored(&server.dir.join("backups/files")).len(),
    )
}

/// Lets the server see that a file is not needed, and then lets the time pass that it is kept.
async fn outlast_the_files(server: &TestServer) {
    for days in [1, 15] {
        server.advance(days * DAY);
        server.settle().await;
    }
}

fn image_addresses(html: &str) -> Vec<String> {
    html.split("src=\"")
        .skip(1)
        .filter_map(|rest| rest.split('"').next())
        .filter(|address| address.starts_with("/api/v1/images/"))
        .map(str::to_owned)
        .collect()
}

#[tokio::test]
async fn an_upload_is_not_a_reading_on_a_device_whose_clock_runs_behind() {
    let server = TestServer::start().await;
    let alice = server.admin("alice").await;
    let sent = send(&alice, "paper.pdf", PAPER).await;
    let path = format!("/documents/{}", id_of(&sent.json));
    // The upload was at 5 on the desktop. The phone has only just reached 4.
    let phone = json!({"at": 4, "progress": 0.5});
    let reading = alice.patch(&path, &phone).await.json;
    assert_eq!(reading["progress"], 0.5);
    assert_eq!(reading["progress_at"], 4);
    let reset = alice
        .patch(&path, &json!({"at": 5, "progress": 0.0}))
        .await
        .json;
    assert_eq!(reset["progress"], 0.0);
    assert_eq!(alice.patch(&path, &phone).await.json, reset);
}

#[tokio::test]
async fn a_pdf_becomes_an_article_with_pages() {
    let server = TestServer::start().await;
    let alice = server.admin("alice").await;
    let sent = send(&alice, "paper.pdf", PAPER).await;
    assert_eq!(sent.status, StatusCode::CREATED, "{}", sent.json);
    let document = sent.json;
    assert_eq!(document["kind"], "pdf");
    assert_eq!(document["source"], "file");
    assert_eq!(document["content_state"], "ready");
    assert_eq!(document["location"], "inbox");
    assert_eq!(document["sort_at"], 5);
    assert_eq!(document["url"], Value::Null);
    assert!(document["word_count"].as_i64().unwrap() > 300);

    let id = id_of(&document);
    let content = alice.get(&format!("/documents/{id}/content")).await.json;
    let html = content["html"].as_str().unwrap();
    let pages = alice.get(&format!("/documents/{id}/pages")).await;
    assert_eq!(pages.status, StatusCode::OK);
    assert_eq!(pages.json["content_id"], content["content_id"]);
    let list = pages.json["pages"].as_array().unwrap();
    assert!(list.len() > 1);

    let cover = document["image_url"].as_str().unwrap().to_owned();
    let mut pictures = image_addresses(html);
    assert!(!pictures.is_empty(), "the paper has a figure");
    pictures.push(cover);
    pictures.push(list[0]["image_url"].as_str().unwrap().to_owned());
    pictures.push(list[1]["image_url"].as_str().unwrap().to_owned());
    for path in &pictures {
        let (status, kind, bytes) = fetch(&server, &alice, path).await;
        assert_eq!(status, StatusCode::OK, "{path}");
        assert_eq!(kind, "image/png");
        assert!(bytes.len() > 500, "{path} is {} bytes", bytes.len());
    }

    let search = alice.get("/search?q=figure").await.json;
    assert_eq!(search["hits"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn the_lines_on_the_pages_point_into_the_text() {
    let server = TestServer::start().await;
    let alice = server.admin("alice").await;
    let sent = send(&alice, "one.pdf", &pdf("Grind finer, then taste.", "")).await;
    let id = id_of(&sent.json);
    let pages = alice.get(&format!("/documents/{id}/pages")).await;
    let line = &pages.json["pages"][0]["lines"][0];
    assert_eq!(line["start"], 0);
    assert_eq!(line["end"], "Grind finer, then taste.".len());
    assert!((line["x"].as_f64().unwrap() - 0.1).abs() < 0.01, "{line}");
    assert!((0.2..0.26).contains(&line["y"].as_f64().unwrap()), "{line}");

    let etag = pages.headers["etag"].to_str().unwrap().to_owned();
    let again = alice
        .send(
            alice
                .request(Method::GET, &format!("/documents/{id}/pages"))
                .header("if-none-match", etag),
        )
        .await;
    assert_eq!(again.status, StatusCode::NOT_MODIFIED);
}

#[tokio::test]
async fn a_book_has_its_cover_its_pictures_and_no_pages() {
    let server = TestServer::start().await;
    let alice = server.admin("alice").await;
    let book = epub(
        "Slow Bars",
        &[
            "<h1>One</h1><p>Steam rises.</p><img src=\"the%20cover.png\"/>",
            "<h1>Two</h1><p>Milk.</p>",
        ],
        &[],
    );
    let sent = send(&alice, "slow.epub", &book).await;
    assert_eq!(sent.status, StatusCode::CREATED, "{}", sent.json);
    assert_eq!(sent.json["kind"], "book");
    assert_eq!(sent.json["source"], "file");
    assert_eq!(sent.json["title"], "Slow Bars");
    assert_eq!(sent.json["author"], "Ada Roaster");
    assert_eq!(sent.json["site_name"], "Bean Press");
    let id = id_of(&sent.json);
    let content = alice.get(&format!("/documents/{id}/content")).await.json;
    let html = content["html"].as_str().unwrap();
    assert!(html.contains("Steam rises.") && html.contains("Milk."));
    let mut pictures = image_addresses(html);
    let nothing = json!({"document_id": id, "quote": " ", "at": 10});
    let refused = alice
        .put(&format!("/highlights/{}", Uuid::now_v7()), &nothing)
        .await;
    assert_eq!(refused.status, StatusCode::BAD_REQUEST);
    assert_eq!(pictures.len(), 1);
    pictures.push(sent.json["image_url"].as_str().unwrap().to_owned());
    for path in &pictures {
        let (status, kind, bytes) = fetch(&server, &alice, path).await;
        assert_eq!((status, kind.as_str()), (StatusCode::OK, "image/png"));
        assert_eq!(bytes, PNG);
    }
    let pages = alice.get(&format!("/documents/{id}/pages")).await;
    assert_eq!(pages.status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn sending_a_file_again_makes_nothing_new() {
    let server = TestServer::start().await;
    let alice = server.admin("alice").await;
    let bob = server.member(&alice, "bob").await;
    let bytes = pdf("Once is enough.", "");
    let id = Uuid::now_v7();
    let first = send_as(&alice, id, "a.pdf", &bytes).await;
    assert_eq!(first.status, StatusCode::CREATED);
    let repeated = send_as(&alice, id, "a.pdf", &bytes).await;
    assert_eq!(repeated.status, StatusCode::OK);
    assert_eq!(repeated.json, first.json);
    let other_id = send(&alice, "renamed.pdf", &bytes).await;
    assert_eq!(other_id.status, StatusCode::OK);
    assert_eq!(other_id.json, first.json);

    let bobs = send(&bob, "a.pdf", &bytes).await;
    assert_eq!(
        bobs.status,
        StatusCode::CREATED,
        "each person has their own"
    );
    assert_ne!(bobs.json["id"], first.json["id"]);
    assert_eq!(on_disk(&server).0, 1, "and the file is stored once");

    alice.delete(&format!("/documents/{id}")).await;
    let gone = send_as(&alice, id, "a.pdf", &bytes).await;
    assert_eq!(
        gone.status,
        StatusCode::NOT_FOUND,
        "a deleted id stays deleted"
    );
    let anew = send(&alice, "a.pdf", &bytes).await;
    assert_eq!(anew.status, StatusCode::CREATED);
}

#[tokio::test]
async fn two_copies_sent_at_once_make_one_document() {
    let server = TestServer::start().await;
    let alice = server.admin("alice").await;
    let bytes = pdf("Twice at once.", "");
    let (one, two) = tokio::join!(send(&alice, "a.pdf", &bytes), send(&alice, "a.pdf", &bytes));
    assert_eq!(one.json["id"], two.json["id"]);
    let list = alice.get("/documents").await.json;
    assert_eq!(list["documents"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn a_file_that_cannot_be_read_is_refused_in_words_and_leaves_no_document() {
    let server = TestServer::start().await;
    let alice = server.admin("alice").await;
    let locked = pdf(
        "secret",
        "/Encrypt << /Filter /Standard /V 1 /R 2 /P -1 \
         /O <0000000000000000000000000000000000000000000000000000000000000000> \
         /U <0000000000000000000000000000000000000000000000000000000000000000> >> \
         /ID [<00><00>]",
    );
    let copy_locked = epub(
        "Locked",
        &["<p>x</p>"],
        &[(
            "META-INF/encryption.xml",
            "<encryption xmlns:enc=\"http://www.w3.org/2001/04/xmlenc#\"><enc:EncryptedData><enc:EncryptionMethod Algorithm=\"http://www.w3.org/2001/04/xmlenc#aes128-cbc\"/></enc:EncryptedData></encryption>",
        )],
    );
    let cases: [(&str, Vec<u8>, &str); 6] = [
        (
            "page.html",
            article_page("A", "b").into_bytes(),
            "PDF and EPUB",
        ),
        ("empty.pdf", Vec::new(), "PDF and EPUB"),
        (
            "broken.pdf",
            b"%PDF-1.7 and nothing else".to_vec(),
            "damaged",
        ),
        (
            "not-a-book.epub",
            b"PK\x03\x04 but no book".to_vec(),
            "damaged",
        ),
        ("locked.pdf", locked, "protected"),
        ("locked.epub", copy_locked, "protected"),
    ];
    for (name, bytes, says) in cases {
        let reply = send(&alice, name, &bytes).await;
        assert_eq!(
            reply.status,
            StatusCode::BAD_REQUEST,
            "{name}: {}",
            reply.json
        );
        let message = reply.json["error"]["message"].as_str().unwrap();
        assert!(message.contains(says), "{name}: {message}");
    }
    let list = alice.get("/documents").await.json;
    assert!(list["documents"].as_array().unwrap().is_empty());
    assert!(stored(&server.dir.join("files/arriving")).is_empty());
    assert!(
        stored(&server.dir.join("files")).is_empty(),
        "nothing is kept"
    );

    outlast_the_files(&server).await;
    assert_eq!(on_disk(&server), (0, 0), "what was refused goes too");
}

#[tokio::test]
async fn a_file_over_the_limit_is_refused_before_it_is_sent() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    let server = TestServer::start().await;
    let alice = server.admin("alice").await;
    let mut stream = tokio::net::TcpStream::connect(server.server().addr)
        .await
        .unwrap();
    let head = format!(
        "PUT /api/v1/documents/{}/file?at=1 HTTP/1.1\r\nhost: doppio\r\nauthorization: Bearer {}\r\n\
         content-length: 104857601\r\n\r\n",
        Uuid::now_v7(),
        alice.token
    );
    stream.write_all(head.as_bytes()).await.unwrap();
    let mut answer = vec![0; 512];
    let read = stream.read(&mut answer).await.unwrap();
    let answer = String::from_utf8_lossy(&answer[..read]);
    assert!(answer.starts_with("HTTP/1.1 413"), "{answer}");
}

#[tokio::test]
async fn an_upload_that_breaks_off_leaves_nothing() {
    use tokio::io::AsyncWriteExt;

    let server = TestServer::start().await;
    let alice = server.admin("alice").await;
    let mut stream = tokio::net::TcpStream::connect(server.server().addr)
        .await
        .unwrap();
    let head = format!(
        "PUT /api/v1/documents/{}/file?at=1 HTTP/1.1\r\nhost: doppio\r\nauthorization: Bearer {}\r\n\
         content-length: 5000\r\n\r\n%PDF-1.7 the first part",
        Uuid::now_v7(),
        alice.token
    );
    stream.write_all(head.as_bytes()).await.unwrap();
    let arriving = server.dir.join("files/arriving");
    let until = |count: usize| {
        let arriving = arriving.clone();
        async move {
            for _ in 0..200 {
                if stored(&arriving).len() == count {
                    return;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            panic!(
                "{} files are arriving, not {count}",
                stored(&arriving).len()
            );
        }
    };
    until(1).await;
    drop(stream);
    until(0).await;
    assert_eq!(on_disk(&server).0, 0);
}

#[tokio::test]
async fn nobody_sees_pictures_from_a_file_they_do_not_have() {
    let server = TestServer::start().await;
    let alice = server.admin("alice").await;
    let bob = server.member(&alice, "bob").await;
    let bytes = pdf("For one person only.", "");
    let sent = send(&alice, "a.pdf", &bytes).await;
    let id = id_of(&sent.json);
    let cover = sent.json["image_url"].as_str().unwrap().to_owned();
    assert_eq!(fetch(&server, &alice, &cover).await.0, StatusCode::OK);
    assert_eq!(fetch(&server, &bob, &cover).await.0, StatusCode::NOT_FOUND);

    send(&bob, "a.pdf", &bytes).await;
    assert_eq!(fetch(&server, &bob, &cover).await.0, StatusCode::OK);
    alice.delete(&format!("/documents/{id}")).await;
    assert_eq!(
        fetch(&server, &alice, &cover).await.0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(fetch(&server, &bob, &cover).await.0, StatusCode::OK);
}

#[tokio::test]
async fn the_file_comes_back_as_it_was_sent() {
    let server = TestServer::start().await;
    let alice = server.admin("alice").await;
    let sent = send(&alice, "C:\\Papers\\Caf\u{e9} \"study\".pdf", PAPER).await;
    let path = format!("/documents/{}/file", id_of(&sent.json));
    let reply = alice.request(Method::GET, &path).send().await.unwrap();
    assert_eq!(reply.status(), StatusCode::OK);
    assert_eq!(reply.headers()["content-type"], "application/pdf");
    assert_eq!(
        reply.headers()["content-disposition"],
        "attachment; filename*=UTF-8''Caf%C3%A9%20%22study%22%2Epdf"
    );
    assert!(
        reply.headers()["content-security-policy"]
            .to_str()
            .unwrap()
            .contains("sandbox")
    );
    assert_eq!(reply.bytes().await.unwrap(), PAPER);

    let part = alice
        .request(Method::GET, &path)
        .header("range", "bytes=0-4")
        .send()
        .await
        .unwrap();
    assert_eq!(part.status(), StatusCode::PARTIAL_CONTENT);
    assert_eq!(part.bytes().await.unwrap().as_ref(), b"%PDF-");
}

#[tokio::test]
async fn a_saved_address_that_leads_to_a_file_becomes_that_file() {
    let server = TestServer::start_custom(|_, runtime| {
        // Smaller than the paper, which only a file may be.
        runtime.limits.page_bytes = 20_000;
    })
    .await;
    let origin = Origin::start().await;
    let alice = server.admin("alice").await;
    let book = epub("Web Book", &["<p>From the web.</p>"], &[]);
    let nameless = pdf("", "");
    origin.set("/paper.pdf", Route::new(200, "application/pdf", PAPER));
    origin.set("/get", Route::new(200, "application/octet-stream", book));
    origin.set(
        "/My%20Scan.pdf",
        Route::new(200, "application/pdf", nameless),
    );
    let mut saved = Vec::new();
    for path in ["/paper.pdf", "/get", "/My%20Scan.pdf"] {
        let id = Uuid::now_v7();
        let reply = alice
            .put(
                &format!("/documents/{id}"),
                &json!({"url": origin.url(path), "at": 1}),
            )
            .await;
        assert_eq!(reply.json["content_state"], "pending");
        saved.push(id);
    }
    server.settle().await;
    let mut found = Vec::new();
    for id in &saved {
        let document = alice.get(&format!("/documents/{id}")).await.json;
        assert_eq!(document["content_state"], "ready", "{document}");
        assert_eq!(document["source"], "saved");
        found.push(document);
    }
    assert_eq!(found[0]["kind"], "pdf");
    assert_ne!(found[0]["title"], origin.url("/paper.pdf"));
    assert_eq!(found[1]["kind"], "book");
    assert_eq!(found[1]["title"], "Web Book");
    assert_eq!(found[2]["title"], "My Scan");
    let pages = alice.get(&format!("/documents/{}/pages", saved[0])).await;
    assert_eq!(pages.status, StatusCode::OK);

    let same = send(&alice, "paper.pdf", PAPER).await;
    assert_eq!(same.status, StatusCode::OK, "the file is here already");
    assert_eq!(id_of(&same.json), saved[0]);
}

#[tokio::test]
async fn a_long_web_page_is_still_refused_where_a_long_file_is_not() {
    let server = TestServer::start_custom(|_, runtime| {
        runtime.limits.page_bytes = 20_000;
        runtime.limits.file_bytes = 40_000;
    })
    .await;
    let origin = Origin::start().await;
    let alice = server.admin("alice").await;
    let long = article_page("Long", "word")
        .replace("</body>", &format!("{}</body>", "<p>x</p>".repeat(3_000)));
    origin.set("/long", Route::html(long));
    origin.set("/paper.pdf", Route::new(200, "application/pdf", PAPER));
    for path in ["/long", "/paper.pdf"] {
        let id = Uuid::now_v7();
        alice
            .put(
                &format!("/documents/{id}"),
                &json!({"url": origin.url(path), "at": 1}),
            )
            .await;
        server.settle().await;
        let document = alice.get(&format!("/documents/{id}")).await.json;
        assert_eq!(document["content_state"], "failed", "{path}");
    }
}

#[tokio::test]
async fn an_address_can_go_from_a_page_to_a_file_but_a_page_does_not_replace_a_file() {
    let server = TestServer::start().await;
    let origin = Origin::start().await;
    let alice = server.admin("alice").await;
    origin.set("/a", Route::html(article_page("As a page", "kettles")));
    let id = Uuid::now_v7();
    let path = format!("/documents/{id}");
    alice
        .put(&path, &json!({"url": origin.url("/a"), "at": 1}))
        .await;
    server.settle().await;
    assert_eq!(alice.get(&path).await.json["kind"], "article");

    origin.set(
        "/a",
        Route::new(200, "application/pdf", pdf("As a file.", "")),
    );
    alice.post(&format!("{path}/refetch"), &json!({})).await;
    server.settle().await;
    let file = alice.get(&path).await.json;
    assert_eq!(
        (&file["kind"], &file["content_state"]),
        (&json!("pdf"), &json!("ready"))
    );

    origin.set(
        "/a",
        Route::html(article_page("Please sign in", "sessions")),
    );
    alice.post(&format!("{path}/refetch"), &json!({})).await;
    server.settle().await;
    let kept = alice.get(&path).await.json;
    assert_eq!(
        (&kept["kind"], &kept["content_state"]),
        (&json!("pdf"), &json!("failed"))
    );
    let content = alice.get(&format!("{path}/content")).await.json;
    assert!(content["html"].as_str().unwrap().contains("As a file."));
    assert_eq!(
        alice.get(&format!("{path}/file")).await.status,
        StatusCode::OK
    );
}

#[tokio::test]
async fn a_locked_file_behind_an_address_fails_without_more_tries() {
    let server = TestServer::start().await;
    let origin = Origin::start().await;
    let alice = server.admin("alice").await;
    origin.set(
        "/a.pdf",
        Route::new(200, "application/pdf", "%PDF-1.7 broken"),
    );
    let id = Uuid::now_v7();
    alice
        .put(
            &format!("/documents/{id}"),
            &json!({"url": origin.url("/a.pdf"), "at": 1}),
        )
        .await;
    server.settle().await;
    let document = alice.get(&format!("/documents/{id}")).await.json;
    assert_eq!(document["content_state"], "failed");
    server.advance(DAY);
    server.settle().await;
    assert_eq!(origin.hit_count("/a.pdf"), 1);
}

#[tokio::test]
async fn a_feed_entry_that_links_to_a_file_keeps_its_teaser_until_the_person_asks() {
    let server = TestServer::start().await;
    let origin = Origin::start().await;
    let alice = server.admin("alice").await;
    origin.set("/paper.pdf", Route::new(200, "application/pdf", PAPER));
    let link = origin.url("/paper.pdf");
    let when = date(1);
    let items = [Item {
        guid: "p",
        title: "A new paper",
        link: &link,
        html: "<p>In short.</p>",
        date: &when,
    }];
    origin.set("/feed", Route::feed(rss("Papers", &items)));
    alice
        .put(
            &format!("/subscriptions/{}", Uuid::now_v7()),
            &json!({"feed_url": origin.url("/feed")}),
        )
        .await;
    server.settle().await;
    let list = alice.get("/documents").await.json;
    let entry = &list["documents"][0];
    assert_eq!(
        (&entry["kind"], &entry["content_state"]),
        (&json!("article"), &json!("failed"))
    );

    let id = id_of(entry);
    alice
        .post(&format!("/documents/{id}/refetch"), &json!({}))
        .await;
    server.settle().await;
    let document = alice.get(&format!("/documents/{id}")).await.json;
    assert_eq!(
        (&document["kind"], &document["content_state"]),
        (&json!("pdf"), &json!("ready"))
    );
    assert_eq!(
        document["title"], "A new paper",
        "the feed names its own entries"
    );

    server.advance(DAY);
    server.settle().await;
    let later = alice.get(&format!("/documents/{id}")).await.json;
    assert_eq!(
        later["content_id"], document["content_id"],
        "a later poll leaves it"
    );
}

#[tokio::test]
async fn a_sent_file_can_be_read_again() {
    let server = TestServer::start().await;
    let alice = server.admin("alice").await;
    let sent = send(&alice, "a.pdf", &pdf("Read me twice.", "")).await;
    let id = id_of(&sent.json);
    let queued = alice
        .post(&format!("/documents/{id}/refetch"), &json!({}))
        .await;
    assert_eq!(queued.status, StatusCode::ACCEPTED);
    server.settle().await;
    let content = alice.get(&format!("/documents/{id}/content")).await.json;
    assert!(content["html"].as_str().unwrap().contains("Read me twice."));
    assert_eq!(
        alice.get(&format!("/documents/{id}/pages")).await.status,
        StatusCode::OK
    );
}

#[tokio::test]
async fn a_highlight_made_offline_brings_a_deleted_file_back() {
    let server = TestServer::start().await;
    let alice = server.admin("alice").await;
    let sent = send(&alice, "a.pdf", &pdf("Keep this line.", "")).await;
    let id = id_of(&sent.json);
    alice.delete(&format!("/documents/{id}")).await;
    let highlight = Uuid::now_v7();
    let made = alice
        .put(
            &format!("/highlights/{highlight}"),
            &json!({"document_id": id, "quote": "Keep this", "at": 10}),
        )
        .await;
    assert_eq!(made.status, StatusCode::CREATED, "{}", made.json);
    assert_eq!(made.json["document_id"], id.to_string());
    server.settle().await;
    let back = alice.get(&format!("/documents/{id}")).await.json;
    assert_eq!(back["content_state"], "ready", "{back}");
    assert_eq!(back["kind"], "pdf");
    let content = alice.get(&format!("/documents/{id}/content")).await.json;
    assert!(
        content["html"]
            .as_str()
            .unwrap()
            .contains("Keep this line.")
    );
}

#[tokio::test]
async fn files_are_copied_to_the_backups_and_go_two_weeks_after_the_last_document() {
    let server = TestServer::start().await;
    let alice = server.admin("alice").await;
    let bob = server.member(&alice, "bob").await;
    let bytes = pdf("Shared by two.", "");
    let alices = id_of(&send(&alice, "a.pdf", &bytes).await.json);
    let bobs = id_of(&send(&bob, "a.pdf", &bytes).await.json);
    server.settle().await;
    assert_eq!(on_disk(&server), (1, 1));
    assert_eq!(
        std::fs::read(&stored(&server.dir.join("backups/files"))[0]).unwrap(),
        bytes
    );

    alice.delete(&format!("/documents/{alices}")).await;
    server.advance(20 * DAY);
    server.settle().await;
    assert_eq!(on_disk(&server), (1, 1), "the other person still has it");

    server
        .store()
        .write(move |tx| {
            store::delete_document(tx, bob.id, bobs, doppio_server::now_ms() + 20 * DAY)
        })
        .await
        .unwrap();
    for days in [1, 14] {
        server.advance(days * DAY);
        server.settle().await;
        assert_eq!(on_disk(&server), (1, 1), "a backup may need it");
    }
    server.advance(DAY);
    server.settle().await;
    assert_eq!(on_disk(&server), (0, 0));
}

#[tokio::test]
async fn a_torn_idle_timestamp_cannot_expire_a_file_and_its_backup_early() {
    let server = TestServer::start().await;
    let alice = server.admin("alice").await;
    let paper = pdf("Still needed by yesterday's copy.", "");
    let id = id_of(&send(&alice, "a.pdf", &paper).await.json);
    server.advance(DAY);
    server.settle().await;
    alice.delete(&format!("/documents/{id}")).await;
    server.advance(DAY);
    server.settle().await;
    let note = &stored(&server.dir.join("files/idle"))[0];
    let time = std::fs::read(note).unwrap();
    std::fs::write(note, &time[..time.len() - 1]).unwrap();

    for days in [1, 14] {
        server.advance(days * DAY);
        server.settle().await;
        assert_eq!(on_disk(&server), (1, 1));
        assert_eq!(
            std::fs::read(&stored(&server.dir.join("backups/files"))[0]).unwrap(),
            paper
        );
    }
    server.advance(DAY);
    server.settle().await;
    assert_eq!(on_disk(&server), (0, 0));
}

#[tokio::test]
async fn daily_verification_repairs_equal_length_damage_only_from_a_good_original() {
    let server = TestServer::start().await;
    let alice = server.admin("alice").await;
    let paper = pdf("A line that matters.", "");
    send(&alice, "paper.pdf", &paper).await;
    server.advance(DAY);
    server.settle().await;
    let source = &stored(&server.dir.join("files"))[0];
    let copy = &stored(&server.dir.join("backups/files"))[0];
    let latest = || {
        stored(&server.dir.join("backups"))
            .into_iter()
            .filter(|path| path.extension().is_some_and(|ext| ext == "db"))
            .max()
            .unwrap()
    };
    let mut damaged = paper.clone();
    damaged[30] ^= 1;

    std::fs::write(copy, &damaged).unwrap();
    server.advance(DAY);
    server.settle().await;
    assert!(
        std::fs::read(copy).unwrap() == paper,
        "the backup still has the wrong bytes"
    );
    assert!(verify(&latest(), None).status.success());

    std::fs::write(source, &damaged).unwrap();
    server.advance(DAY);
    server.settle().await;
    assert!(
        std::fs::read(copy).unwrap() == paper,
        "lost the last good copy"
    );
    assert!(verify(&latest(), None).status.success());
}

#[tokio::test]
async fn an_incomplete_file_backup_is_replaced_only_with_a_complete_original() {
    let mut server = TestServer::start().await;
    let alice = server.admin("alice").await;
    let paper = pdf("The surviving copy.", "");
    send(&alice, "a.pdf", &paper).await;
    server.advance(DAY);
    server.settle().await;
    server.stop().await;
    let source = &stored(&server.dir.join("files"))[0];
    let copy = &stored(&server.dir.join("backups/files"))[0];

    std::fs::write(copy, &paper[..20]).unwrap();
    server.restart().await;
    server.advance(DAY);
    server.settle().await;
    server.stop().await;
    assert_eq!(std::fs::read(copy).unwrap(), paper);

    std::fs::write(source, &paper[..24]).unwrap();
    server.restart().await;
    server.advance(DAY);
    server.settle().await;
    assert_eq!(std::fs::read(copy).unwrap(), paper);
}

#[tokio::test]
async fn copies_outlive_a_data_directory_that_lost_its_files() {
    let mut server = TestServer::start().await;
    let alice = server.admin("alice").await;
    send(&alice, "a.pdf", &pdf("Only copy.", "")).await;
    server.settle().await;
    server.stop().await;
    std::fs::remove_dir_all(server.dir.join("files")).unwrap();
    server.restart().await;
    server.advance(30 * DAY);
    server.settle().await;
    assert_eq!(on_disk(&server), (0, 1));
}

#[tokio::test]
async fn a_file_that_arrives_goes_where_it_is_asked_to() {
    let server = TestServer::start().await;
    let alice = server.admin("alice").await;
    let to = |place: &str| format!("/documents/{}/file?at=1&location={place}", Uuid::now_v7());
    let later = alice
        .send(
            alice
                .request(Method::PUT, &to("later"))
                .body(pdf("Later.", "")),
        )
        .await;
    assert_eq!(later.json["location"], "later");
    let feed = alice
        .send(
            alice
                .request(Method::PUT, &to("feed"))
                .body(pdf("Feed.", "")),
        )
        .await;
    assert_eq!(feed.status, StatusCode::BAD_REQUEST);
}

fn copy_of(server: &TestServer) -> PathBuf {
    stored(&server.dir.join("backups"))
        .into_iter()
        .find(|path| {
            path.file_name()
                .unwrap()
                .to_str()
                .unwrap()
                .starts_with("doppio-")
        })
        .unwrap()
}

fn put_back(server: &TestServer, copy: &Path) {
    let db = server.dir.join("doppio.db");
    for end in ["-wal", "-shm"] {
        std::fs::remove_file(server.dir.join(format!("doppio.db{end}"))).ok();
    }
    std::fs::copy(copy, db).unwrap();
}

#[tokio::test]
async fn a_replacement_backup_disk_gets_the_whole_library_on_the_next_retry() {
    const HOUR: i64 = DAY / 24;
    let mut server = TestServer::start().await;
    let alice = server.admin("alice").await;
    let first = pdf("Already copied.", "");
    let second = pdf("While the disk was away.", "");
    let first_id = id_of(&send(&alice, "one.pdf", &first).await.json);
    server.advance(DAY - server.clock.now().rem_euclid(DAY) + HOUR);
    server.settle().await;
    assert_eq!(on_disk(&server), (1, 1));

    let backups = server.dir.join("backups");
    std::fs::rename(&backups, server.dir.join("old-backups")).unwrap();
    std::fs::write(&backups, "unavailable").unwrap();
    let second_id = id_of(&send(&alice, "two.pdf", &second).await.json);
    server.advance(HOUR);
    server.settle().await;
    assert_eq!(std::fs::read_to_string(&backups).unwrap(), "unavailable");
    std::fs::remove_file(&backups).unwrap();
    std::fs::create_dir(&backups).unwrap();
    server.advance(HOUR - 1);
    server.settle().await;
    assert_eq!(on_disk(&server), (2, 0));
    server.advance(1);
    server.settle().await;
    assert_eq!(on_disk(&server), (2, 2));

    server.stop().await;
    put_back(&server, &copy_of(&server));
    std::fs::rename(server.dir.join("files"), server.dir.join("old-files")).unwrap();
    std::fs::rename(backups.join("files"), server.dir.join("files")).unwrap();
    server.restart().await;
    for (id, bytes) in [(first_id, first), (second_id, second)] {
        let path = format!("/api/v1/documents/{id}/file");
        let (status, _, restored) = fetch(&server, &alice, &path).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(restored, bytes);
    }
}

#[tokio::test]
async fn restoring_an_older_backup_keeps_the_files_added_since() {
    let mut server = TestServer::start().await;
    let alice = server.admin("alice").await;
    server.settle().await;
    let older = copy_of(&server);
    send(&alice, "a.pdf", &pdf("Added after the copy.", "")).await;
    server.advance(2 * DAY);
    server.settle().await;
    assert_eq!(on_disk(&server), (1, 1), "in use and copied");
    server.stop().await;
    put_back(&server, &older);
    server.restart().await;
    server.settle().await;
    assert_eq!(on_disk(&server), (1, 1), "nobody deleted a document");
}

#[tokio::test]
async fn starting_with_an_empty_database_keeps_the_files() {
    let mut server = TestServer::start().await;
    let alice = server.admin("alice").await;
    send(&alice, "a.pdf", &pdf("The database went missing.", "")).await;
    server.advance(2 * DAY);
    server.settle().await;
    assert_eq!(on_disk(&server), (1, 1));
    server.stop().await;
    for end in ["", "-wal", "-shm"] {
        std::fs::remove_file(server.dir.join(format!("doppio.db{end}"))).ok();
    }
    server.restart().await;
    server.settle().await;
    assert_eq!(on_disk(&server), (1, 1));
}

#[tokio::test]
async fn a_refetch_that_gets_a_page_keeps_the_file_for_15_days() {
    let mut server = TestServer::start().await;
    let origin = Origin::start().await;
    let alice = server.admin("alice").await;
    origin.set(
        "/a",
        Route::new(200, "application/pdf", pdf("As a file.", "")),
    );
    let id = Uuid::now_v7();
    alice
        .put(
            &format!("/documents/{id}"),
            &json!({"url": origin.url("/a"), "at": 1}),
        )
        .await;
    server.settle().await;
    server.advance(DAY);
    server.settle().await;
    let copies = stored(&server.dir.join("backups"));
    let with_file = copies.last().unwrap().clone();
    assert_eq!(on_disk(&server), (1, 1));
    origin.set(
        "/a",
        Route::html(article_page("Please sign in", "session expired")),
    );
    alice
        .post(&format!("/documents/{id}/refetch"), &json!({}))
        .await;
    server.settle().await;
    server.advance(DAY + 1000);
    server.settle().await;
    let kept = on_disk(&server);
    server.stop().await;
    put_back(&server, &with_file);
    server.restart().await;
    let file = alice_after(&server, &alice, &format!("/documents/{id}/file")).await;
    assert_eq!(
        (kept, file.0),
        ((1, 1), StatusCode::OK),
        "a two day old backup needs it"
    );
}

async fn alice_after(server: &TestServer, alice: &Account, path: &str) -> (StatusCode, String) {
    let reply = server
        .client
        .get(server.api(path))
        .bearer_auth(&alice.token)
        .send()
        .await
        .unwrap();
    (
        reply.status(),
        String::from_utf8_lossy(&reply.bytes().await.unwrap()).into_owned(),
    )
}

#[tokio::test]
async fn sending_a_file_again_mends_a_document_that_lost_its_body() {
    let server = TestServer::start().await;
    let alice = server.admin("alice").await;
    let bytes = pdf("Keep this line.", "");
    let sent = send(&alice, "a.pdf", &bytes).await;
    let id = id_of(&sent.json);
    alice.delete(&format!("/documents/{id}")).await;
    outlast_the_files(&server).await;
    assert_eq!(on_disk(&server), (0, 0));
    alice
        .put(
            &format!("/highlights/{}", Uuid::now_v7()),
            &json!({"document_id": id, "quote": "Keep this", "at": 10}),
        )
        .await;
    for _ in 0..6 {
        server.settle().await;
        server.advance(DAY);
    }
    let back = alice.get(&format!("/documents/{id}")).await.json;
    assert_eq!(back["content_state"], "failed");
    let again = send(&alice, "a.pdf", &bytes).await;
    assert_eq!(again.status, StatusCode::OK);
    server.settle().await;
    let content = alice.get(&format!("/documents/{id}/content")).await.json;
    let state = alice.get(&format!("/documents/{id}")).await.json["content_state"].clone();
    assert!(
        content["html"]
            .as_str()
            .unwrap()
            .contains("Keep this line."),
        "answered 200, but the document is {state} with {content}"
    );
}

#[tokio::test]
async fn a_saved_pdf_that_was_swept_is_fetched_from_its_address() {
    let server = TestServer::start().await;
    let origin = Origin::start().await;
    let alice = server.admin("alice").await;
    origin.set(
        "/a",
        Route::new(200, "application/pdf", pdf("On the web.", "")),
    );
    let id = Uuid::now_v7();
    alice
        .put(
            &format!("/documents/{id}"),
            &json!({"url": origin.url("/a"), "at": 1}),
        )
        .await;
    server.settle().await;
    alice.delete(&format!("/documents/{id}")).await;
    outlast_the_files(&server).await;
    assert_eq!(on_disk(&server), (0, 0));
    alice
        .put(
            &format!("/highlights/{}", Uuid::now_v7()),
            &json!({"document_id": id, "quote": "On the", "at": 10}),
        )
        .await;
    for _ in 0..6 {
        server.settle().await;
        server.advance(DAY);
    }
    let back = alice.get(&format!("/documents/{id}")).await.json;
    assert_eq!(
        (&back["content_state"], origin.hit_count("/a")),
        (&json!("ready"), 2)
    );
}

#[tokio::test]
async fn a_page_about_pdf_files_is_still_a_page() {
    let server = TestServer::start().await;
    let origin = Origin::start().await;
    let alice = server.admin("alice").await;
    origin.set(
        "/a",
        Route::html(article_page("What the %PDF-1.7 header means", "kettles")),
    );
    let id = Uuid::now_v7();
    alice
        .put(
            &format!("/documents/{id}"),
            &json!({"url": origin.url("/a"), "at": 1}),
        )
        .await;
    server.settle().await;
    let back = alice.get(&format!("/documents/{id}")).await.json;
    assert_eq!(back["content_state"], "ready");
}

#[tokio::test]
async fn a_file_that_is_sent_again_starts_its_time_anew() {
    let server = TestServer::start().await;
    let alice = server.admin("alice").await;
    let bytes = pdf("Back and forth.", "");
    for _ in 0..2 {
        let id = id_of(&send(&alice, "a.pdf", &bytes).await.json);
        alice.delete(&format!("/documents/{id}")).await;
        for days in [1, 10] {
            server.advance(days * DAY);
            server.settle().await;
            assert_eq!(on_disk(&server), (1, 1));
        }
    }
}

#[tokio::test]
async fn a_file_that_cannot_be_copied_does_not_keep_others_from_the_backups() {
    let server = TestServer::start().await;
    let alice = server.admin("alice").await;
    for words in ["One.", "Two.", "Three."] {
        send(&alice, "a.pdf", &pdf(words, "")).await;
    }
    let files = stored(&server.dir.join("files"));
    // A directory is in the way of the first copy.
    let name = files[0].file_name().unwrap().to_str().unwrap();
    let in_the_way = server
        .dir
        .join("backups/files")
        .join(format!("{name}.part"));
    std::fs::create_dir_all(&in_the_way).unwrap();
    server.advance(DAY);
    server.settle().await;
    assert_eq!(on_disk(&server), (3, 2));
}

fn verify(snapshot: &Path, files: Option<&Path>) -> std::process::Output {
    std::process::Command::new(env!("CARGO_BIN_EXE_doppio"))
        .arg("verify-backup")
        .arg(snapshot)
        .args(files)
        .output()
        .unwrap()
}

#[tokio::test]
async fn verifying_a_snapshot_checks_shared_originals_once_without_changing_the_backup() {
    let mut server = TestServer::start().await;
    let alice = server.admin("alice").await;
    let bob = server.member(&alice, "bob").await;
    let bytes = pdf("The private passage.", "");
    let book = epub("The essay", &["<p>Beyond the hill.</p>"], &[]);
    send(&alice, "a.pdf", &bytes).await;
    send(&bob, "private-name.pdf", &bytes).await;
    send(&bob, "b.epub", &book).await;
    server.settle().await;
    let db = server.stop().await;
    let backups = server.dir.join("backups");
    let files = backups.join("files");
    store::back_up_daily(&db, &backups, 0).unwrap();
    let snapshot = backups.join("doppio-1970-01-01.db");
    let renamed = backups.join("copy #1 ? x.db");
    std::fs::rename(snapshot, &renamed).unwrap();
    let original = std::fs::read(&renamed).unwrap();
    let before = stored(&backups);
    let result = verify(&renamed, None);
    assert!(result.status.success(), "{result:?}");
    assert_eq!(
        result.stdout,
        b"Checked the database and 2 original files.\n"
    );
    assert!(result.stderr.is_empty());
    assert_eq!(stored(&backups), before);
    assert_eq!(std::fs::read(&renamed).unwrap(), original);

    let file = stored(&files)
        .into_iter()
        .find(|p| std::fs::read(p).unwrap() == bytes)
        .unwrap();
    let mut damaged = bytes.clone();
    damaged[30] ^= 1;
    std::fs::write(&file, &damaged).unwrap();
    let result = verify(&renamed, None);
    assert!(!result.status.success());
    let why = String::from_utf8(result.stderr).unwrap();
    assert!(why.contains("does not match"), "{why}");
    assert!(!why.contains("private-name") && !why.contains("alice"));
    assert_eq!(std::fs::read(&file).unwrap(), damaged);
    assert!(
        verify(&renamed, Some(&server.dir.join("files")))
            .status
            .success()
    );

    std::fs::remove_file(&file).unwrap();
    assert!(!verify(&renamed, None).status.success());
    std::os::unix::fs::symlink(
        server.dir.join("files").join(file.file_name().unwrap()),
        &file,
    )
    .unwrap();
    assert!(!verify(&renamed, None).status.success());
    assert_eq!(std::fs::read(&renamed).unwrap(), original);
}

#[tokio::test]
async fn verification_rejects_a_truncated_database_and_an_incomplete_set_of_file_records() {
    let mut server = TestServer::start().await;
    let alice = server.admin("alice").await;
    send(&alice, "paper.pdf", &pdf("Keep this.", "")).await;
    server.settle().await;
    let db = server.stop().await;
    let backups = server.dir.join("backups");
    store::back_up_daily(&db, &backups, 0).unwrap();
    let copy = backups.join("doppio-1970-01-01.db");
    assert!(verify(&copy, None).status.success());
    std::fs::write(copy.with_extension("db-wal"), b"leftover").unwrap();
    assert!(!verify(&copy, None).status.success());
    std::fs::remove_file(copy.with_extension("db-wal")).unwrap();
    rusqlite::Connection::open(&copy)
        .unwrap()
        .execute("DELETE FROM files", [])
        .unwrap();
    let result = verify(&copy, None);
    assert!(!result.status.success());
    assert!(
        String::from_utf8(result.stderr)
            .unwrap()
            .contains("no original file record")
    );
    std::fs::File::options()
        .write(true)
        .open(&copy)
        .unwrap()
        .set_len(96)
        .unwrap();
    assert!(!verify(&copy, None).status.success());
    assert_eq!(copy.metadata().unwrap().len(), 96);
    let absent = backups.join("absent.db");
    assert!(!verify(&absent, None).status.success());
    assert!(!absent.exists());
}

fn recover(snapshot: &Path, user: &str, id: Uuid, to: &Path) -> std::process::Output {
    std::process::Command::new(env!("CARGO_BIN_EXE_doppio"))
        .arg("recover-article")
        .arg(snapshot)
        .arg(user)
        .arg(id.to_string())
        .arg(to)
        .output()
        .unwrap()
}

#[tokio::test]
async fn recovering_one_article_keeps_its_notes_and_leaves_the_other_accounts_files_alone() {
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    let mut server = TestServer::start().await;
    let alice = server.admin("alice").await;
    let bob = server.member(&alice, "bob").await;
    let paper = pdf("Keep this line.", "");
    let id = id_of(&send(&alice, "notes.pdf", &paper).await.json);
    let other = id_of(&send(&bob, "other.pdf", &paper).await.json);
    let unrelated = epub("Private", &["<p>This stays with Bob.</p>"], &[]);
    send(&bob, "another.epub", &unrelated).await;
    server.settle().await;
    let mut marks = vec![];
    for (account, doc, note) in [
        (&alice, id, "private note"),
        (&alice, id, "second"),
        (&bob, other, "Bob only"),
    ] {
        let mark = account.put(&format!("/highlights/{}", Uuid::now_v7()), &json!({
            "document_id": doc, "quote": "Keep this", "at": 10, "note": note, "tags": ["travel"]
        })).await;
        assert_eq!(mark.status, StatusCode::CREATED, "{}", mark.json);
        if doc == id {
            marks.push(mark.json);
        }
    }
    let db = server.stop().await;
    let backups = server.dir.join("backups");
    store::back_up_daily(&db, &backups, 0).unwrap();
    let snapshot = backups.join("doppio-1970-01-01.db");
    let before = fs::read(&snapshot).unwrap();
    let to = server.dir.join("recovered");
    let index = server.dir.join("index");
    let listed = std::process::Command::new(env!("CARGO_BIN_EXE_doppio"))
        .arg("list-backup-articles")
        .arg(&snapshot)
        .arg("alice")
        .arg(&index)
        .output()
        .unwrap();
    assert!(listed.status.success(), "{listed:?}");
    let rows: Vec<Value> =
        serde_json::from_slice(&fs::read(index.join("articles.json")).unwrap()).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["id"], id.to_string());
    assert!(rows[0]["title"].is_string());
    assert_eq!(rows[0]["highlights"], 2);
    assert_eq!(rows[0].as_object().unwrap().len(), 3);
    for wrong in ["bob", "absent"] {
        let result = recover(&snapshot, wrong, id, &to);
        assert!(!result.status.success());
        assert!(!to.exists());
    }
    for path in stored(&backups.join("files")) {
        if fs::read(&path).unwrap() == unrelated {
            fs::remove_file(path).unwrap();
        }
    }
    let result = recover(&snapshot, "alice", id, &to);
    assert!(result.status.success(), "{result:?}");
    assert!(
        !String::from_utf8(result.stdout)
            .unwrap()
            .contains("private note")
    );
    assert_eq!(fs::read_dir(&to).unwrap().count(), 4);
    assert_eq!(fs::read(to.join("original.pdf")).unwrap(), paper);
    assert!(
        fs::read_to_string(to.join("article.txt"))
            .unwrap()
            .contains("Keep this")
    );
    let read_json =
        |file| serde_json::from_slice::<Value>(&fs::read(to.join(file)).unwrap()).unwrap();
    assert_eq!(read_json("document.json")["id"], id.to_string());
    let highlights = read_json("highlights.json");
    assert_eq!(highlights.as_array().unwrap().len(), 2);
    for mark in marks {
        assert!(highlights.as_array().unwrap().contains(&mark));
    }
    for file in fs::read_dir(&to).unwrap() {
        assert_eq!(
            file.unwrap().metadata().unwrap().permissions().mode() & 0o777,
            0o600
        );
    }
    assert_eq!(to.metadata().unwrap().permissions().mode() & 0o777, 0o700);
    assert!(!recover(&snapshot, "alice", id, &to).status.success());
    assert_eq!(read_json("highlights.json"), highlights);
    assert!(fs::read(&snapshot).unwrap() == before);
    let original = stored(&backups.join("files")).pop().unwrap();
    fs::write(original, vec![0; paper.len()]).unwrap();
    let broken = server.dir.join("broken");
    assert!(!recover(&snapshot, "alice", id, &broken).status.success());
    assert!(!broken.exists());
    let text = std::process::Command::new(env!("CARGO_BIN_EXE_doppio"))
        .arg("recover-article")
        .arg(&snapshot)
        .arg("alice")
        .arg(id.to_string())
        .arg(&broken)
        .arg("--text-only")
        .output()
        .unwrap();
    assert!(text.status.success(), "{text:?}");
    assert_eq!(fs::read_dir(&broken).unwrap().count(), 3);
    assert_eq!(
        fs::read(broken.join("highlights.json")).unwrap(),
        fs::read(to.join("highlights.json")).unwrap()
    );
}

fn stage(snapshot: &Path, to: &Path) -> std::process::Output {
    std::process::Command::new(env!("CARGO_BIN_EXE_doppio"))
        .arg("stage-backup")
        .arg(snapshot)
        .arg(to)
        .output()
        .unwrap()
}

#[tokio::test]
async fn a_staged_backup_opens_in_a_fresh_server_and_contains_only_the_needed_originals() {
    use std::os::unix::fs::PermissionsExt;
    let mut server = TestServer::start().await;
    let alice = server.admin("alice").await;
    let bob = server.member(&alice, "bob").await;
    let paper = pdf("A private paper.", "");
    let id = id_of(&send(&alice, "essay.pdf", &paper).await.json);
    send(&bob, "another.pdf", &paper).await;
    let book = epub("The essay", &["<p>Beyond the hill.</p>"], &[]);
    send(&bob, "b.epub", &book).await;
    server.settle().await;
    let db = server.stop().await;
    let backups = server.dir.join("backups");
    store::back_up_daily(&db, &backups, 0).unwrap();
    let snapshot = backups.join("doppio-1970-01-01.db");
    let source = std::fs::read(&snapshot).unwrap();
    let files = backups.join("files");
    std::fs::write(files.join("a".repeat(64)), b"unused").unwrap();
    let to = server.dir.join("private staging");
    let result = stage(&snapshot, &to);
    assert!(result.status.success(), "{result:?}");
    assert!(
        String::from_utf8(result.stdout)
            .unwrap()
            .contains("2 original files")
    );
    let staged = to.join("doppio.db");
    assert!(std::fs::read(&staged).unwrap() == source);
    assert!(std::fs::read(&snapshot).unwrap() == source);
    assert_eq!(stored(&to), std::slice::from_ref(&staged));
    assert_eq!(std::fs::read_dir(&to).unwrap().count(), 2);
    let originals = stored(&to.join("files"));
    assert_eq!(originals.len(), 2);
    for path in [&to, &staged, &to.join("files")]
        .into_iter()
        .chain(&originals)
    {
        assert_eq!(path.metadata().unwrap().permissions().mode() & 0o077, 0);
    }
    assert!(!stage(&snapshot, &to).status.success());
    assert!(std::fs::read(&staged).unwrap() == source);

    let bad = server.dir.join("bad");
    let original = files.join(originals[0].file_name().unwrap());
    std::fs::write(&original, b"broken").unwrap();
    assert!(!stage(&snapshot, &bad).status.success());
    assert!(!bad.exists());
    assert!(verify(&staged, None).status.success());

    let mut restored = TestServer::start_custom(|config, _| config.data_dir = to).await;
    let alice = restored.rejoin(&alice);
    let path = format!("/api/v1/documents/{id}/file");
    let (status, _, copy) = fetch(&restored, &alice, &path).await;
    assert_eq!(status, StatusCode::OK);
    assert!(copy == paper);
    assert_eq!(
        fetch(&restored, &restored.rejoin(&bob), &path).await.0,
        StatusCode::NOT_FOUND
    );
    restored.stop().await;
}
