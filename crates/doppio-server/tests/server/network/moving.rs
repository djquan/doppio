//! Feeds that move to another address.

use std::time::Duration;

use doppio_server::test_support::{Account, TestServer};
use reqwest::StatusCode;
use serde_json::Value;

use super::{
    HOUR, body_of, documents, feed_xml, long_body, markup_that_takes_all_memory, subscribe,
    with_news,
};
use crate::fixtures::{Item, article_page, rss};
use crate::origin::{Origin, Route};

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
