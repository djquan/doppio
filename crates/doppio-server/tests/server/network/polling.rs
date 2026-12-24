//! What a poll changes, and when the next one is.

use std::time::Duration;

use doppio_server::test_support::TestServer;
use serde_json::{Value, json};
use uuid::Uuid;

use super::{HOUR, documents, entries, feed_xml, long_body, subscribe, with_news};
use crate::fixtures::{Item, article_page, date, rss};
use crate::origin::{Origin, Route};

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

    let bob = server.member(&alice, "bob").await;
    subscribe(&bob, &origin.url("/feed")).await;
    let later = documents(&bob, "?location=feed").await.remove(0);
    assert_eq!(later["content_id"], doc["content_id"]);
    assert_eq!(
        later["excerpt"], doc["excerpt"],
        "a later subscriber sees the same preview"
    );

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
