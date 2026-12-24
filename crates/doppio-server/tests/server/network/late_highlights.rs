//! Highlights made offline that arrive after their article is gone or changed.

use doppio_server::test_support::TestServer;
use reqwest::StatusCode;
use serde_json::json;
use uuid::Uuid;

use super::{HOUR, documents, feed_xml, highlight, long_body, subscribe};
use crate::fixtures::{article_page, pdf};
use crate::origin::{Origin, Route};

#[tokio::test]
async fn a_highlight_made_offline_brings_back_an_article_that_unfollowing_removed() {
    let server = TestServer::start().await;
    let origin = Origin::start().await;
    let alice = server.admin("alice").await;
    let bob = server.member(&alice, "bob").await;
    origin.set("/feed", Route::feed(feed_xml("Late", "l", 3, &long_body())));
    let (_, subscription) = subscribe(&alice, &origin.url("/feed")).await;
    let before = documents(&alice, "?location=feed").await[0].clone();
    let id = before["id"].as_str().unwrap().to_owned();
    let subscription = subscription["id"].as_str().unwrap();
    alice
        .delete(&format!("/subscriptions/{subscription}"))
        .await;
    let gone = alice.get(&format!("/documents/{id}")).await;
    assert_eq!(gone.status, StatusCode::NOT_FOUND);
    let cursor = alice.get("/sync").await.json["cursor"].as_i64().unwrap();

    let quote = crate::fixtures::words("entry", 120);
    let quote = quote.split(' ').take(4).collect::<Vec<_>>().join(" ");
    let (status, _) = highlight(&bob, &id, &quote).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "it is still only alice's");
    let (status, made) = highlight(&alice, &id, &quote).await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(made["document_id"], id.as_str());
    assert_eq!(made["note"], "made offline");
    assert!(made["anchor"].is_object(), "it is placed in the text");

    let back = alice.get(&format!("/documents/{id}")).await.json;
    assert_eq!(back["content_state"], "ready");
    assert_eq!(back["title"], before["title"]);
    assert_eq!(back["url"], before["url"]);
    let changes = alice.get(&format!("/sync?cursor={cursor}")).await.json;
    let kinds: Vec<&str> = changes["changes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|change| change["type"].as_str().unwrap())
        .collect();
    assert_eq!(kinds, ["document", "highlight"], "every device hears of it");

    subscribe(&alice, &origin.url("/feed")).await;
    let all = documents(&alice, "?location=feed").await;
    assert_eq!(all.len(), 3, "following again does not make it twice");
}

#[tokio::test]
async fn a_late_highlight_on_a_pdf_from_a_feed_brings_back_the_file_and_its_pages() {
    let server = TestServer::start().await;
    let origin = Origin::start().await;
    let alice = server.admin("alice").await;
    let feed = feed_xml("Papers", "p", 1, "<p>In short.</p>")
        .replace("https://site.test/p/0", &origin.url("/paper.pdf"));
    origin.set("/feed", Route::feed(feed));
    origin.set(
        "/paper.pdf",
        Route::new(200, "application/pdf", pdf("Keep this line.", "")),
    );
    subscribe(&alice, &origin.url("/feed")).await;
    server.settle().await;
    let doc = documents(&alice, "").await.remove(0);
    let id = doc["id"].as_str().unwrap();
    let path = format!("/documents/{id}");
    alice.post(&format!("{path}/refetch"), &json!({})).await;
    server.settle().await;
    assert_eq!(alice.get(&path).await.json["kind"], "pdf");
    alice.delete(&path).await;

    let (status, _) = highlight(&alice, id, "Keep this line.").await;
    assert_eq!(status, StatusCode::CREATED);
    server.settle().await;
    let pages = alice.get(&format!("{path}/pages")).await;
    assert_eq!(pages.status, StatusCode::OK);
    let marks = alice.get("/highlights").await.json;
    assert_eq!(
        marks["highlights"][0]["anchor"]["content_id"],
        pages.json["content_id"]
    );
}

