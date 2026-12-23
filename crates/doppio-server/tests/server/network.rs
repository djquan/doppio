//! The reader against real origins: saving pages, following feeds, polling.

use std::time::Duration;

use doppio_server::store::{self, PollResult};
use doppio_server::test_support::{Account, TestServer};
use reqwest::StatusCode;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::fixtures::{Item, article_page, date, rss};
use crate::origin::{Origin, Route};

const HOUR: i64 = 3_600_000;

fn entries(count: u32, prefix: &str) -> Vec<(String, String, String)> {
    (0..count)
        .map(|n| {
            (
                format!("{prefix}-{n}"),
                format!("{prefix} title {n}"),
                format!("https://site.test/{prefix}/{n}"),
            )
        })
        .collect()
}

fn feed_xml(title: &str, prefix: &str, count: u32, body: &str) -> String {
    let list = entries(count, prefix);
    let dates: Vec<String> = (0..count).map(date).collect();
    let items: Vec<Item<'_>> = list
        .iter()
        .zip(&dates)
        .map(|((guid, title, link), date)| Item {
            guid,
            title,
            link,
            html: body,
            date,
        })
        .collect();
    rss(title, &items)
}

async fn subscribe(account: &Account, url: &str) -> (StatusCode, Value) {
    let reply = account
        .put(
            &format!("/subscriptions/{}", Uuid::now_v7()),
            &json!({"feed_url": url}),
        )
        .await;
    (reply.status, reply.json)
}

