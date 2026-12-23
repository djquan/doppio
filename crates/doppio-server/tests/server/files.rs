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

fn image_addresses(html: &str) -> Vec<String> {
    html.split("src=\"")
        .skip(1)
        .filter_map(|rest| rest.split('"').next())
        .filter(|address| address.starts_with("/api/v1/images/"))
        .map(str::to_owned)
        .collect()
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

    server.advance(2 * DAY);
    server.settle().await;
    assert_eq!(on_disk(&server), (0, 0), "what was refused is not kept");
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
async fn an_address_can_change_between_a_page_and_a_file() {
    let server = TestServer::start().await;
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
    let path = format!("/documents/{id}");
    assert_eq!(alice.get(&path).await.json["kind"], "pdf");

    origin.set("/a", Route::html(article_page("As a page", "kettles")));
    alice.post(&format!("{path}/refetch"), &json!({})).await;
    server.settle().await;
    let page = alice.get(&path).await.json;
    assert_eq!(page["kind"], "article");
    assert_eq!(page["content_state"], "ready");
    assert_eq!(
        alice.get(&format!("{path}/pages")).await.status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        alice.get(&format!("{path}/file")).await.status,
        StatusCode::NOT_FOUND
    );

    origin.set(
        "/a",
        Route::new(200, "application/pdf", pdf("A file again.", "")),
    );
    alice.post(&format!("{path}/refetch"), &json!({})).await;
    server.settle().await;
    assert_eq!(alice.get(&path).await.json["kind"], "pdf");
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
    server.advance(13 * DAY);
    server.settle().await;
    assert_eq!(on_disk(&server), (1, 1), "a backup may need it");
    server.advance(3 * DAY);
    server.settle().await;
    assert_eq!(on_disk(&server), (0, 0));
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
