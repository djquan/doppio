//! What is removed, and what stays.

use doppio_server::test_support::TestServer;
use reqwest::StatusCode;
use serde_json::json;
use uuid::Uuid;

use super::{HOUR, count, documents, feed_xml, long_body, subscribe};
use crate::origin::{Origin, Route};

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
