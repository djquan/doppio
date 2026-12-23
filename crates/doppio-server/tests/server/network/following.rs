//! Finding, following and importing feeds, and what a follower gets.

use std::time::Duration;

use doppio_server::store::{self, PollResult};
use doppio_server::test_support::{Account, TestServer};
use reqwest::StatusCode;
use serde_json::{Value, json};

use super::{HOUR, count, documents, feed_xml, long_body, subscribe, with_news};
use crate::fixtures::article_page;
use crate::origin::{Origin, Route};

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