#[tokio::test]
async fn a_late_highlight_brings_back_the_address_and_title_of_the_body_it_uses() {
    let server = TestServer::start().await;
    let origin = Origin::start().await;
    let alice = server.admin("alice").await;
    let bob = server.member(&alice, "bob").await;
    origin.set("/feed", Route::feed(feed_xml("News", "n", 1, &long_body())));
    subscribe(&alice, &origin.url("/feed")).await;
    subscribe(&bob, &origin.url("/feed")).await;
    let doc = documents(&alice, "").await.remove(0);
    let id = doc["id"].as_str().unwrap();
    let path = format!("/documents/{id}");
    alice.delete(&path).await;
    let body = format!("<p>Corrected opening paragraph.</p>{}", long_body());
    let corrected = feed_xml("News", "n", 1, &body)
        .replace("n title 0", "Corrected headline")
        .replace("site.test/n/0", "site.test/corrected");
    origin.set("/feed", Route::feed(corrected));
    server.advance(HOUR);
    server.settle().await;
    let current = documents(&bob, "").await.remove(0);
    let (_, made) = highlight(&alice, id, "Corrected opening paragraph.").await;
    assert_eq!(made["anchor"]["content_id"], current["content_id"]);
    let back = alice.get(&path).await.json;
    for field in ["url", "title", "word_count", "excerpt", "content_id"] {
        assert_eq!(back[field], current[field], "{field}");
    }
}

#[tokio::test]
async fn a_late_highlight_joins_the_copy_that_following_again_made() {
    let server = TestServer::start().await;
    let origin = Origin::start().await;
    let alice = server.admin("alice").await;
    origin.set(
        "/feed",
        Route::feed(feed_xml("Twice", "t", 1, &long_body())),
    );
    let (_, first) = subscribe(&alice, &origin.url("/feed")).await;
    let old = documents(&alice, "").await[0]["id"].clone();
    alice
        .delete(&format!("/subscriptions/{}", first["id"].as_str().unwrap()))
        .await;
    subscribe(&alice, &origin.url("/feed")).await;
    let new = documents(&alice, "").await[0]["id"].clone();
    assert_ne!(old, new);

    let (status, made) = highlight(&alice, old.as_str().unwrap(), "anything").await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(made["document_id"], new);
    assert_eq!(documents(&alice, "").await.len(), 1);
}

#[tokio::test]
async fn a_late_highlight_on_a_deleted_page_fetches_the_page_again_and_finds_its_place() {
    let server = TestServer::start().await;
    let origin = Origin::start().await;
    let alice = server.admin("alice").await;
    origin.set("/a", Route::html(article_page("Kept", "kettles")));
    let id = Uuid::now_v7();
    let path = format!("/documents/{id}");
    alice
        .put(&path, &json!({"url": origin.url("/a"), "at": 1}))
        .await;
    server.settle().await;
    let before = alice.get(&format!("{path}/content")).await.json;
    let html = before["html"].as_str().unwrap();
    let start = html.find("<p>").unwrap() + 3;
    let quote: String = html[start..].chars().take(30).collect();
    alice.delete(&path).await;
    origin.set(
        "/a",
        Route::html(article_page("Kept", "kettles").replace("paragraph 5", "updated paragraph 5")),
    );
    server.advance(2 * 24 * HOUR);
    server.settle().await;

    let (status, made) = highlight(&alice, &id.to_string(), quote.trim()).await;
    assert_eq!(status, StatusCode::CREATED);
    assert!(
        made["anchor"].is_null(),
        "there is no text to place it in yet"
    );
    server.settle().await;
    let back = alice.get(&path).await.json;
    assert_eq!(back["content_state"], "ready");
    let after = alice.get(&format!("{path}/content")).await.json;
    assert_ne!(after["html"], before["html"]);
    assert_ne!(
        after["content_id"], before["content_id"],
        "an offline reader must fetch the changed body"
    );
    assert!(back["word_count"].as_i64().unwrap() > 0);
    let kept = alice
        .get(&format!("/highlights?document_id={id}"))
        .await
        .json;
    assert_eq!(kept["highlights"][0]["note"], "made offline");
    assert!(kept["highlights"][0]["anchor"].is_object());
}