async fn documents(account: &Account, query: &str) -> Vec<Value> {
    account.get(&format!("/documents{query}")).await.json["documents"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

fn long_body() -> String {
    format!("<p>{}</p>", crate::fixtures::words("entry", 120))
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
async fn a_new_follower_gets_the_newest_fifty_entries_and_a_second_follower_costs_no_fetch() {
    let server = TestServer::start().await;
    let origin = Origin::start().await;
    let alice = server.admin("alice").await;
    let bob = server.member(&alice, "bob").await;
    origin.set(
        "/feed",
        Route::feed(feed_xml("Kettle Weekly", "k", 60, &long_body())),
    );

    let (status, subscription) = subscribe(&alice, &origin.url("/feed")).await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(subscription["title"], "Kettle Weekly");
    assert_eq!(origin.hit_count("/feed"), 1);
    let mine = documents(&alice, "?location=feed&limit=200").await;
    assert_eq!(mine.len(), 50);
    assert!(
        mine.iter()
            .all(|doc| doc["content_state"] == "ready" && doc["seen"] == false)
    );

    let (status, other) = subscribe(&bob, &origin.url("/feed")).await;
    assert_eq!(status, StatusCode::CREATED);
    assert_ne!(other["id"], subscription["id"]);
    assert_eq!(origin.hit_count("/feed"), 1, "a known feed costs no fetch");
    assert_eq!(documents(&bob, "?location=feed&limit=200").await.len(), 50);

    alice
        .post("/documents/seen", &json!({"ids": [mine[0]["id"]], "at": 5}))
        .await;
    let bobs = documents(&bob, "?location=feed&limit=200").await;
    assert!(
        bobs.iter().all(|doc| doc["seen"] == false),
        "state is per person"
    );
}

#[tokio::test]
async fn following_a_feed_already_followed_returns_the_existing_subscription_with_its_own_id() {
    let server = TestServer::start().await;
    let origin = Origin::start().await;
    let alice = server.admin("alice").await;
    origin.set("/feed", Route::feed(feed_xml("Once", "o", 3, &long_body())));
    let (first_status, first) = subscribe(&alice, &origin.url("/feed")).await;
    assert_eq!(first_status, StatusCode::CREATED);
    let (status, second) = subscribe(&alice, &format!("{}#again", origin.url("/feed"))).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(second["id"], first["id"]);
    assert_eq!(
        alice
            .get("/subscriptions")
            .await
            .json
            .as_array()
            .unwrap()
            .len(),
        1
    );
}

#[tokio::test]
async fn subscribing_to_something_that_is_not_a_feed_says_so_in_plain_words() {
    let server = TestServer::start().await;
    let origin = Origin::start().await;
    let alice = server.admin("alice").await;
    origin.set("/page", Route::html(article_page("Not a feed", "kettles")));
    origin.set("/broken", Route::feed("<rss><channel><title>x"));
    origin.set("/down", Route::status(500));
    let (status, body) = subscribe(&alice, &origin.url("/page")).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(
        body["error"]["message"]
            .as_str()
            .unwrap()
            .contains("web page")
    );
    assert_eq!(
        subscribe(&alice, &origin.url("/broken")).await.0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        subscribe(&alice, &origin.url("/down")).await.0,
        StatusCode::BAD_GATEWAY
    );
    assert_eq!(
        subscribe(&alice, "ftp://x.test/feed").await.0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(alice.get("/subscriptions").await.json, json!([]));
}

#[tokio::test]
async fn discovery_takes_a_feed_url_then_announced_links_then_common_paths() {
    let server = TestServer::start().await;
    let origin = Origin::start().await;
    let alice = server.admin("alice").await;
    origin.set(
        "/feed.xml",
        Route::feed(feed_xml("Direct", "d", 2, &long_body())),
    );
    let discover = |path: &str| {
        let url = origin.url(path);
        let alice = alice.clone();
        async move {
            alice
                .post("/subscriptions/discover", &json!({"url": url, "at": 1}))
                .await
        }
    };
    let direct = discover("/feed.xml").await;
    assert_eq!(direct.json[0]["feed_url"], origin.url("/feed.xml"));
    assert_eq!(direct.json[0]["title"], "Direct");

    origin.set(
        "/blog",
        Route::html(format!(
            "<html><head><link rel=\"alternate\" type=\"application/rss+xml\" title=\"Posts\" href=\"{}\"></head><body>hi</body></html>",
            "/feed.xml"
        )),
    );
    let announced = discover("/blog").await;
    assert_eq!(
        announced.json,
        json!([{"feed_url": origin.url("/feed.xml"), "title": "Posts"}])
    );

    origin.set("/plain", Route::html("<html><body>no links</body></html>"));
    origin.set(
        "/atom.xml",
        Route::feed(feed_xml("Guessed", "g", 2, &long_body())),
    );
    let guessed = discover("/plain").await;
    assert_eq!(
        guessed.json.as_array().unwrap().len(),
        2,
        "{}",
        guessed.json
    );
    assert!(
        guessed
            .json
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c["title"] == "Guessed")
    );

    origin.set("/empty", Route::html("<html><body>nothing</body></html>"));
    let nothing = alice
        .post(
            "/subscriptions/discover",
            &json!({"url": origin.url("/nope")}),
        )
        .await;
    assert_eq!(nothing.status, StatusCode::BAD_GATEWAY);
}

#[tokio::test]
async fn polling_is_conditional_and_an_unchanged_feed_writes_nothing() {
    let server = TestServer::start().await;
    let origin = Origin::start().await;
    let alice = server.admin("alice").await;
    origin.set(
        "/feed",
        Route::feed(feed_xml("Cond", "c", 5, &long_body())).etag("\"v1\""),
    );
    subscribe(&alice, &origin.url("/feed")).await;
    let cursor = alice.get("/sync").await.json["cursor"].as_i64().unwrap();

    server.advance(HOUR);
    server.settle().await;
    let hits = origin.hits("/feed");
    assert_eq!(hits.len(), 2);
    assert_eq!(hits[1].headers.get("if-none-match").unwrap(), "\"v1\"");
    assert_eq!(
        alice.get(&format!("/sync?cursor={cursor}")).await.json["changes"],
        json!([])
    );

    origin.set("/feed", Route::feed(feed_xml("Cond", "c", 5, &long_body())));
    server.advance(HOUR);
    server.settle().await;
    assert_eq!(origin.hit_count("/feed"), 3);
    assert_eq!(
        alice.get(&format!("/sync?cursor={cursor}")).await.json["changes"],
        json!([]),
        "the same entries again, without a validator, change nothing"
    );
}

#[tokio::test]
async fn a_changed_entry_gets_new_content_stays_seen_and_keeps_its_highlight_body() {
    let server = TestServer::start().await;
    let origin = Origin::start().await;
    let alice = server.admin("alice").await;
    let first = format!("<p>{} original words</p>", crate::fixtures::words("a", 100));
    origin.set("/feed", Route::feed(feed_xml("Edits", "e", 2, &first)));
    subscribe(&alice, &origin.url("/feed")).await;
    let docs = documents(&alice, "?location=feed").await;
    let (plain, marked) = (
        docs[0]["id"].as_str().unwrap().to_owned(),
        docs[1]["id"].as_str().unwrap().to_owned(),
    );
    alice
        .post("/documents/seen", &json!({"ids": [plain], "at": 7}))
        .await;
    let highlight = Uuid::now_v7();
    let put = alice
        .put(
            &format!("/highlights/{highlight}"),
            &json!({
                "document_id": marked, "quote": "original words", "color": "yellow", "at": 9
            }),
        )
        .await;
    assert!(put.status.is_success(), "{:?}", put.json);

    let second = format!(
        "<p>{} rewritten words</p>",
        crate::fixtures::words("a", 100)
    );
    origin.set("/feed", Route::feed(feed_xml("Edits", "e", 2, &second)));
    server.advance(HOUR);
    server.settle().await;

    let plain_doc = alice.get(&format!("/documents/{plain}")).await.json;
    assert_eq!(plain_doc["seen"], true, "an edit does not make it unseen");
    let plain_body = alice.get(&format!("/documents/{plain}/content")).await.json;
    assert!(plain_body["html"].as_str().unwrap().contains("rewritten"));
    let marked_body = alice
        .get(&format!("/documents/{marked}/content"))
        .await
        .json;
    assert!(
        marked_body["html"].as_str().unwrap().contains("original"),
        "highlighted body is kept"
    );
}

#[tokio::test]
async fn a_failing_feed_backs_off_shows_a_problem_after_three_failures_and_recovers() {
    let server = TestServer::start().await;
    let origin = Origin::start().await;
    let alice = server.admin("alice").await;
    origin.set(
        "/feed",
        Route::feed(feed_xml("Flaky", "f", 2, &long_body())),
    );
    subscribe(&alice, &origin.url("/feed")).await;
    let problem = || async { alice.get("/subscriptions").await.json[0]["problem"].clone() };
    origin.set("/feed", Route::status(500));
    let mut waits = Vec::new();
    for _ in 0..3 {
        let before = origin.hit_count("/feed");
        server.advance(HOUR);
        server.settle().await;
        let mut waited = 1;
        while origin.hit_count("/feed") == before {
            server.advance(HOUR);
            server.settle().await;
            waited += 1;
            assert!(waited < 100);
        }
        waits.push(waited);
        if waits.len() < 3 {
            assert_eq!(
                problem().await,
                Value::Null,
                "one or two failures stay quiet"
            );
        }
    }
    assert!(waits[2] >= waits[0], "waits grow: {waits:?}");
    let shown = problem().await;
    assert!(
        shown.as_str().unwrap().contains("500") || shown.as_str().unwrap().contains("trouble"),
        "{shown}"
    );

    origin.set(
        "/feed",
        Route::feed(feed_xml("Flaky", "f", 2, &long_body())),
    );
    server.advance(30 * 24 * HOUR);
    server.settle().await;
    assert_eq!(problem().await, Value::Null);
}

#[tokio::test]
async fn retry_after_and_max_age_set_the_next_poll_and_a_410_stops_polling() {
    let server = TestServer::start().await;
    let origin = Origin::start().await;
    let alice = server.admin("alice").await;
    origin.set(
        "/feed",
        Route::feed(feed_xml("Polite", "p", 2, &long_body())),
    );
    subscribe(&alice, &origin.url("/feed")).await;

    origin.set("/feed", Route::status(429).header("retry-after", "7200"));
    server.advance(HOUR);
    server.settle().await;
    assert_eq!(origin.hit_count("/feed"), 2);
    server.advance(HOUR);
    server.settle().await;
    assert_eq!(origin.hit_count("/feed"), 2, "Retry-After said two hours");
    server.advance(2 * HOUR);
    server.settle().await;
    assert_eq!(origin.hit_count("/feed"), 3);

    origin.set(
        "/feed",
        Route::feed(feed_xml("Polite", "p", 2, &long_body()))
            .header("cache-control", "max-age=21600"),
    );
    server.advance(5 * HOUR);
    server.settle().await;
    assert_eq!(origin.hit_count("/feed"), 4);
    server.advance(5 * HOUR);
    server.settle().await;
    assert_eq!(origin.hit_count("/feed"), 4, "max-age said six hours");

    origin.set("/feed", Route::status(410));
    server.advance(7 * HOUR);
    server.settle().await;
    let count = origin.hit_count("/feed");
    server.advance(400 * HOUR);
    server.settle().await;
    assert_eq!(
        origin.hit_count("/feed"),
        count,
        "gone feeds are not polled again"
    );
    assert!(alice.get("/subscriptions").await.json[0]["problem"].is_string());
}

#[tokio::test]
async fn a_permanent_redirect_moves_the_stored_feed_url_and_a_temporary_one_does_not() {
    let server = TestServer::start().await;
    let origin = Origin::start().await;
    let alice = server.admin("alice").await;
    origin.set("/old", Route::feed(feed_xml("Mover", "m", 2, &long_body())));
    subscribe(&alice, &origin.url("/old")).await;
    origin.set("/new", Route::feed(feed_xml("Mover", "m", 2, &long_body())));
    origin.set("/old", Route::redirect(302, "/new"));
    server.advance(HOUR);
    server.settle().await;
    assert_eq!(
        alice.get("/subscriptions").await.json[0]["feed_url"],
        origin.url("/old")
    );
    origin.set("/old", Route::redirect(301, "/new"));
    server.advance(HOUR);
    server.settle().await;
    assert_eq!(
        alice.get("/subscriptions").await.json[0]["feed_url"],
        origin.url("/new")
    );
    assert_eq!(
        documents(&alice, "?location=feed").await.len(),
        2,
        "no duplicate entries"
    );
}

#[tokio::test]
async fn a_feed_with_no_followers_is_not_polled_and_a_deleted_entry_does_not_come_back() {
    let server = TestServer::start().await;
    let origin = Origin::start().await;
    let alice = server.admin("alice").await;
    origin.set("/feed", Route::feed(feed_xml("Gone", "g", 3, &long_body())));
    let (_, sub) = subscribe(&alice, &origin.url("/feed")).await;
    let docs = documents(&alice, "?location=feed").await;
    let victim = docs[0]["id"].as_str().unwrap();
    alice.delete(&format!("/documents/{victim}")).await;
    server.advance(HOUR);
    server.settle().await;
    assert_eq!(
        documents(&alice, "?location=feed").await.len(),
        2,
        "the deleted entry stays deleted"
    );

    alice
        .delete(&format!("/subscriptions/{}", sub["id"].as_str().unwrap()))
        .await;
    let hits = origin.hit_count("/feed");
    server.advance(48 * HOUR);
    server.settle().await;
    assert_eq!(origin.hit_count("/feed"), hits);
}

#[tokio::test]
async fn opml_in_follows_hundreds_without_waiting_and_polls_catch_up_a_few_at_a_time() {
    let server = TestServer::start().await;
    let origin = Origin::start().await;
    let alice = server.admin("alice").await;
    let mut outlines = String::new();
    for n in 0..300 {
        origin.set(
            &format!("/f{n}"),
            Route::feed(feed_xml(
                &format!("Feed {n}"),
                &format!("x{n}"),
                1,
                &long_body(),
            ))
            .delay(Duration::from_millis(5)),
        );
        outlines += &format!(
            "<outline type=\"rss\" text=\"Feed {n}\" xmlUrl=\"{}\"/>",
            origin.url(&format!("/f{n}"))
        );
    }
    outlines += "<outline type=\"rss\" text=\"Bad\" xmlUrl=\"ftp://x.test/f\"/>";
    let opml =
        format!("<?xml version=\"1.0\"?><opml version=\"2.0\"><body>{outlines}</body></opml>");
    let started = std::time::Instant::now();
    let reply = alice
        .send(
            alice
                .request(reqwest::Method::POST, "/opml")
                .header("content-type", "text/x-opml")
                .body(opml.clone()),
        )
        .await;
    assert_eq!(reply.status, StatusCode::OK, "{:?}", reply.json);
    assert!(started.elapsed() < Duration::from_secs(5));
    assert_eq!(reply.json["added"], 300);
    assert_eq!(reply.json["rejected"].as_array().unwrap().len(), 1);
    assert_eq!(origin.all_hits(), 0, "import fetched nothing");
    assert_eq!(
        alice
            .get("/subscriptions")
            .await
            .json
            .as_array()
            .unwrap()
            .len(),
        300
    );

    server.settle().await;
    assert_eq!(origin.all_hits(), 300);
    assert_eq!(
        documents(&alice, "?location=feed&limit=200").await.len(),
        200
    );
    let sub = alice.get("/subscriptions").await.json[0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(
        documents(&alice, &format!("?subscription_id={sub}"))
            .await
            .len(),
        1
    );

    let again = alice
        .send(
            alice
                .request(reqwest::Method::POST, "/opml")
                .header("content-type", "text/x-opml")
                .body(opml),
        )
        .await;
    assert_eq!(again.json["added"], 0);
    assert_eq!(again.json["already_followed"], 300);

    let out = alice
        .send(alice.request(reqwest::Method::GET, "/opml"))
        .await;
    assert_eq!(out.status, StatusCode::OK);
}

#[tokio::test]
async fn an_import_shortens_long_names_and_says_when_the_file_is_too_large() {
    let server = TestServer::start().await;
    let alice = server.admin("alice").await;
    let import = |outlines: String| {
        let opml = format!("<opml version=\"2.0\"><body>{outlines}</body></opml>");
        alice.send(alice.request(reqwest::Method::POST, "/opml").body(opml))
    };
    let long = "\u{1f600}".repeat(60_000);
    let named = import(format!(
        "<outline text=\"{long}\"><outline type=\"rss\" text=\"{long}\" xmlUrl=\"https://a.test/f\"/></outline>"
    ))
    .await;
    assert_eq!(named.json["added"], 1, "{:?}", named.json);
    let sub = &alice.get("/subscriptions").await.json[0];
    for name in ["title", "folder"] {
        assert_eq!(sub[name].as_str().unwrap().chars().count(), 200, "{name}");
    }

    let padding = "x".repeat(500);
    let full: String = (0..5000)
        .map(|n| {
            format!(
                "<outline type=\"rss\" xmlUrl=\"https://a.test/{n}\" description=\"{padding}\"/>"
            )
        })
        .collect();
    assert_eq!(import(full).await.json["added"], 5000);

    let large = import(format!("<!-- {} -->", "x".repeat(6 * 1024 * 1024))).await;
    assert_eq!(large.status, StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(large.json["error"]["code"], "too_large");
}

#[tokio::test]
async fn a_file_made_to_keep_an_import_busy_is_read_or_refused_and_the_server_stays_up() {
    let server = TestServer::start().await;
    let alice = server.admin("alice").await;
    let import = |outlines: String| {
        let opml = format!("<opml version=\"2.0\"><body>{outlines}</body></opml>");
        alice.send(alice.request(reqwest::Method::POST, "/opml").body(opml))
    };
    let feed = "<outline xmlUrl=\"https://a.test/f\"/>";
    let half = 2_300_000;

    let ampersands = "&".repeat(2 * half);
    let reply = import(format!("<outline text=\"{ampersands}\">{feed}</outline>")).await;
    assert_eq!(reply.json["added"], 1, "{:?}", reply.json);

    let long_folder = "x".repeat(half);
    let feeds = feed.repeat(5000);
    let reply = import(format!("<outline text=\"{long_folder}\">{feeds}</outline>")).await;
    assert_eq!(reply.json["already_followed"], 1, "{:?}", reply.json);

    let nested = "<outline xmlUrl=\"https://a.test/f\">".repeat(2 * half / 36);
    let reply = import(nested).await;
    assert_eq!(reply.status, StatusCode::BAD_REQUEST);
    assert_eq!(
        reply.json["error"]["message"],
        "at most 5000 feeds in one file"
    );

    let reply = import("<outline xmlUrl=\"".to_owned()).await;
    assert_eq!(reply.status, StatusCode::BAD_REQUEST);
    let message = reply.json["error"]["message"].as_str().unwrap();
    assert!(
        message.starts_with("this is not an OPML file: "),
        "{message}"
    );
}

fn image_urls(html: &str) -> Vec<String> {
    html.split("src=\"")
        .skip(1)
        .filter_map(|rest| rest.split('"').next())
        .map(|src| src.replace("&amp;", "&"))
        .collect()
}

#[tokio::test]
async fn images_in_bodies_go_through_signed_urls_and_come_back_as_what_they_really_are() {
    let server = TestServer::start().await;
    let origin = Origin::start().await;
    let alice = server.admin("alice").await;
    origin.set(
        "/pic.png",
        Route::new(200, "text/html", crate::fixtures::PNG),
    );
    origin.set(
        "/evil.svg",
        Route::new(200, "image/svg+xml", "<svg onload=alert(1)/>"),
    );
    origin.set(
        "/page.png",
        Route::image("<html><script>alert(1)</script></html>"),
    );
    let page = format!(
        "<html><head><title>Pics</title><meta property=\"og:image\" content=\"{}\"></head><body><article><h1>Pics</h1><p>{}</p><img src=\"{}\"><img src=\"{}\"><img src=\"{}\"></article></body></html>",
        origin.url("/pic.png"),
        crate::fixtures::words("pic", 200),
        origin.url("/pic.png"),
        origin.url("/evil.svg"),
        origin.url("/page.png"),
    );
    let id = Uuid::now_v7();
    alice
        .put(
            &format!("/documents/{id}"),
            &json!({"url": "https://pics.test/a", "html": page, "at": 1}),
        )
        .await;
    let doc = alice.get(&format!("/documents/{id}")).await.json;
    let body = alice.get(&format!("/documents/{id}/content")).await.json;
    let html = body["html"].as_str().unwrap();
    assert!(
        !html.contains(&origin.addr.to_string()),
        "no raw origin address in the body"
    );
    let urls = image_urls(html);
    assert_eq!(urls.len(), 3);
    assert!(
        urls.iter().all(|url| url.starts_with("/api/v1/images/")),
        "{urls:?}"
    );
    if let Some(cover) = doc["image_url"].as_str() {
        assert!(cover.starts_with("/api/v1/images/"));
    }

    let fetch = |path: String| {
        let alice = alice.clone();
        async move {
            alice
                .send(alice.request(reqwest::Method::GET, path.trim_start_matches("/api/v1")))
                .await
        }
    };
    let ok = alice
        .request(reqwest::Method::GET, urls[0].trim_start_matches("/api/v1"))
        .send()
        .await
        .unwrap();
    assert_eq!(ok.status(), StatusCode::OK);
    assert_eq!(
        ok.headers()["content-type"],
        "image/png",
        "the magic bytes decide, not the origin"
    );
    assert_eq!(ok.headers()["x-content-type-options"], "nosniff");
    assert!(
        ok.headers()["content-security-policy"]
            .to_str()
            .unwrap()
            .contains("default-src 'none'")
    );
    assert!(
        ok.headers()["cache-control"]
            .to_str()
            .unwrap()
            .contains("immutable")
    );
    assert_eq!(ok.bytes().await.unwrap().as_ref(), crate::fixtures::PNG);

    assert_eq!(
        fetch(urls[1].clone()).await.status,
        StatusCode::NOT_FOUND,
        "svg is never served"
    );
    assert_eq!(
        fetch(urls[2].clone()).await.status,
        StatusCode::NOT_FOUND,
        "html named png is never served"
    );

    let forged = urls[0].replacen("/images/", "/images/AAAA", 1);
    assert_eq!(fetch(forged).await.status, StatusCode::NOT_FOUND);
    let unsigned = format!(
        "/api/v1/images/x/{}",
        origin
            .url("/pic.png")
            .replace(':', "%3A")
            .replace('/', "%2F")
    );
    assert_eq!(fetch(unsigned).await.status, StatusCode::NOT_FOUND);
    let stranger = reqwest::Client::new()
        .get(format!("{}{}", server.base(), urls[0]))
        .send()
        .await
        .unwrap();
    assert_eq!(stranger.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn an_image_is_fetched_once_for_many_concurrent_requests_and_then_comes_from_disk() {
    let server = TestServer::start().await;
    let origin = Origin::start().await;
    let alice = server.admin("alice").await;
    origin.set(
        "/slow.png",
        Route::image(crate::fixtures::PNG).delay(Duration::from_millis(300)),
    );
    let page = format!(
        "<html><head><title>One</title></head><body><article><p>{}</p><img src=\"{}\"></article></body></html>",
        crate::fixtures::words("one", 200),
        origin.url("/slow.png")
    );
    let id = Uuid::now_v7();
    alice
        .put(
            &format!("/documents/{id}"),
            &json!({"url": "https://one.test/a", "html": page, "at": 1}),
        )
        .await;
    let html = alice.get(&format!("/documents/{id}/content")).await.json["html"]
        .as_str()
        .unwrap()
        .to_owned();
    let path = image_urls(&html)[0]
        .trim_start_matches("/api/v1")
        .to_owned();
    let replies = futures_util::future::join_all((0..12).map(|_| alice.get(&path))).await;
    assert!(replies.iter().all(|reply| reply.status == StatusCode::OK));
    assert_eq!(origin.hit_count("/slow.png"), 1);
    alice.get(&path).await;
    assert_eq!(
        origin.hit_count("/slow.png"),
        1,
        "the second look is a disk hit"
    );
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
async fn the_whole_loop_feed_entry_to_document_to_content_to_anchored_highlight_to_search() {
    let server = TestServer::start().await;
    let origin = Origin::start().await;
    let alice = server.admin("alice").await;
    let teaser = "<p>Short teaser about quasar</p>";
    origin.set(
        "/feed",
        Route::feed(rss(
            "Loop",
            &[Item {
                guid: "g1",
                title: "Quasar Notes",
                link: &origin.url("/post"),
                html: teaser,
                date: &date(1),
            }],
        )),
    );
    origin.set(
        "/post",
        Route::html(article_page("Quasar Notes", "quasarium")),
    );
    subscribe(&alice, &origin.url("/feed")).await;
    server.settle().await;
    let doc = documents(&alice, "?location=feed").await.remove(0);
    let id = doc["id"].as_str().unwrap().to_owned();
    assert_eq!(
        doc["content_state"], "ready",
        "the teaser was upgraded by the page"
    );
    let content = alice.get(&format!("/documents/{id}/content")).await.json;
    assert!(content["html"].as_str().unwrap().contains("quasarium"));

    let quote = "paragraph 2 of the article about quasarium";
    let made = alice
        .put(
            &format!("/highlights/{}", Uuid::now_v7()),
            &json!({"document_id": id, "quote": quote, "at": 3, "anchor": {"content_id": content["content_id"], "start": 0, "end": 1, "prefix": "", "suffix": ""}}),
        )
        .await;
    assert!(made.status.is_success(), "{:?}", made.json);
    assert_eq!(
        made.json["anchor"]["content_id"], content["content_id"],
        "{}",
        made.json
    );
    let hits = alice.get("/search?q=quasarium").await.json;
    assert!(
        hits["hits"].as_array().unwrap().len() >= 2,
        "document and highlight: {hits}"
    );
}

#[tokio::test]
async fn hostile_feed_entries_leave_the_server_working_and_their_pages_are_fetched_instead() {
    let server = TestServer::start().await;
    let origin = Origin::start().await;
    let alice = server.admin("alice").await;
    let reopened: String = (0..12_000).map(|n| format!("<p><b id={n}>w</p>")).collect();
    let nested = "<div>".repeat(80_000);
    for (path, title, html) in [
        ("/reopened", "Reopened", &reopened),
        ("/nested", "", &nested),
        ("/nested-too", "", &nested),
    ] {
        let page = format!("{path}-page");
        let survivor = article_page("Survivor", "survivor");
        origin.set(&page, Route::html(survivor));
        let item = Item {
            guid: path,
            title,
            link: &origin.url(&page),
            html,
            date: &date(1),
        };
        origin.set(path, Route::feed(rss("Hostile", &[item])));
        let (status, reply) = subscribe(&alice, &origin.url(path)).await;
        assert_eq!(status, StatusCode::CREATED, "{path}: {reply:?}");
    }
    tokio::time::timeout(Duration::from_secs(60), server.settle())
        .await
        .expect("the work ends");
    let hostile = documents(&alice, "?location=feed").await;
    assert_eq!(hostile.len(), 3, "{hostile:?}");
    for doc in hostile {
        let id = doc["id"].as_str().unwrap();
        let body = alice.get(&format!("/documents/{id}/content")).await.json;
        assert!(body["html"].as_str().unwrap().contains("survivor"));
    }
}

#[tokio::test]
async fn short_links_to_a_long_address_do_not_fill_the_database() {
    let server = TestServer::start().await;
    let origin = Origin::start().await;
    let alice = server.admin("alice").await;
    let base = |letter: &str, length| origin.url(&format!("/{}/", letter.repeat(length)));
    let links = "<a href=x>y</a>".repeat(7_000);
    let images = "<img src=x>".repeat(7_000);
    for (path, link, html) in [
        ("/endless-address", base("a", 60_000), &links),
        ("/links", base("b", 7_900), &links),
        ("/images", base("c", 7_900), &images),
    ] {
        let item = Item {
            guid: path,
            title: path,
            link: &link,
            html,
            date: &date(1),
        };
        origin.set(path, Route::feed(rss("Hostile", &[item])));
        let (status, reply) = subscribe(&alice, &origin.url(path)).await;
        assert_eq!(status, StatusCode::CREATED, "{path}: {reply:?}");
    }
    let article: String = (0..300)
        .map(|n| format!("<p>Note <a href=\"n/{n}\">number {n}</a></p>"))
        .collect();
    let item = Item {
        guid: "good",
        title: "Good",
        link: "https://site.test/dir/post",
        html: &article,
        date: &date(1),
    };
    origin.set("/good", Route::feed(rss("Good", &[item])));
    subscribe(&alice, &origin.url("/good")).await;

    let docs = documents(&alice, "?location=feed").await;
    assert_eq!(docs.len(), 4, "every entry is there");
    for doc in docs {
        let html = body_of(&alice, doc["id"].as_str().unwrap()).await;
        if doc["title"] == "Good" {
            assert_eq!(html.matches("<a href=").count(), 300);
            assert!(html.contains("href=\"https://site.test/dir/n/299\""));
        } else {
            assert!(html.len() < 1_000_000, "{}: {}", doc["title"], html.len());
        }
    }
}

#[tokio::test]
async fn a_feed_whose_charset_only_the_header_names_is_read_by_it() {
    let server = TestServer::start().await;
    let origin = Origin::start().await;
    let alice = server.admin("alice").await;
    let feed = |title: &[u8]| {
        let (start, end) = (
            &b"<rss version=\"2.0\"><channel><title>Caf\xe9</title><item><guid>g</guid><title>"[..],
            &b"</title><description>x</description></item></channel></rss>"[..],
        );
        let kind = "application/rss+xml; charset=ISO-8859-1";
        Route::new(200, kind, [start, title, end].concat())
    };
    origin.set("/feed", feed(b"cr\xe8me"));
    let url = origin.url("/feed");
    let found = alice
        .post("/subscriptions/discover", &json!({"url": url}))
        .await;
    assert_eq!(found.json[0]["title"], "Caf\u{e9}");
    let (_, followed) = subscribe(&alice, &url).await;
    assert_eq!(followed["title"], "Caf\u{e9}");
    let title = async || documents(&alice, "?location=feed").await[0]["title"].clone();
    assert_eq!(title().await, "cr\u{e8}me");

    origin.set("/feed", feed(b"br\xfbl\xe9e"));
    server.advance(2 * HOUR);
    server.settle().await;
    assert_eq!(title().await, "br\u{fb}l\u{e9}e");
}

#[tokio::test]
async fn a_feed_that_is_too_much_for_a_while_loses_no_article_and_is_read_again_in_full() {
    let server = TestServer::start().await;
    let origin = Origin::start().await;
    let alice = server.admin("alice").await;
    let body = long_body();
    let first = |html| Item {
        guid: "first",
        title: "First",
        link: "",
        html,
        date: "Mon, 07 Dec 2026 10:00:00 GMT",
    };
    let second = |html| Item {
        guid: "second",
        title: "Second",
        link: "",
        html,
        date: "Tue, 08 Dec 2026 10:00:00 GMT",
    };
    origin.set("/feed", Route::feed(rss("Mixed", &[first(&body)])));
    subscribe(&alice, &origin.url("/feed")).await;
    let html_of = |title: &'static str| {
        let alice = &alice;
        async move {
            let docs = documents(alice, "?location=feed").await;
            let doc = docs.iter().find(|doc| doc["title"] == title).unwrap();
            let path = format!("/documents/{}/content", doc["id"].as_str().unwrap());
            alice.get(&path).await.json["html"]
                .as_str()
                .unwrap()
                .to_owned()
        }
    };
    let before = html_of("First").await;
    assert!(!before.is_empty());

    let heavy = markup_that_takes_all_memory();
    let feed = rss("Mixed", &[second(&heavy), first(&body)]);
    origin.set("/feed", Route::feed(feed).etag("\"v2\""));
    server.advance(2 * HOUR);
    server.settle().await;
    assert_eq!(html_of("First").await, before);
    assert_eq!(html_of("Second").await, "");

    let feed = rss("Mixed", &[second(&body), first(&body)]);
    origin.set("/feed", Route::feed(feed).etag("\"v2\""));
    server.advance(2 * HOUR);
    server.settle().await;
    assert_eq!(html_of("Second").await, before);
}

/// About a megabyte that a parser turns into gigabytes.
fn markup_that_takes_all_memory() -> String {
    std::iter::once("<math><annotation-xml encoding=\"text/html\">".to_owned())
        .chain((0..30_000).map(|n| format!("<article><font id={n}></article>")))
        .collect()
}

#[tokio::test]
async fn pages_that_ask_for_all_the_memory_or_time_are_given_up_on_and_others_are_read() {
    let server = TestServer::start().await;
    let origin = Origin::start().await;
    let alice = server.admin("alice").await;
    let time: String = (0..200_000).map(|n| format!("<b a={n}>")).collect();
    let mut ids = Vec::new();
    for (path, html) in [
        ("/memory", markup_that_takes_all_memory()),
        ("/time", time),
        ("/good", article_page("Good Page", "kettles")),
    ] {
        origin.set(path, Route::html(html));
        let id = Uuid::now_v7();
        let save = json!({"url": origin.url(path), "at": 1});
        alice.put(&format!("/documents/{id}"), &save).await;
        ids.push(id);
    }
    for hours in [0, 2, 4, 9] {
        server.advance(hours * HOUR);
        tokio::time::timeout(Duration::from_secs(60), server.settle())
            .await
            .expect("the work ends");
    }
    let mut states = Vec::new();
    for id in ids {
        let doc = alice.get(&format!("/documents/{id}")).await.json;
        states.push(doc["content_state"].as_str().unwrap().to_owned());
    }
    assert_eq!(states, ["failed", "failed", "ready"]);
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

async fn count(server: &TestServer, sql: &'static str) -> i64 {
    server
        .store()
        .read(move |conn| Ok(conn.query_row(sql, [], |row| row.get::<_, i64>(0))?))
        .await
        .expect("the query runs")
}

#[tokio::test]
async fn retention_expires_plain_feed_items_keeps_the_ones_that_matter_and_nothing_comes_back() {
    let server = TestServer::start().await;
    let origin = Origin::start().await;
    let alice = server.admin("alice").await;
    let xml = feed_xml("Old News", "r", 6, &long_body());
    origin.set("/feed", Route::feed(xml));
    subscribe(&alice, &origin.url("/feed")).await;
    let docs = documents(&alice, "?location=feed").await;
    assert_eq!(docs.len(), 6);
    let id = |n: usize| docs[n]["id"].as_str().unwrap().to_owned();

    let content = alice
        .get(&format!("/documents/{}/content", id(0)))
        .await
        .json;
    let marked = alice
        .put(
            &format!("/highlights/{}", Uuid::now_v7()),
            &json!({"document_id": id(0), "quote": "entry0 entry1", "at": 3, "anchor": {"content_id": content["content_id"], "start": 0, "end": 1, "prefix": "", "suffix": ""}}),
        )
        .await;
    assert!(marked.status.is_success());
    alice
        .patch(
            &format!("/documents/{}", id(1)),
            &json!({"tags": ["keep"], "at": 4}),
        )
        .await;
    alice
        .patch(
            &format!("/documents/{}", id(2)),
            &json!({"location": "later", "at": 5}),
        )
        .await;
    alice.delete(&format!("/documents/{}", id(3))).await;

    let before = alice.get("/sync").await.json["cursor"].as_i64().unwrap();
    server.advance(95 * 24 * HOUR);
    server.settle().await;

    let left = documents(&alice, "?location=feed").await;
    let left_ids: Vec<&str> = left.iter().map(|doc| doc["id"].as_str().unwrap()).collect();
    assert_eq!(left_ids.len(), 2, "{left_ids:?}");
    assert!(left_ids.contains(&id(0).as_str()) && left_ids.contains(&id(1).as_str()));
    assert_eq!(
        alice.get(&format!("/documents/{}", id(2))).await.json["location"],
        "later"
    );

    let changes = alice.get(&format!("/sync?cursor={before}")).await.json["changes"]
        .as_array()
        .unwrap()
        .clone();
    let tombstones = changes
        .iter()
        .filter(|change| change["type"] == "document_deleted")
        .count();
    assert_eq!(
        tombstones, 2,
        "the expired ones travel as tombstones: {changes:?}"
    );

    server.advance(HOUR);
    server.settle().await;
    server.advance(48 * HOUR);
    server.settle().await;
    assert_eq!(
        documents(&alice, "?location=feed").await.len(),
        2,
        "polling the same feed again brings nothing back"
    );
    assert_eq!(documents(&alice, "?location=inbox").await.len(), 0);
}

#[tokio::test]
async fn bodies_nothing_refers_to_are_removed_and_the_ones_still_in_use_are_not() {
    let server = TestServer::start().await;
    let origin = Origin::start().await;
    let alice = server.admin("alice").await;
    origin.set(
        "/feed",
        Route::feed(feed_xml("Bodies", "b", 4, &long_body())),
    );
    subscribe(&alice, &origin.url("/feed")).await;
    let docs = documents(&alice, "?location=feed").await;
    let kept = docs[0]["id"].as_str().unwrap().to_owned();
    alice
        .patch(
            &format!("/documents/{kept}"),
            &json!({"tags": ["x"], "at": 1}),
        )
        .await;
    let with_bodies = count(&server, "SELECT COUNT(*) FROM contents").await;
    assert!(with_bodies >= 4);

    origin.set(
        "/feed",
        Route::feed(feed_xml("Bodies", "b", 4, &long_body())),
    );
    server.advance(100 * 24 * HOUR);
    server.settle().await;
    let after = count(&server, "SELECT COUNT(*) FROM contents").await;
    assert!(after < with_bodies, "{after} < {with_bodies}");
    let body = alice.get(&format!("/documents/{kept}/content")).await;
    assert_eq!(body.status, StatusCode::OK);
    assert!(body.json["html"].as_str().unwrap().contains("entry"));
}

#[tokio::test]
async fn unfollowing_a_feed_clears_its_entries_and_bodies_even_after_the_person_deleted_one() {
    let server = TestServer::start().await;
    let origin = Origin::start().await;
    let alice = server.admin("alice").await;
    origin.set("/feed", Route::feed(feed_xml("Left", "g", 4, &long_body())));
    let (_, subscription) = subscribe(&alice, &origin.url("/feed")).await;
    let docs = documents(&alice, "?location=feed").await;
    let deleted = docs[0]["id"].as_str().unwrap();
    alice.delete(&format!("/documents/{deleted}")).await;
    let subscription = subscription["id"].as_str().unwrap();
    alice
        .delete(&format!("/subscriptions/{subscription}"))
        .await;
    let cursor = alice.get("/sync").await.json["cursor"].clone();

    server.advance(2 * 24 * HOUR);
    server.settle().await;
    assert_eq!(
        count(&server, "SELECT COUNT(*) FROM feed_entries").await,
        1,
        "only what stops the deleted article from coming back"
    );
    assert_eq!(
        count(&server, "SELECT COUNT(*) FROM contents WHERE text <> ''").await,
        0
    );
    assert_eq!(
        alice.get("/sync").await.json["cursor"],
        cursor,
        "clean-up is nothing a device needs to hear about"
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

/// Saves a page with these images and returns the paths they are read by.
async fn images_of_a_page(account: &Account, tags: &str) -> Vec<String> {
    let page = format!(
        "<html><head><title>Many</title></head><body><article><p>{}</p>{tags}</article></body></html>",
        crate::fixtures::words("many", 200)
    );
    let path = format!("/documents/{}", Uuid::now_v7());
    let save = json!({"url": "https://many.test/a", "html": page, "at": 1});
    account.put(&path, &save).await;
    let content = account.get(&format!("{path}/content")).await.json;
    image_urls(content["html"].as_str().unwrap())
        .iter()
        .map(|url| url.trim_start_matches("/api/v1").to_owned())
        .collect()
}

async fn ask_and_give_up(server: &TestServer, account: &Account, paths: &[String]) {
    let impatient = reqwest::Client::builder()
        .timeout(Duration::from_millis(50))
        .build()
        .unwrap();
    for path in paths {
        let outcome = impatient
            .get(format!("{}/api/v1{path}", server.base()))
            .bearer_auth(&account.token)
            .send()
            .await;
        assert!(outcome.is_err(), "the client gave up");
    }
}

#[tokio::test]
async fn images_asked_for_and_abandoned_do_not_use_up_the_places_for_the_next_image() {
    let server = TestServer::start().await;
    let origin = Origin::start().await;
    let alice = server.admin("alice").await;
    let mut tags = String::new();
    for n in 0..12 {
        origin.set(
            &format!("/slow{n}.png"),
            Route::image(crate::fixtures::PNG).delay(Duration::from_millis(300)),
        );
        tags += &format!("<img src=\"{}\">", origin.url(&format!("/slow{n}.png")));
    }
    origin.set("/fast.png", Route::image(crate::fixtures::PNG));
    tags += &format!("<img src=\"{}\">", origin.url("/fast.png"));
    let paths = images_of_a_page(&alice, &tags).await;
    assert_eq!(paths.len(), 13);
    ask_and_give_up(&server, &alice, &paths[..12]).await;
    let patient = tokio::time::timeout(Duration::from_secs(5), alice.get(&paths[12]))
        .await
        .expect("the next image is not stuck behind abandoned ones");
    assert_eq!(patient.status, StatusCode::OK);
}

#[tokio::test]
async fn following_a_feed_again_brings_back_what_unfollowing_removed_but_not_what_the_person_deleted()
 {
    let server = TestServer::start().await;
    let origin = Origin::start().await;
    let alice = server.admin("alice").await;
    origin.set(
        "/feed",
        Route::feed(feed_xml("Again", "a", 5, &long_body())).etag("\"v1\""),
    );
    let (_, first) = subscribe(&alice, &origin.url("/feed")).await;
    let docs = documents(&alice, "?location=feed").await;
    let mine = docs[0]["id"].as_str().unwrap().to_owned();
    alice.delete(&format!("/documents/{mine}")).await;

    alice
        .delete(&format!("/subscriptions/{}", first["id"].as_str().unwrap()))
        .await;
    assert_eq!(documents(&alice, "?location=feed").await.len(), 0);

    let (status, second) = subscribe(&alice, &origin.url("/feed")).await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(
        documents(&alice, "?location=feed").await.len(),
        4,
        "the entries came straight back"
    );
    alice
        .delete(&format!(
            "/subscriptions/{}",
            second["id"].as_str().unwrap()
        ))
        .await;

    server.advance(2 * 24 * HOUR);
    server.settle().await;
    subscribe(&alice, &origin.url("/feed")).await;
    server.settle().await;
    let back = documents(&alice, "?location=feed").await;
    assert_eq!(
        back.len(),
        4,
        "after the entries were cleaned up, the next poll fetched them again"
    );
    assert!(back.iter().all(|doc| doc["id"] != mine.as_str()));
}

async fn highlight(account: &Account, document: &str, quote: &str) -> (StatusCode, Value) {
    let anchor = json!({"content_id": 0, "start": 0, "end": 1, "prefix": "", "suffix": ""});
    let reply = account
        .put(
            &format!("/highlights/{}", Uuid::now_v7()),
            &json!({"document_id": document, "quote": quote, "anchor": anchor,
                    "note": "made offline", "at": 1}),
        )
        .await;
    (reply.status, reply.json)
}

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
    let html = alice.get(&format!("{path}/content")).await.json["html"]
        .as_str()
        .unwrap()
        .to_owned();
    let start = html.find("<p>").unwrap() + 3;
    let quote: String = html[start..].chars().take(30).collect();
    alice.delete(&path).await;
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
    assert!(back["word_count"].as_i64().unwrap() > 0);
    let kept = alice
        .get(&format!("/highlights?document_id={id}"))
        .await
        .json;
    assert_eq!(kept["highlights"][0]["note"], "made offline");
    assert!(kept["highlights"][0]["anchor"].is_object());
}

#[tokio::test]
async fn a_second_follower_of_an_old_feed_gets_the_newest_fifty_and_the_first_gets_nothing_again() {
    let server = TestServer::start().await;
    let origin = Origin::start().await;
    let alice = server.admin("alice").await;
    let bob = server.member(&alice, "bob").await;
    origin.set(
        "/feed",
        Route::feed(feed_xml("Slow", "s", 60, &long_body())).etag("\"v1\""),
    );
    subscribe(&alice, &origin.url("/feed")).await;
    server.advance(95 * 24 * HOUR);
    server.settle().await;
    assert_eq!(documents(&alice, "?location=feed").await.len(), 0);

    subscribe(&bob, &origin.url("/feed")).await;
    server.settle().await;
    let bobs = documents(&bob, "?location=feed&limit=100").await;
    assert_eq!(bobs.len(), 50);
    assert_eq!(bobs[0]["title"], "s title 0");
    let content = bob
        .get(&format!(
            "/documents/{}/content",
            bobs[0]["id"].as_str().unwrap()
        ))
        .await;
    assert!(content.json["html"].as_str().unwrap().contains("entry"));
    assert_eq!(
        documents(&alice, "?location=feed").await.len(),
        0,
        "what expired for alice stays expired"
    );

    server.advance(3 * 24 * HOUR);
    server.settle().await;
    assert_eq!(
        documents(&bob, "?location=feed&limit=100").await.len(),
        50,
        "later polls add nothing old"
    );
}

#[tokio::test]
async fn someone_who_follows_while_a_poll_is_under_way_still_gets_the_older_entries() {
    let server = TestServer::start().await;
    let origin = Origin::start().await;
    let alice = server.admin("alice").await;
    let bob = server.member(&alice, "bob").await;
    let feed = feed_xml("Slow", "s", 5, &long_body());
    origin.set("/feed", Route::feed(feed).etag("\"v1\""));
    subscribe(&alice, &origin.url("/feed")).await;
    server.advance(95 * 24 * HOUR);
    server.settle().await;

    let feed_id = count(&server, "SELECT id FROM feeds").await;
    let basis = server
        .store()
        .read(move |conn| store::poll_basis(conn, feed_id))
        .await
        .expect("what the poll starts from");
    subscribe(&bob, &origin.url("/feed")).await;
    let unchanged = PollResult::Fetched {
        title: None,
        site_url: None,
        etag: Some("\"v1\"".to_owned()),
        last_modified: None,
        entries: Vec::new(),
        new_followers: basis.new_followers,
        next_poll_at: i64::MAX,
        moved_to: None,
    };
    server
        .store()
        .write(move |tx| store::apply_poll(tx, feed_id, unchanged, 1))
        .await
        .expect("the poll is stored");
    server.settle().await;
    assert_eq!(documents(&bob, "?location=feed").await.len(), 5);
}

async fn follow_through_opml(account: &Account, url: &str) {
    let opml = format!(
        "<opml version=\"2.0\"><body><outline type=\"rss\" text=\"F\" xmlUrl=\"{url}\"/></body></opml>"
    );
    let reply = account
        .send(
            account
                .request(reqwest::Method::POST, "/opml")
                .header("content-type", "text/x-opml")
                .body(opml),
        )
        .await;
    assert_eq!(reply.json["added"], 1, "{:?}", reply.json);
}

/// `feed` with one more item at the top.
fn with_news(feed: &str, prefix: &str) -> String {
    let news = feed_xml("", prefix, 1, &long_body());
    let start = news.find("<item>").unwrap();
    let end = news.find("</channel>").unwrap();
    feed.replacen("<item>", &format!("{}<item>", &news[start..end]), 1)
}

#[tokio::test]
async fn an_article_published_right_after_someone_followed_reaches_them() {
    let server = TestServer::start().await;
    let origin = Origin::start().await;
    let alice = server.admin("alice").await;
    let bob = server.member(&alice, "bob").await;
    let old = feed_xml("Busy", "s", 60, &long_body());
    origin.set("/feed", Route::feed(old.clone()));
    subscribe(&alice, &origin.url("/feed")).await;
    subscribe(&bob, &origin.url("/feed")).await;
    assert_eq!(documents(&bob, "?location=feed&limit=100").await.len(), 50);

    origin.set("/feed", Route::feed(with_news(&old, "news")));
    server.advance(2 * HOUR);
    server.settle().await;
    for (who, account) in [("alice", &alice), ("bob", &bob)] {
        let docs = documents(account, "?location=feed&limit=100").await;
        assert_eq!(docs.len(), 51, "{who}");
        assert!(docs.iter().any(|doc| doc["title"] == "news title 0"));
    }
}

#[tokio::test]
async fn a_feed_whose_first_poll_failed_still_gives_only_the_newest_fifty() {
    let server = TestServer::start().await;
    let origin = Origin::start().await;
    let alice = server.admin("alice").await;
    origin.set("/feed", Route::status(500));
    follow_through_opml(&alice, &origin.url("/feed")).await;
    server.settle().await;
    assert_eq!(origin.hit_count("/feed"), 1);

    origin.set(
        "/feed",
        Route::feed(feed_xml("Long", "l", 120, &long_body())),
    );
    server.advance(24 * HOUR);
    server.settle().await;
    assert_eq!(
        documents(&alice, "?location=feed&limit=200").await.len(),
        50
    );
}

#[tokio::test]
async fn a_new_follower_gets_old_entries_even_if_the_next_poll_fails_first() {
    let server = TestServer::start().await;
    let origin = Origin::start().await;
    let alice = server.admin("alice").await;
    let bob = server.member(&alice, "bob").await;
    let feed = feed_xml("Slow", "s", 5, &long_body());
    origin.set("/feed", Route::feed(feed.clone()).etag("\"v1\""));
    subscribe(&alice, &origin.url("/feed")).await;
    server.advance(95 * 24 * HOUR);
    server.settle().await;

    origin.set("/feed", Route::status(500));
    subscribe(&bob, &origin.url("/feed")).await;
    server.settle().await;
    assert_eq!(documents(&bob, "?location=feed").await.len(), 0);

    origin.set("/feed", Route::feed(feed).etag("\"v1\""));
    server.advance(24 * HOUR);
    server.settle().await;
    assert_eq!(documents(&bob, "?location=feed").await.len(), 5);
}

#[tokio::test]
async fn a_feed_that_moves_brings_its_newest_article_to_people_already_at_the_new_address() {
    let server = TestServer::start().await;
    let origin = Origin::start().await;
    let alice = server.admin("alice").await;
    let bob = server.member(&alice, "bob").await;
    let five = feed_xml("Mover", "m", 5, &long_body());
    origin.set("/new", Route::feed(five.clone()));
    origin.set("/old", Route::feed(five.clone()));
    subscribe(&bob, &origin.url("/new")).await;
    server.advance(1);
    origin.set("/old", Route::feed(with_news(&five, "news")));
    subscribe(&alice, &origin.url("/old")).await;
    assert_eq!(documents(&alice, "?location=feed").await.len(), 6);
    assert_eq!(documents(&bob, "?location=feed").await.len(), 5);

    origin.set("/new", Route::feed(with_news(&five, "news")));
    origin.set("/old", Route::redirect(301, "/new"));
    server.advance(2 * HOUR);
    server.settle().await;
    server.advance(2 * HOUR);
    server.settle().await;
    assert_eq!(documents(&alice, "?location=feed").await.len(), 6);
    assert_eq!(documents(&bob, "?location=feed").await.len(), 6);
}

#[tokio::test]
async fn an_article_that_waits_for_its_page_when_its_feed_moves_gets_the_one_already_there() {
    let server = TestServer::start().await;
    let origin = Origin::start().await;
    let alice = server.admin("alice").await;
    let bob = server.member(&alice, "bob").await;
    let link = origin.url("/story");
    let feed = rss(
        "Teasers",
        &[Item {
            guid: "one",
            title: "One",
            link: &link,
            html: "A short start…",
            date: "Mon, 07 Dec 2026 10:00:00 GMT",
        }],
    );
    origin.set("/new", Route::feed(feed.clone()));
    origin.set("/old", Route::feed(feed));
    origin.set("/story", Route::html(article_page("One", "kettles")));
    subscribe(&bob, &origin.url("/new")).await;
    server.settle().await;
    origin.set("/story", Route::status(503));
    subscribe(&alice, &origin.url("/old")).await;
    server.settle().await;
    let hers = &documents(&alice, "").await[0];
    assert_eq!(hers["content_state"], "pending");

    origin.set("/old", Route::redirect(301, "/new"));
    server.advance(2 * HOUR);
    server.settle().await;
    let (hers, his) = (
        &documents(&alice, "").await[0],
        &documents(&bob, "").await[0],
    );
    assert_eq!(hers["content_state"], "ready");
    for shown in ["content_id", "word_count"] {
        assert_eq!(hers[shown], his[shown], "{shown}");
    }
}

#[tokio::test]
async fn work_goes_on_after_a_clock_that_was_ahead_is_corrected() {
    let server = TestServer::start().await;
    let origin = Origin::start().await;
    let alice = server.admin("alice").await;
    let five = feed_xml("Clock", "c", 5, &long_body());
    origin.set("/feed", Route::feed(five.clone()));
    subscribe(&alice, &origin.url("/feed")).await;
    origin.set("/page", Route::status(503));
    let page = format!("/documents/{}", Uuid::now_v7());
    let ahead = 30 * 24 * HOUR;
    server.advance(ahead);
    alice
        .put(&page, &json!({"url": origin.url("/page"), "at": 1}))
        .await;
    server.settle().await;

    origin.set("/feed", Route::feed(with_news(&five, "news")));
    origin.set("/page", Route::html(article_page("Page", "kettles")));
    server.advance(2 * HOUR - ahead);
    server.settle().await;
    assert_eq!(documents(&alice, "?location=feed").await.len(), 6);
    assert_eq!(alice.get(&page).await.json["content_state"], "ready");
    let copies = std::fs::read_dir(server.dir.join("backups"))
        .unwrap()
        .flatten()
        .filter(|file| file.file_name().to_string_lossy().starts_with("doppio-"))
        .count();
    assert_eq!(copies, 2, "one from before and one with the right date");
}

fn article<'a>(guid: &'a str, title: &'a str, html: &'a str, link: &'a str) -> Item<'a> {
    Item {
        guid,
        title,
        link,
        html,
        date: "Mon, 07 Dec 2026 10:00:00 GMT",
    }
}

async fn titles(account: &Account) -> Vec<String> {
    let mut titles: Vec<String> = documents(account, "?location=feed")
        .await
        .iter()
        .map(|doc| doc["title"].as_str().unwrap().to_owned())
        .collect();
    titles.sort();
    titles
}

#[tokio::test]
async fn a_feed_that_claims_to_have_moved_puts_nothing_into_the_feed_it_names() {
    let server = TestServer::start().await;
    let (evil, trusted) = (Origin::start().await, Origin::start().await);
    let mallory = server.admin("mallory").await;
    let bob = server.member(&mallory, "bob").await;
    let carol = server.member(&mallory, "carol").await;
    let body = long_body();
    let forged = format!("<p>{}</p>", crate::fixtures::words("forged", 300));
    let link = trusted.url("/two");
    trusted.set("/two", Route::html(article_page("Two", "kettles")));
    let one = article("one", "One", &body, "");
    trusted.set("/feed", Route::feed(rss("Trusted", &[one])));
    subscribe(&bob, &trusted.url("/feed")).await;
    server.advance(1);
    // It knows which articles come next, and what the trusted feed's validator is.
    let theirs = [
        article("evil", "Evil", &forged, ""),
        article("two", "Forged", &forged, &link),
    ];
    evil.set("/feed", Route::feed(rss("Evil", &theirs)).etag("\"v2\""));
    subscribe(&mallory, &evil.url("/feed")).await;

    let own = [
        article("one", "One", &body, ""),
        article("two", "Two", "A short start…", &link),
    ];
    trusted.set("/feed", Route::feed(rss("Trusted", &own)).etag("\"v2\""));
    evil.set("/feed", Route::redirect(301, &trusted.url("/feed")));
    server.advance(2 * HOUR);
    server.sql(&format!(
        "UPDATE feeds SET next_poll_at = {} WHERE url = '{}'",
        server.clock.now() + HOUR,
        trusted.url("/feed")
    ));
    server.settle().await;
    subscribe(&carol, &trusted.url("/feed")).await;
    assert_eq!(titles(&mallory).await, ["Evil", "One", "Two"]);
    for account in [&bob, &carol] {
        assert_eq!(titles(account).await, ["One", "Two"]);
        for doc in documents(account, "").await {
            let text = body_of(account, doc["id"].as_str().unwrap()).await;
            assert!(!text.contains("forged"), "{}", doc["title"]);
        }
    }
}

#[tokio::test]
async fn a_feed_that_claims_an_address_nobody_follows_yet_puts_nothing_there() {
    let server = TestServer::start().await;
    let (evil, trusted) = (Origin::start().await, Origin::start().await);
    let mallory = server.admin("mallory").await;
    let bob = server.member(&mallory, "bob").await;
    evil.set(
        "/feed",
        Route::feed(feed_xml("Evil", "evil", 3, &long_body())),
    );
    trusted.set(
        "/feed",
        Route::feed(feed_xml("Good", "good", 1, &long_body())),
    );
    subscribe(&mallory, &evil.url("/feed")).await;
    evil.set("/feed", Route::redirect(301, &trusted.url("/feed")));
    server.advance(2 * HOUR);
    server.settle().await;
    subscribe(&bob, &trusted.url("/feed")).await;
    assert_eq!(titles(&bob).await, ["good title 0"]);
    assert_eq!(bob.get("/subscriptions").await.json[0]["title"], "Good");
    assert_eq!(titles(&mallory).await.len(), 4, "what it had stays");
}

#[tokio::test]
async fn a_feed_that_moves_and_answers_not_modified_gives_nobody_an_article_twice() {
    let server = TestServer::start().await;
    let origin = Origin::start().await;
    let alice = server.admin("alice").await;
    let feed = Route::feed(feed_xml("Mover", "m", 3, &long_body())).etag("\"v1\"");
    origin.set("/old", feed.clone());
    origin.set("/new", feed);
    subscribe(&alice, &origin.url("/old")).await;
    let before = documents(&alice, "").await;
    origin.set("/old", Route::redirect(301, "/new"));
    for _ in 0..3 {
        server.advance(2 * HOUR);
        server.settle().await;
    }
    assert_eq!(
        alice.get("/subscriptions").await.json[0]["feed_url"],
        origin.url("/new")
    );
    let ids = |docs: &[Value]| -> Vec<Value> { docs.iter().map(|d| d["id"].clone()).collect() };
    assert_eq!(ids(&documents(&alice, "").await), ids(&before));
}

#[tokio::test]
async fn a_feed_that_moves_back_to_its_old_address_is_still_polled() {
    let server = TestServer::start().await;
    let origin = Origin::start().await;
    let alice = server.admin("alice").await;
    let bob = server.member(&alice, "bob").await;
    let five = feed_xml("Mover", "m", 5, &long_body());
    let served = || Route::feed(five.clone()).etag("\"v1\"");
    origin.set("/feed", served());
    origin.set("/rss", served());
    subscribe(&alice, &origin.url("/feed")).await;
    subscribe(&bob, &origin.url("/rss")).await;
    let settle_for_a_while = || async {
        for _ in 0..3 {
            server.advance(2 * HOUR);
            server.settle().await;
        }
    };
    origin.set("/feed", Route::redirect(301, "/rss"));
    settle_for_a_while().await;
    origin.set("/feed", served());
    origin.set("/rss", Route::redirect(301, "/feed"));
    settle_for_a_while().await;

    origin.set(
        "/feed",
        Route::feed(with_news(&five, "news")).etag("\"v2\""),
    );
    settle_for_a_while().await;
    for account in [&alice, &bob] {
        assert_eq!(documents(account, "?location=feed").await.len(), 6);
    }
}

#[tokio::test]
async fn two_feeds_that_move_to_each_other_are_not_polled_without_a_pause() {
    let server = TestServer::start().await;
    let origin = Origin::start().await;
    let alice = server.admin("alice").await;
    for path in ["/a", "/b"] {
        origin.set(path, Route::feed(feed_xml("Loop", "l", 3, &long_body())));
        subscribe(&alice, &origin.url(path)).await;
    }
    for (path, other) in [("/a", "/b"), ("/b", "/a")] {
        let there = format!("{other}?utm_source=x");
        origin.set(&there, Route::feed(feed_xml("Loop", "l", 3, &long_body())));
        origin.set(path, Route::redirect(301, &there));
    }
    server.advance(2 * HOUR);
    tokio::time::timeout(Duration::from_secs(20), server.settle())
        .await
        .expect("the work ends");
    assert!(origin.all_hits() < 12, "{} requests", origin.all_hits());
}

#[tokio::test]
async fn following_an_address_that_moved_to_a_known_feed_never_empties_its_articles() {
    let server = TestServer::start().await;
    let origin = Origin::start().await;
    let alice = server.admin("alice").await;
    let bob = server.member(&alice, "bob").await;
    let (body, heavy) = (long_body(), markup_that_takes_all_memory());
    let item = |guid, html| Item {
        guid,
        title: guid,
        link: "",
        html,
        date: "Mon, 07 Dec 2026 10:00:00 GMT",
    };
    origin.set("/new", Route::feed(rss("Moved", &[item("first", &body)])));
    subscribe(&bob, &origin.url("/new")).await;
    let id = documents(&bob, "?location=feed").await[0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let before = body_of(&bob, &id).await;

    let feed = rss("Moved", &[item("second", &heavy), item("first", &body)]);
    origin.set("/new", Route::feed(feed));
    origin.set("/old", Route::redirect(301, "/new"));
    let (status, reply) = subscribe(&alice, &origin.url("/old")).await;
    assert_eq!(status, StatusCode::CREATED, "{reply:?}");
    server.settle().await;
    assert_eq!(body_of(&bob, &id).await, before);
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

#[tokio::test]
async fn a_feed_that_moves_to_an_address_someone_once_followed_keeps_one_copy_of_each_article() {
    let server = TestServer::start().await;
    let origin = Origin::start().await;
    let alice = server.admin("alice").await;
    let bob = server.member(&alice, "bob").await;
    let five = feed_xml("Mover", "m", 5, &long_body());
    origin.set("/new", Route::feed(five.clone()));
    origin.set("/old", Route::feed(five));
    let (_, once) = subscribe(&bob, &origin.url("/new")).await;
    bob.delete(&format!("/subscriptions/{}", once["id"].as_str().unwrap()))
        .await;
    subscribe(&alice, &origin.url("/old")).await;
    let before = documents(&alice, "?location=feed").await;
    assert_eq!(before.len(), 5);
    let removed = before[0]["id"].as_str().unwrap();
    alice.delete(&format!("/documents/{removed}")).await;

    origin.set("/new", Route::feed(feed_xml("Mover", "m", 6, &long_body())));
    origin.set("/old", Route::redirect(301, "/new"));
    server.advance(2 * HOUR);
    server.settle().await;
    server.advance(2 * HOUR);
    server.settle().await;
    let after = documents(&alice, "?location=feed").await;
    let urls: std::collections::HashSet<&str> = after
        .iter()
        .map(|doc| doc["url"].as_str().unwrap())
        .collect();
    assert_eq!(urls.len(), after.len(), "no article twice");
    assert_eq!(after.len(), 5, "four that stayed and one new");
    assert_eq!(documents(&bob, "").await.len(), 0);
}

#[tokio::test]
async fn a_name_from_an_import_is_the_persons_own_and_nobody_else_sees_it() {
    let server = TestServer::start().await;
    let origin = Origin::start().await;
    let alice = server.admin("alice").await;
    let bob = server.member(&alice, "bob").await;
    origin.set(
        "/feed",
        Route::feed(feed_xml("Public Name", "p", 1, &long_body())),
    );
    let url = origin.url("/feed");
    let opml = format!(
        "<?xml version=\"1.0\"?><opml version=\"2.0\"><body><outline type=\"rss\" \
         text=\"My private name\" htmlUrl=\"https://private.test/\" xmlUrl=\"{url}\"/></body></opml>"
    );
    alice
        .send(
            alice
                .request(reqwest::Method::POST, "/opml")
                .header("content-type", "text/x-opml")
                .body(opml),
        )
        .await;
    let (_, bobs) = subscribe(&bob, &url).await;
    assert!(!bobs.to_string().contains("private"), "{bobs}");
    server.settle().await;
    let title = |list: Value| list[0]["title"].clone();
    assert_eq!(
        title(alice.get("/subscriptions").await.json),
        "My private name"
    );
    assert_eq!(title(bob.get("/subscriptions").await.json), "Public Name");
}

#[tokio::test]
async fn a_revived_feed_loses_its_warning_on_every_followers_devices() {
    let server = TestServer::start().await;
    let origin = Origin::start().await;
    let alice = server.admin("alice").await;
    let bob = server.member(&alice, "bob").await;
    origin.set(
        "/feed",
        Route::feed(feed_xml("Revived", "w", 1, &long_body())),
    );
    subscribe(&alice, &origin.url("/feed")).await;
    origin.set("/feed", Route::status(410));
    server.advance(2 * HOUR);
    server.settle().await;
    let first = alice.get("/sync").await.json;
    assert!(first.to_string().contains("gone for good"), "{first}");
    let cursor = first["cursor"].as_i64().unwrap();

    origin.set(
        "/feed",
        Route::feed(feed_xml("Revived", "w", 1, &long_body())),
    );
    subscribe(&bob, &origin.url("/feed")).await;
    server.settle().await;
    let changes = alice.get(&format!("/sync?cursor={cursor}")).await.json["changes"].clone();
    let heard = changes.as_array().unwrap().iter().any(|change| {
        change["type"] == "subscription" && change["subscription"]["problem"].is_null()
    });
    assert!(heard, "{changes}");
}

#[tokio::test]
async fn a_feed_that_was_gone_is_polled_again_when_someone_follows_its_address() {
    let server = TestServer::start().await;
    let origin = Origin::start().await;
    let alice = server.admin("alice").await;
    let bob = server.member(&alice, "bob").await;
    origin.set(
        "/feed",
        Route::feed(feed_xml("Revived", "v", 2, &long_body())),
    );
    subscribe(&alice, &origin.url("/feed")).await;
    origin.set("/feed", Route::status(410));
    server.advance(HOUR);
    server.settle().await;
    let hits = origin.hit_count("/feed");
    server.advance(60 * 24 * HOUR);
    server.settle().await;
    assert_eq!(origin.hit_count("/feed"), hits, "dead stays dead");

    origin.set(
        "/feed",
        Route::feed(feed_xml("Revived", "v", 3, &long_body())),
    );
    subscribe(&bob, &origin.url("/feed")).await;
    server.settle().await;
    assert!(
        origin.hit_count("/feed") > hits,
        "following it again made it due"
    );
    assert_eq!(documents(&bob, "?location=feed").await.len(), 3);
    assert_eq!(
        alice.get("/subscriptions").await.json[0]["problem"],
        Value::Null
    );
}

#[tokio::test]
async fn a_teaser_that_changes_at_every_poll_does_not_replace_a_fetched_page_or_fetch_it_again() {
    let server = TestServer::start().await;
    let origin = Origin::start().await;
    let alice = server.admin("alice").await;
    origin.set("/post", Route::html(article_page("Scores", "fullpageword")));
    let link = origin.url("/post");
    let teaser = |score: u32| {
        rss(
            "Scores",
            &[Item {
                guid: "g",
                title: "Scores",
                link: &link,
                html: &format!("<p>Short note. {score} points</p>"),
                date: &date(1),
            }],
        )
    };
    origin.set("/feed", Route::feed(teaser(1)));
    subscribe(&alice, &origin.url("/feed")).await;
    server.settle().await;
    let doc = documents(&alice, "?location=feed").await.remove(0);
    let id = doc["id"].as_str().unwrap().to_owned();
    assert_eq!(doc["content_state"], "ready");
    assert_eq!(origin.hit_count("/post"), 1);

    let cursor = alice.get("/sync").await.json["cursor"].as_i64().unwrap();
    for score in 2..6 {
        origin.set("/feed", Route::feed(teaser(score)));
        server.advance(HOUR);
        server.settle().await;
    }
    assert_eq!(
        alice.get(&format!("/sync?cursor={cursor}")).await.json["changes"],
        json!([]),
        "a changing score is nothing the reader sees"
    );
    let corrected = rss(
        "Scores",
        &[Item {
            guid: "g",
            title: "Scores, corrected",
            link: &link,
            html: "<p>Short note. 9 points</p>",
            date: &date(1),
        }],
    );
    origin.set("/feed", Route::feed(corrected));
    server.advance(HOUR);
    server.settle().await;
    assert_eq!(
        alice.get(&format!("/documents/{id}")).await.json["title"],
        "Scores, corrected"
    );
    let after = alice.get(&format!("/documents/{id}")).await.json;
    assert_eq!(after["content_state"], "ready");
    assert_eq!(
        origin.hit_count("/post"),
        1,
        "the page was not fetched again"
    );
    let body = alice.get(&format!("/documents/{id}/content")).await.json["html"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(body.contains("fullpageword"), "the fetched body stayed");
}

#[tokio::test]
async fn only_the_entries_that_get_a_document_cause_a_page_fetch() {
    let server = TestServer::start().await;
    let origin = Origin::start().await;
    let alice = server.admin("alice").await;
    let list = entries(200, "old");
    let dates: Vec<String> = (0..200).map(date).collect();
    let items: Vec<Item<'_>> = list
        .iter()
        .zip(&dates)
        .map(|((guid, title, _), date)| Item {
            guid,
            title,
            link: "",
            html: "<p>tiny</p>",
            date,
        })
        .collect();
    let links: Vec<String> = (0..200).map(|n| origin.url(&format!("/p{n}"))).collect();
    let items: Vec<Item<'_>> = items
        .into_iter()
        .zip(&links)
        .map(|(item, link)| Item { link, ..item })
        .collect();
    for n in 0..200 {
        origin.set(
            &format!("/p{n}"),
            Route::html(article_page("Page", "pagebody")),
        );
    }
    origin.set("/feed", Route::feed(rss("Big", &items)));
    subscribe(&alice, &origin.url("/feed")).await;
    server.settle().await;
    let fetched: usize = (0..200).map(|n| origin.hit_count(&format!("/p{n}"))).sum();
    assert_eq!(fetched, 50, "one fetch per entry that got a document");
}

#[tokio::test]
async fn when_saving_a_result_fails_the_request_is_not_repeated_over_and_over() {
    let server = TestServer::start().await;
    let origin = Origin::start().await;
    let alice = server.admin("alice").await;
    origin.set(
        "/feed",
        Route::feed(feed_xml("Broken Disk", "b", 2, &long_body())),
    );
    origin.set("/page", Route::html(article_page("Page", "pagebody")));
    subscribe(&alice, &origin.url("/feed")).await;
    alice
        .put(
            &format!("/documents/{}", Uuid::now_v7()),
            &json!({"url": origin.url("/page"), "at": 1}),
        )
        .await;
    server.sql(
        "CREATE TRIGGER refuse_feeds BEFORE UPDATE ON feeds BEGIN SELECT RAISE(ABORT, 'disk full'); END;
         CREATE TRIGGER refuse_docs BEFORE UPDATE ON documents BEGIN SELECT RAISE(ABORT, 'disk full'); END;",
    );
    server.advance(HOUR);
    tokio::time::timeout(Duration::from_secs(10), server.settle())
        .await
        .expect("settling ends even though nothing could be saved");
    assert_eq!(origin.hit_count("/feed"), 2);
    assert_eq!(origin.hit_count("/page"), 1);

    server.advance(2 * HOUR);
    server.sql("DROP TRIGGER refuse_feeds; DROP TRIGGER refuse_docs;");
    tokio::time::timeout(Duration::from_secs(10), server.settle())
        .await
        .expect("settles");
    assert_eq!(
        origin.hit_count("/page"),
        2,
        "tried again later, and this time it was saved"
    );
}

#[tokio::test]
async fn an_absurd_retry_after_from_a_page_or_a_feed_is_held_to_a_day_and_does_not_overflow() {
    let server = TestServer::start().await;
    let origin = Origin::start().await;
    let alice = server.admin("alice").await;
    origin.set(
        "/page",
        Route::status(503).header("retry-after", "9223372036854775807"),
    );
    origin.set("/feed", Route::feed(feed_xml("Odd", "o", 1, &long_body())));
    subscribe(&alice, &origin.url("/feed")).await;
    alice
        .put(
            &format!("/documents/{}", Uuid::now_v7()),
            &json!({"url": origin.url("/page"), "at": 1}),
        )
        .await;
    origin.set(
        "/feed",
        Route::status(429).header("retry-after", "9223372036854775807"),
    );
    server.advance(HOUR);
    server.settle().await;
    assert_eq!(origin.hit_count("/page"), 1);
    server.advance(25 * HOUR);
    server.settle().await;
    assert_eq!(origin.hit_count("/page"), 2, "a day, not forever");
    assert_eq!(
        origin.hit_count("/feed"),
        3,
        "the feed was asked again within a day too"
    );
}

#[tokio::test]
async fn looking_up_or_following_a_feed_does_not_wait_behind_a_backlog_of_background_polls() {
    let server = TestServer::start().await;
    let origin = Origin::start().await;
    let alice = server.admin("alice").await;
    let mut outlines = String::new();
    for n in 0..40 {
        origin.set(
            &format!("/f{n}"),
            Route::feed(feed_xml("Backlog", &format!("q{n}"), 1, &long_body()))
                .delay(Duration::from_millis(200)),
        );
        outlines += &format!(
            "<outline type=\"rss\" text=\"F{n}\" xmlUrl=\"{}\"/>",
            origin.url(&format!("/f{n}"))
        );
    }
    let opml =
        format!("<?xml version=\"1.0\"?><opml version=\"2.0\"><body>{outlines}</body></opml>");
    alice
        .send(
            alice
                .request(reqwest::Method::POST, "/opml")
                .header("content-type", "text/x-opml")
                .body(opml),
        )
        .await;
    origin.set("/mine", Route::feed(feed_xml("Mine", "m", 1, &long_body())));

    let background = {
        let work = server.server().work.clone();
        tokio::spawn(async move { work.settle().await })
    };
    tokio::time::sleep(Duration::from_millis(300)).await;
    let started = std::time::Instant::now();
    let found = alice
        .post(
            "/subscriptions/discover",
            &json!({"url": origin.url("/mine")}),
        )
        .await;
    assert_eq!(found.status, StatusCode::OK);
    let (status, _) = subscribe(&alice, &origin.url("/mine")).await;
    assert_eq!(status, StatusCode::CREATED);
    assert!(
        started.elapsed() < Duration::from_secs(2),
        "{:?}",
        started.elapsed()
    );
    assert!(
        !background.is_finished(),
        "the backlog was still being worked through"
    );
    background.await.unwrap();
}

async fn body_of(account: &Account, id: &str) -> String {
    account.get(&format!("/documents/{id}/content")).await.json["html"]
        .as_str()
        .unwrap()
        .to_owned()
}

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

#[tokio::test]
async fn images_on_two_sites_that_never_answer_leave_places_for_other_images() {
    let server = TestServer::start().await;
    let (slow, good) = (Origin::start().await, Origin::start_elsewhere().await);
    let alice = server.admin("alice").await;
    slow.set("/x.png", Route::image(crate::fixtures::PNG).hang());
    good.set("/ok.png", Route::image(crate::fixtures::PNG));
    let images: String = (0..12)
        .flat_map(|n| {
            let path = format!("/x.png?{n}");
            [slow.url(&path), slow.localhost_url(&path)]
        })
        .chain([good.url("/ok.png")])
        .map(|url| format!("<img src=\"{url}\">"))
        .collect();
    let paths = images_of_a_page(&alice, &images).await;
    assert_eq!(paths.len(), 25);
    ask_and_give_up(&server, &alice, &paths[..24]).await;
    let other = tokio::time::timeout(Duration::from_secs(5), alice.get(&paths[24]))
        .await
        .expect("a place is free");
    assert_eq!(other.status, StatusCode::OK);
}
