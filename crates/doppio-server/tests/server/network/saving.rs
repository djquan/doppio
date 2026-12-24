//! Pages a person saves or sends, and how they are fetched.

use std::time::Duration;

use doppio_server::store;
use doppio_server::test_support::{Account, TestServer};
use reqwest::StatusCode;
use serde_json::json;
use uuid::Uuid;

use super::{HOUR, body_of, documents, feed_xml, highlight, long_body, subscribe};
use crate::fixtures::{Item, article_page, date, rss};
use crate::origin::{Origin, Route};

async fn send_page(account: &Account, id: &str, url: &str, seed: &str) {
    let sent = account
        .put(
            &format!("/documents/{id}"),
            &json!({"url": url, "html": article_page("Sent", seed), "at": 2}),
        )
        .await;
    assert_eq!(sent.json["content_state"], "ready", "{}", sent.json);
}

fn teaser_feed(link: &str, teaser: &str) -> String {
    rss(
        "Walled",
        &[Item {
            guid: "wall-1",
            title: "Behind the wall",
            link,
            html: teaser,
            date: &date(10),
        }],
    )
}

#[tokio::test]
async fn saving_with_html_extracts_at_once_and_without_it_answers_pending_then_fills_in() {
    let server = TestServer::start().await;
    let origin = Origin::start().await;
    let alice = server.admin("alice").await;
    origin.set("/a", Route::html(article_page("The Real Title", "kettles")));
    let url = origin.url("/a");

    let id = Uuid::now_v7();
    let pending = alice
        .put(&format!("/documents/{id}"), &json!({"url": url, "at": 1}))
        .await;
    assert_eq!(pending.status, StatusCode::CREATED);
    assert_eq!(pending.json["content_state"], "pending");
    assert_eq!(
        pending.json["title"], url,
        "the url stands in for the title"
    );
    assert_eq!(pending.json["location"], "inbox");
    assert_eq!(
        origin.hit_count("/a"),
        0,
        "the answer did not wait for the fetch"
    );

    server.settle().await;
    let ready = alice.get(&format!("/documents/{id}")).await.json;
    assert_eq!(ready["content_state"], "ready");
    assert_eq!(ready["title"], "The Real Title");
    let body = alice.get(&format!("/documents/{id}/content")).await.json;
    assert!(body["html"].as_str().unwrap().contains("kettles"));

    let given = Uuid::now_v7();
    let direct = alice
        .put(
            &format!("/documents/{given}"),
            &json!({"url": "https://nowhere.invalid/x", "html": article_page("Sent Whole", "teapots"), "at": 1}),
        )
        .await;
    assert_eq!(direct.status, StatusCode::CREATED);
    assert_eq!(direct.json["content_state"], "ready");
    assert_eq!(direct.json["title"], "Sent Whole");
}

#[tokio::test]
async fn saving_the_same_url_twice_returns_the_first_document_and_fetches_once() {
    let server = TestServer::start().await;
    let origin = Origin::start().await;
    let alice = server.admin("alice").await;
    origin.set("/a", Route::html(article_page("Once", "kettles")));
    let first = Uuid::now_v7();
    let url = origin.url("/a");
    let created = alice
        .put(
            &format!("/documents/{first}"),
            &json!({"url": url, "at": 1}),
        )
        .await;
    assert_eq!(created.status, StatusCode::CREATED);
    let again = alice
        .put(
            &format!("/documents/{}", Uuid::now_v7()),
            &json!({"url": format!("{url}#section?utm_source=feed"), "location": "later", "at": 2}),
        )
        .await;
    assert_eq!(again.status, StatusCode::OK);
    assert_eq!(again.json["id"], first.to_string());
    assert_eq!(
        again.json["location"], "inbox",
        "a saved page keeps where it is"
    );
    let same_id = alice
        .put(
            &format!("/documents/{first}"),
            &json!({"url": url, "at": 1}),
        )
        .await;
    assert_eq!(same_id.status, StatusCode::OK);
    server.settle().await;
    assert_eq!(origin.hit_count("/a"), 1);
    assert_eq!(documents(&alice, "").await.len(), 1);
}