#[tokio::test]
async fn a_late_highlight_brings_back_its_article_after_a_newer_copy_was_deleted() {
    let server = TestServer::start().await;
    let origin = Origin::start().await;
    let alice = server.admin("alice").await;
    origin.set(
        "/feed",
        Route::feed(feed_xml("Twice", "t", 1, &long_body())),
    );
    let url = origin.url("/feed");
    let (_, first) = subscribe(&alice, &url).await;
    let old = documents(&alice, "").await[0]["id"].clone();
    let first = first["id"].as_str().unwrap();
    alice.delete(&format!("/subscriptions/{first}")).await;
    let (_, second) = subscribe(&alice, &url).await;
    let copy = documents(&alice, "").await[0]["id"].clone();
    alice
        .delete(&format!("/documents/{}", copy.as_str().unwrap()))
        .await;

    let quote = crate::fixtures::words("entry", 4);
    let (status, made) = highlight(&alice, old.as_str().unwrap(), &quote).await;
    assert_eq!(status, StatusCode::CREATED, "{made:?}");
    assert_eq!(made["document_id"], old);
    assert!(made["anchor"].is_object(), "its text came back too");

    let second = second["id"].as_str().unwrap();
    alice.delete(&format!("/subscriptions/{second}")).await;
    subscribe(&alice, &url).await;
    server.advance(2 * HOUR);
    server.settle().await;
    let docs = documents(&alice, "").await;
    assert_eq!(docs.len(), 1, "the feed does not add another");
    assert_eq!(docs[0]["id"], old);
}

#[tokio::test]
async fn an_article_that_a_late_highlight_brought_back_is_not_made_again_by_its_feed() {
    let server = TestServer::start().await;
    let origin = Origin::start().await;
    let alice = server.admin("alice").await;
    let feed =
        feed_xml("Once", "o", 1, &long_body()).replace("<link>https://site.test/o/0</link>", "");
    origin.set("/feed", Route::feed(feed));
    let (_, subscription) = subscribe(&alice, &origin.url("/feed")).await;
    let id = documents(&alice, "").await[0]["id"].clone();
    let path = format!("/documents/{}", id.as_str().unwrap());
    alice.delete(&path).await;
    let (status, _) = highlight(&alice, id.as_str().unwrap(), "entry0 entry1").await;
    assert_eq!(status, StatusCode::CREATED);

    let subscription = subscription["id"].as_str().unwrap();
    alice
        .delete(&format!("/subscriptions/{subscription}"))
        .await;
    subscribe(&alice, &origin.url("/feed")).await;
    let docs = documents(&alice, "").await;
    assert_eq!(docs.len(), 1);
    assert_eq!(docs[0]["id"], id);
}

#[tokio::test]
async fn a_late_highlight_on_words_that_repeat_finds_the_right_ones_when_the_page_arrives() {
    let server = TestServer::start().await;
    let origin = Origin::start().await;
    let alice = server.admin("alice").await;
    origin.set("/a", Route::html(article_page("Kept", "kettles")));
    let id = Uuid::now_v7();
    let path = format!("/documents/{id}");
    let save = json!({"url": origin.url("/a"), "at": 1});
    alice.put(&path, &save).await;
    server.settle().await;
    alice.delete(&path).await;
    server.advance(2 * 24 * HOUR);
    server.settle().await;

    let quote = "of the article about kettles";
    let anchor = json!({"content_id": 0, "start": 0, "end": 1,
                        "prefix": "This is paragraph 3 ", "suffix": ". lorem0"});
    let highlight = format!("/highlights/{}", Uuid::now_v7());
    let made = alice
        .put(
            &highlight,
            &json!({"document_id": id, "quote": quote, "anchor": anchor, "at": 1}),
        )
        .await;
    assert_eq!(made.status, StatusCode::CREATED);
    assert!(made.json["anchor"].is_null());
    server.settle().await;
    let kept = alice.get("/highlights").await.json;
    let prefix = kept["highlights"][0]["anchor"]["prefix"].as_str().unwrap();
    assert!(prefix.ends_with("paragraph 3 "), "{prefix:?}");
}

#[tokio::test]
async fn a_highlight_without_a_place_gets_one_when_the_feed_corrects_the_article() {
    let server = TestServer::start().await;
    let origin = Origin::start().await;
    let alice = server.admin("alice").await;
    origin.set(
        "/feed",
        Route::feed(feed_xml("Fixed", "f", 1, &long_body())),
    );
    subscribe(&alice, &origin.url("/feed")).await;
    let id = documents(&alice, "").await[0]["id"].clone();
    let (_, made) = highlight(&alice, id.as_str().unwrap(), "words added later").await;
    assert!(made["anchor"].is_null());

    let corrected = format!("{}<p>These are words added later.</p>", long_body());
    origin.set("/feed", Route::feed(feed_xml("Fixed", "f", 1, &corrected)));
    server.advance(2 * HOUR);
    server.settle().await;
    let kept = alice.get("/highlights").await.json;
    let anchor = &kept["highlights"][0]["anchor"];
    assert_eq!(
        anchor["prefix"].as_str().map(|p| p.ends_with("These are ")),
        Some(true)
    );
}
