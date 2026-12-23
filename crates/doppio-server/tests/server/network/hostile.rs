//! Feeds and pages made to do harm, or that are too much to read.

use std::time::Duration;

use doppio_server::test_support::TestServer;
use reqwest::StatusCode;
use serde_json::json;
use uuid::Uuid;

use super::{HOUR, body_of, documents, long_body, markup_that_takes_all_memory, subscribe};
use crate::fixtures::{Item, article_page, date, rss};
use crate::origin::{Origin, Route};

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