#[tokio::test]
async fn urls_that_differ_only_by_fragment_tracking_or_host_case_are_one_document() {
    let server = TestServer::start().await;
    let alice = server.admin("alice").await;
    let html = article_page("Same", "kettles");
    let put = |url: String| {
        let alice = alice.clone();
        let html = html.clone();
        async move {
            alice
                .put(
                    &format!("/documents/{}", Uuid::now_v7()),
                    &json!({"url": url, "html": html, "at": 1}),
                )
                .await
        }
    };
    let first = put("https://Example.TEST/post?id=7&utm_medium=x#top".into()).await;
    assert_eq!(first.status, StatusCode::CREATED);
    assert_eq!(first.json["url"], "https://example.test/post?id=7");
    for variant in [
        "https://example.test/post?id=7",
        "https://EXAMPLE.test/post?utm_source=a&id=7&fbclid=zz",
        "https://example.test/post?id=7#x",
    ] {
        let again = put(variant.into()).await;
        assert_eq!(again.status, StatusCode::OK, "{variant}");
        assert_eq!(again.json["id"], first.json["id"], "{variant}");
    }
    let different = put("https://example.test/post?id=8".into()).await;
    assert_eq!(different.status, StatusCode::CREATED);
}

#[tokio::test]
async fn saving_rejects_addresses_that_are_not_web_pages_and_the_feed_location() {
    let server = TestServer::start().await;
    let alice = server.admin("alice").await;
    for url in [
        "ftp://x.test/a",
        "javascript:alert(1)",
        "https://u:p@x.test/",
        "not a url",
        "",
    ] {
        let reply = alice
            .put(
                &format!("/documents/{}", Uuid::now_v7()),
                &json!({"url": url, "html": "<p>x</p>", "at": 1}),
            )
            .await;
        assert_eq!(reply.status, StatusCode::BAD_REQUEST, "{url:?}");
    }
    let reply = alice
        .put(
            &format!("/documents/{}", Uuid::now_v7()),
            &json!({"url": "https://x.test/", "html": "<p>x</p>", "location": "feed", "at": 1}),
        )
        .await;
    assert_eq!(reply.status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn a_page_sent_by_its_reader_replaces_the_login_page_the_server_got_and_only_once() {
    let server = TestServer::start().await;
    let origin = Origin::start().await;
    let alice = server.admin("alice").await;
    origin.set(
        "/members",
        Route::html(article_page("Sign in", "passwords")),
    );
    let id = Uuid::now_v7().to_string();
    let url = origin.url("/members");
    alice
        .put(
            &format!("/documents/{id}"),
            &json!({"url": url, "location": "later", "tags": ["work"], "at": 1}),
        )
        .await;
    server.settle().await;
    assert!(body_of(&alice, &id).await.contains("passwords"));

    let other = Uuid::now_v7();
    let page = json!({"url": url, "html": article_page("For Members", "kettles"), "at": 2});
    let reply = alice.put(&format!("/documents/{other}"), &page).await;
    assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json);
    assert_eq!(reply.json["id"], id, "it is the same article");
    assert_eq!(reply.json["title"], "For Members");
    assert_eq!(reply.json["location"], "later");
    assert_eq!(reply.json["tags"], json!(["work"]));
    let body = body_of(&alice, &id).await;
    assert!(body.contains("kettles") && !body.contains("passwords"));

    let again = alice.put(&format!("/documents/{other}"), &page).await;
    assert_eq!(again.status, StatusCode::OK);
    assert_eq!(again.json, reply.json, "a repeat changes nothing");

    let empty = json!({"url": url, "html": "<html><body></body></html>", "at": 3});
    let nothing = alice.put(&format!("/documents/{other}"), &empty).await;
    assert_eq!(nothing.status, StatusCode::OK);
    assert!(body_of(&alice, &id).await.contains("kettles"));
}

#[tokio::test]
async fn a_page_a_person_sent_is_only_replaced_when_they_ask() {
    let server = TestServer::start().await;
    let alice = server.admin("alice").await;
    let send = |title: &str, marker: &str, replace: bool| json!({"url": "https://nowhere.invalid/m", "html": article_page(title, marker), "replace": replace, "at": 1});
    let id = Uuid::now_v7().to_string();
    alice
        .put(&format!("/documents/{id}"), &send("Mine", "teapots", false))
        .await;

    for path in [id.clone(), Uuid::now_v7().to_string()] {
        let reply = alice
            .put(
                &format!("/documents/{path}"),
                &send("Sign in", "passwords", false),
            )
            .await;
        assert_eq!(reply.status, StatusCode::OK);
        assert_eq!(reply.json["title"], "Mine");
        assert!(body_of(&alice, &id).await.contains("teapots"));
    }

    let other = format!("/documents/{}", Uuid::now_v7());
    let blank = json!({"url": "https://nowhere.invalid/m", "html": "<body></body>", "replace": true, "at": 2});
    assert_eq!(
        alice.put(&other, &blank).await.status,
        StatusCode::BAD_REQUEST
    );
    let replaced = alice.put(&other, &send("Newer", "kettles", true)).await;
    assert_eq!(replaced.status, StatusCode::OK, "{:?}", replaced.json);
    assert_eq!(replaced.json["title"], "Newer");
    assert!(body_of(&alice, &id).await.contains("kettles"));
    let again = alice.put(&other, &send("Newer", "kettles", true)).await;
    assert_eq!(again.json, replaced.json, "a repeat changes nothing");
}

#[tokio::test]
async fn the_text_a_highlight_is_in_stays_and_asking_to_replace_it_says_so() {
    let server = TestServer::start().await;
    let origin = Origin::start().await;
    let alice = server.admin("alice").await;
    origin.set("/m", Route::html(article_page("Marked", "teapots")));
    let id = Uuid::now_v7().to_string();
    let path = format!("/documents/{id}");
    alice
        .put(&path, &json!({"url": origin.url("/m"), "at": 1}))
        .await;
    server.settle().await;
    let put = alice
        .put(
            &format!("/highlights/{}", Uuid::now_v7()),
            &json!({"document_id": id, "quote": "article about teapots", "color": "yellow", "at": 2}),
        )
        .await;
    assert!(put.status.is_success(), "{:?}", put.json);
    let send = |replace: bool| json!({"url": origin.url("/m"), "html": article_page("Marked", "kettles"), "replace": replace, "at": 3});
    assert_eq!(alice.put(&path, &send(false)).await.status, StatusCode::OK);
    assert_eq!(
        alice.put(&path, &send(true)).await.status,
        StatusCode::CONFLICT
    );
    assert!(body_of(&alice, &id).await.contains("teapots"));
}

#[tokio::test]
async fn two_pages_that_a_site_tells_apart_by_the_fragment_are_two_documents() {
    let server = TestServer::start().await;
    let origin = Origin::start().await;
    let alice = server.admin("alice").await;
    origin.set("/app", Route::html(article_page("App", "shell")));
    let mut ids = Vec::new();
    for note in ["alpha", "beta"] {
        let url = format!("{}#/{note}", origin.url("/app"));
        let reply = alice
            .put(
                &format!("/documents/{}", Uuid::now_v7()),
                &json!({"url": url, "html": article_page(note, note), "at": 1}),
            )
            .await;
        assert_eq!(reply.status, StatusCode::CREATED);
        assert_eq!(reply.json["url"], url);
        ids.push((reply.json["id"].as_str().unwrap().to_owned(), note));
    }
    for (id, note) in ids {
        assert!(body_of(&alice, &id).await.contains(note));
    }
    let fetched = Uuid::now_v7();
    let url = format!("{}#/gamma", origin.url("/app"));
    alice
        .put(
            &format!("/documents/{fetched}"),
            &json!({"url": url, "at": 1}),
        )
        .await;
    server.settle().await;
    assert!(
        body_of(&alice, &fetched.to_string())
            .await
            .contains("shell")
    );
}

#[tokio::test]
async fn deleting_a_saved_page_stops_its_scheduled_retries() {
    let server = TestServer::start().await;
    let origin = Origin::start().await;
    let alice = server.admin("alice").await;
    let path = format!("/documents/{}", Uuid::now_v7());
    origin.set("/gone", Route::status(503));
    alice
        .put(&path, &json!({"url": origin.url("/gone"), "at": 1}))
        .await;
    server.settle().await;
    assert_eq!(origin.hit_count("/gone"), 1);
    assert!(alice.delete(&path).await.status.is_success());
    server.advance(2 * HOUR);
    server.settle().await;
    assert_eq!(origin.hit_count("/gone"), 1);
    assert_eq!(alice.get(&path).await.status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn a_refetch_of_an_old_address_cannot_overwrite_a_corrected_feed_article() {
    let server = TestServer::start().await;
    let origin = Origin::start().await;
    let alice = server.admin("alice").await;
    origin.set("/old", Route::status(503));
    origin.set(
        "/feed",
        Route::feed(teaser_feed(&origin.url("/old"), &long_body())),
    );
    subscribe(&alice, &origin.url("/feed")).await;
    let doc = documents(&alice, "").await.remove(0);
    let id = doc["id"].as_str().unwrap();
    let path = format!("/documents/{id}");
    assert_eq!(
        alice
            .post(&format!("{path}/refetch"), &json!({}))
            .await
            .status,
        StatusCode::ACCEPTED
    );
    server.settle().await;
    assert_eq!(origin.hit_count("/old"), 1);

    origin.set(
        "/feed",
        Route::feed(teaser_feed(
            &origin.url("/new"),
            &long_body().replace("entry", "corrected"),
        )),
    );
    server.advance(HOUR / 2);
    server.settle().await;
    assert_eq!(alice.get(&path).await.json["url"], origin.url("/new"));
    origin.set("/old", Route::html(article_page("Old", "obsolete")));
    server.advance(HOUR);
    server.settle().await;
    assert!(body_of(&alice, id).await.contains("corrected"));
    assert_eq!(origin.hit_count("/old"), 1);
}

#[tokio::test]
async fn a_highlighted_teaser_stops_waiting_when_the_feed_supplies_the_full_article() {
    let server = TestServer::start().await;
    let origin = Origin::start().await;
    let alice = server.admin("alice").await;
    let link = origin.url("/post");
    origin.set("/post", Route::status(503));
    origin.set(
        "/feed",
        Route::feed(teaser_feed(&link, "<p>Keep this teaser</p>")),
    );
    subscribe(&alice, &origin.url("/feed")).await;
    server.settle().await;
    let doc = documents(&alice, "").await.remove(0);
    assert_eq!(doc["content_state"], "pending");
    let id = doc["id"].as_str().unwrap();
    let (_, mark) = highlight(&alice, id, "Keep this teaser").await;
    assert_eq!(mark["anchor"]["content_id"], doc["content_id"]);
    let cursor = alice.get("/sync").await.json["cursor"].clone();
    origin.set("/feed", Route::feed(teaser_feed(&link, &long_body())));
    server.advance(HOUR / 2);
    server.settle().await;
    let after = alice.get(&format!("/documents/{id}")).await.json;
    assert_eq!(after["content_state"], "ready");
    assert_eq!(after["content_id"], doc["content_id"]);
    assert!(body_of(&alice, id).await.contains("Keep this teaser"));
    let changes = alice.get(&format!("/sync?cursor={cursor}")).await.json;
    assert_eq!(changes["changes"][0]["document"], after);
}

#[tokio::test]
async fn a_saved_page_that_cannot_be_fetched_keeps_the_url_and_ends_failed_after_three_retries() {
    let server = TestServer::start().await;
    let origin = Origin::start().await;
    let alice = server.admin("alice").await;
    origin.set("/down", Route::status(503));
    let id = Uuid::now_v7();
    alice
        .put(
            &format!("/documents/{id}"),
            &json!({"url": origin.url("/down"), "at": 1}),
        )
        .await;
    let state =
        || async { alice.get(&format!("/documents/{id}")).await.json["content_state"].clone() };
    server.settle().await;
    assert_eq!(state().await, "pending");
    assert_eq!(origin.hit_count("/down"), 1);
    for (wait_hours, hits) in [(2, 2), (4, 3), (9, 4)] {
        server.advance(wait_hours * HOUR);
        server.settle().await;
        assert_eq!(origin.hit_count("/down"), hits);
    }
    assert_eq!(state().await, "failed");
    let body = alice.get(&format!("/documents/{id}/content")).await.json;
    assert_eq!(body["html"], "", "no made-up text is stored as the body");
    assert_eq!(
        alice.get("/search?q=could+not+read+this+page").await.json["hits"],
        json!([])
    );
    server.advance(100 * HOUR);
    server.settle().await;
    assert_eq!(origin.hit_count("/down"), 4, "no more tries once failed");

    origin.set("/down", Route::html(article_page("Back", "kettles")));
    let queued = alice
        .post(&format!("/documents/{id}/refetch"), &json!({}))
        .await;
    assert_eq!(queued.status, StatusCode::ACCEPTED);
    server.settle().await;
    assert_eq!(state().await, "ready");
}

#[tokio::test]
async fn a_private_page_one_person_saved_is_never_shown_to_another_who_saves_the_same_url() {
    let server = TestServer::start().await;
    let origin = Origin::start().await;
    let alice = server.admin("alice").await;
    let bob = server.member(&alice, "bob").await;
    origin.set(
        "/private",
        Route::html(article_page("Alice Only", "alicesecret")),
    );
    let alices = Uuid::now_v7();
    alice
        .put(
            &format!("/documents/{alices}"),
            &json!({"url": origin.url("/private"), "html": article_page("Alice Only", "alicesecret"), "at": 1}),
        )
        .await;
    let bobs = Uuid::now_v7();
    origin.set(
        "/private",
        Route::html(article_page("Public Version", "publicview")),
    );
    let reply = bob
        .put(
            &format!("/documents/{bobs}"),
            &json!({"url": origin.url("/private"), "at": 1}),
        )
        .await;
    assert_eq!(reply.status, StatusCode::CREATED);
    assert_eq!(reply.json["id"], bobs.to_string());
    server.settle().await;
    let body = bob.get(&format!("/documents/{bobs}/content")).await.json["html"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(body.contains("publicview"));
    assert!(!body.contains("alicesecret"));
    assert_eq!(
        bob.get(&format!("/documents/{alices}")).await.status,
        StatusCode::NOT_FOUND
    );
    let found = bob.get("/search?q=alicesecret").await;
    assert_eq!(
        found.json["hits"].as_array().map_or(0, Vec::len),
        0,
        "{}",
        found.json
    );
    let mine = alice
        .get(&format!("/documents/{alices}/content"))
        .await
        .json["html"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(
        mine.contains("alicesecret"),
        "alice's copy is untouched by bob's fetch"
    );
}

#[tokio::test]
async fn a_highlight_survives_the_page_being_fetched_again_and_the_text_it_marks_stays_findable() {
    let server = TestServer::start().await;
    let origin = Origin::start().await;
    let alice = server.admin("alice").await;
    origin.set("/a", Route::html(article_page("Stable", "zeppelin")));
    let id = Uuid::now_v7();
    alice
        .put(
            &format!("/documents/{id}"),
            &json!({"url": origin.url("/a"), "at": 1}),
        )
        .await;
    server.settle().await;
    let before = alice.get(&format!("/documents/{id}/content")).await.json;
    let quote = "paragraph 1 of the article about zeppelin";
    let hid = Uuid::now_v7();
    let made = alice.put(&format!("/highlights/{hid}"), &json!({"document_id": id, "quote": quote, "at": 2, "anchor": {"content_id": before["content_id"], "start": 0, "end": 1, "prefix": "", "suffix": ""}})).await;
    assert!(made.status.is_success());

    origin.set("/a", Route::html(article_page("Rewritten", "dirigible")));
    alice
        .post(&format!("/documents/{id}/refetch"), &json!({}))
        .await;
    server.settle().await;
    let after = alice.get(&format!("/documents/{id}/content")).await.json;
    assert_eq!(
        after["content_id"], before["content_id"],
        "a document with highlights keeps its body"
    );
    let list = alice
        .get(&format!("/highlights?document_id={id}"))
        .await
        .json;
    assert_eq!(list["highlights"][0]["quote"], quote);
    assert_eq!(
        list["highlights"][0]["anchor"]["content_id"],
        before["content_id"]
    );
}

#[tokio::test]
async fn a_highlight_on_a_page_that_is_still_pending_does_not_keep_the_page_empty() {
    let server = TestServer::start().await;
    let origin = Origin::start().await;
    let alice = server.admin("alice").await;
    origin.set("/a", Route::html(article_page("Early", "kettles")));
    let id = Uuid::now_v7();
    let path = format!("/documents/{id}");
    let saved = alice
        .put(&path, &json!({"url": origin.url("/a"), "at": 1}))
        .await;
    assert_eq!(saved.json["content_state"], "pending");
    let (status, _) = highlight(&alice, &id.to_string(), "not in the page").await;
    assert_eq!(status, StatusCode::CREATED);
    server.settle().await;
    let doc = alice.get(&path).await.json;
    assert_eq!(doc["content_state"], "ready");
    assert!(doc["word_count"].as_i64().unwrap() > 0);
    let kept = alice
        .get(&format!("/highlights?document_id={id}"))
        .await
        .json;
    assert!(kept["highlights"][0]["anchor"].is_null());
}

#[tokio::test]
async fn a_feed_article_the_person_sent_themselves_is_never_replaced_by_the_feed() {
    let server = TestServer::start().await;
    let origin = Origin::start().await;
    let alice = server.admin("alice").await;
    let bob = server.member(&alice, "bob").await;
    let link = origin.url("/article");
    origin.set("/article", Route::html(article_page("Fetched", "fetched")));
    origin.set("/feed", Route::feed(teaser_feed(&link, "Read more")));
    subscribe(&alice, &origin.url("/feed")).await;
    subscribe(&bob, &origin.url("/feed")).await;
    let doc = documents(&alice, "").await[0].clone();
    let id = doc["id"].as_str().unwrap();
    assert_eq!(doc["content_state"], "pending");
    send_page(&alice, id, &link, "sentbody").await;

    server.settle().await;
    assert!(body_of(&alice, id).await.contains("sentbody"));
    let bobs = documents(&bob, "").await[0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(
        body_of(&bob, &bobs).await.contains("fetched"),
        "the other follower still gets the fetched page"
    );

    origin.set("/article", Route::status(403));
    let moved = format!("{link}?v=2");
    origin.set(
        "/feed",
        Route::feed(teaser_feed(&moved, "Read more, corrected")),
    );
    server.advance(2 * HOUR);
    server.settle().await;
    let doc = alice.get(&format!("/documents/{id}")).await.json;
    assert_eq!(doc["content_state"], "ready");
    assert!(body_of(&alice, id).await.contains("sentbody"));
}

#[tokio::test]
async fn a_page_sent_while_it_is_being_fetched_stays_and_the_next_page_is_still_fetched() {
    let server = TestServer::start().await;
    let origin = Origin::start().await;
    let alice = server.admin("alice").await;
    origin.set(
        "/slow",
        Route::html(article_page("Slow", "fetched")).delay(Duration::from_millis(600)),
    );
    origin.set("/next", Route::html(article_page("Next", "nextbody")));
    let (slow, next) = (Uuid::now_v7().to_string(), Uuid::now_v7().to_string());
    let url = origin.url("/slow");
    alice
        .put(&format!("/documents/{slow}"), &json!({"url": url, "at": 1}))
        .await;
    let meanwhile = async {
        while origin.hit_count("/slow") == 0 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        send_page(&alice, &slow, &url, "sentbody").await;
        alice
            .put(
                &format!("/documents/{next}"),
                &json!({"url": origin.url("/next"), "at": 3}),
            )
            .await;
    };
    tokio::join!(server.settle(), meanwhile);
    server.settle().await;
    assert!(body_of(&alice, &slow).await.contains("sentbody"));
    assert!(body_of(&alice, &next).await.contains("nextbody"));
}

#[tokio::test]
async fn a_client_sending_the_page_rescues_a_pending_or_failed_save() {
    let server = TestServer::start().await;
    let origin = Origin::start().await;
    let alice = server.admin("alice").await;
    origin.set("/wall", Route::status(403));
    let url = origin.url("/wall");
    let id = Uuid::now_v7();
    alice
        .put(&format!("/documents/{id}"), &json!({"url": url, "at": 1}))
        .await;
    server.settle().await;
    assert_eq!(
        alice.get(&format!("/documents/{id}")).await.json["content_state"],
        "failed"
    );

    let rescued = alice
        .put(
            &format!("/documents/{}", Uuid::now_v7()),
            &json!({"url": url, "html": article_page("Behind The Wall", "paywalled"), "at": 2}),
        )
        .await;
    assert_eq!(rescued.status, StatusCode::OK);
    assert_eq!(rescued.json["id"], id.to_string());
    assert_eq!(rescued.json["content_state"], "ready");
    assert_eq!(rescued.json["title"], "Behind The Wall");
    let body = alice.get(&format!("/documents/{id}/content")).await.json["html"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(body.contains("paywalled"));

    let pending = Uuid::now_v7();
    let second = origin.url("/other");
    origin.set("/other", Route::html(article_page("Other", "fetched")));
    alice
        .put(
            &format!("/documents/{pending}"),
            &json!({"url": second, "at": 3}),
        )
        .await;
    alice
        .put(
            &format!("/documents/{pending}"),
            &json!({"url": second, "html": article_page("Sent", "sentbody"), "at": 4}),
        )
        .await;
    server.settle().await;
    assert_eq!(
        origin.hit_count("/other"),
        0,
        "the queued fetch was dropped"
    );
    let body = alice
        .get(&format!("/documents/{pending}/content"))
        .await
        .json["html"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(body.contains("sentbody"));
}

#[tokio::test]
async fn a_backlog_on_one_slow_site_does_not_hold_up_a_page_on_another() {
    let server = TestServer::start().await;
    let (slow, good) = (Origin::start().await, Origin::start_elsewhere().await);
    let alice = server.admin("alice").await;
    let bob = server.member(&alice, "bob").await;
    slow.set("/s", Route::html("x").hang());
    good.set("/page", Route::html(article_page("Good", "kettles")));
    let bobs = Uuid::now_v7();
    for path in ["/one", "/two", "/three"] {
        slow.set(path, Route::feed(feed_xml("Many", "m", 200, &long_body())));
        subscribe(&alice, &slow.url(path)).await;
    }
    server.sql(&format!(
        "INSERT INTO page_fetches (feed_entry_id, url, next_attempt_at)
             SELECT id, '{}', 1 FROM feed_entries;",
        slow.url("/s")
    ));
    let store = server.store();
    let waiting = store.read(|conn| store::due_page_fetches(conn, 1, 1000));
    assert_eq!(waiting.await.unwrap().len(), 600);
    let save = json!({"url": good.url("/page"), "at": 1});
    bob.put(&format!("/documents/{bobs}"), &save).await;
    let work = server.server().work.clone();
    for _ in 0..2 {
        work.start_due().await.unwrap();
    }
    tokio::time::timeout(Duration::from_secs(20), async {
        while good.hit_count("/page") == 0 {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("bob's page is asked for");
}
