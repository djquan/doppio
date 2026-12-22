use doppio_server::now_ms;
use doppio_server::test_support::{FeedDocument, TestServer, add_feed_document, follow_feed};
use reqwest::StatusCode;
use serde_json::json;
use uuid::Uuid;

#[tokio::test]
async fn subscriptions_list_with_the_feed_title_until_renamed_and_an_empty_string_clears() {
    let server = TestServer::start().await;
    let alice = server.admin("alice").await;
    let feed = follow_feed(
        &server.store(),
        alice.id,
        "https://a.test/feed",
        "Feed Title",
    )
    .await;
    let path = format!("/subscriptions/{}", feed.subscription_id);

    let list = alice.get("/subscriptions").await;
    assert_eq!(list.json[0]["title"], "Feed Title");
    assert_eq!(list.json[0]["feed_url"], "https://a.test/feed");
    assert_eq!(list.json[0]["folder"], serde_json::Value::Null);
    assert_eq!(list.json[0]["problem"], serde_json::Value::Null);

    let renamed = alice
        .patch(&path, &json!({"title": " Mine ", "folder": "News"}))
        .await;
    assert_eq!(renamed.json["title"], "Mine");
    assert_eq!(renamed.json["folder"], "News");

    let only_folder = alice.patch(&path, &json!({"folder": ""})).await;
    assert_eq!(only_folder.json["title"], "Mine", "an absent field stays");
    assert_eq!(only_folder.json["folder"], serde_json::Value::Null);
    let cleared = alice.patch(&path, &json!({"title": ""})).await;
    assert_eq!(cleared.json["title"], "Feed Title");
}

#[tokio::test]
async fn replaying_a_subscription_patch_makes_no_new_revision() {
    let server = TestServer::start().await;
    let alice = server.admin("alice").await;
    let feed = follow_feed(&server.store(), alice.id, "https://a.test/feed", "T").await;
    let path = format!("/subscriptions/{}", feed.subscription_id);
    alice.patch(&path, &json!({"folder": "F"})).await;
    let cursor = alice.get("/sync").await.json["cursor"].as_i64().unwrap();
    alice.patch(&path, &json!({"folder": "F"})).await;
    assert_eq!(
        alice.get(&format!("/sync?cursor={cursor}")).await.json["changes"],
        json!([])
    );
}

#[tokio::test]
async fn a_feed_that_keeps_failing_shows_its_problem_but_one_failure_does_not() {
    let server = TestServer::start().await;
    let alice = server.admin("alice").await;
    let feed = follow_feed(&server.store(), alice.id, "https://a.test/feed", "T").await;
    let fail = |n: i64| {
        let store = server.store();
        async move {
            for _ in 0..n {
                store
                    .write(move |tx| {
                        doppio_server::store::record_feed_failure(tx, feed.feed_id, "HTTP 500")
                    })
                    .await
                    .unwrap();
            }
        }
    };
    fail(2).await;
    assert_eq!(
        alice.get("/subscriptions").await.json[0]["problem"],
        serde_json::Value::Null
    );
    fail(1).await;
    assert_eq!(
        alice.get("/subscriptions").await.json[0]["problem"],
        "HTTP 500"
    );
}

#[tokio::test]
async fn unsubscribing_deletes_untouched_feed_documents_and_keeps_the_ones_that_matter() {
    let server = TestServer::start().await;
    let alice = server.admin("alice").await;
    let feed = follow_feed(&server.store(), alice.id, "https://a.test/feed", "T").await;
    let mut ids = Vec::new();
    for n in 0..5 {
        let (id, _) = add_feed_document(
            &server.store(),
            FeedDocument {
                user: alice.id,
                feed: &feed,
                guid: &format!("g{n}"),
                title: "Post",
                text: "body text",
                sort_at: 1000 + n,
            },
        )
        .await;
        ids.push(id);
    }
    let [plain, highlighted, tagged, saved_for_later, plain2] =
        [ids[0], ids[1], ids[2], ids[3], ids[4]];
    alice
        .put(
            &format!("/highlights/{}", Uuid::now_v7()),
            &json!({"document_id": highlighted, "quote": "body", "at": now_ms() - 10}),
        )
        .await;
    alice
        .patch(
            &format!("/documents/{tagged}"),
            &json!({"tags": ["keep"], "at": now_ms() - 10}),
        )
        .await;
    alice
        .patch(
            &format!("/documents/{saved_for_later}"),
            &json!({"location": "later", "at": now_ms() - 10}),
        )
        .await;

    let cursor = alice.get("/sync").await.json["cursor"].as_i64().unwrap();
    let path = format!("/subscriptions/{}", feed.subscription_id);
    assert_eq!(alice.delete(&path).await.status, StatusCode::NO_CONTENT);

    let left: Vec<String> = alice.get("/documents").await.json["documents"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| d["id"].as_str().unwrap().to_owned())
        .collect();
    let mut want: Vec<String> = [highlighted, tagged, saved_for_later]
        .iter()
        .map(Uuid::to_string)
        .collect();
    want.sort();
    let mut left_sorted = left.clone();
    left_sorted.sort();
    assert_eq!(left_sorted, want);
    assert_eq!(alice.get("/subscriptions").await.json, json!([]));

    let sync = alice.get(&format!("/sync?cursor={cursor}")).await.json;
    let deleted: Vec<&str> = sync["changes"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| c["type"] == "document_deleted")
        .map(|c| c["id"].as_str().unwrap())
        .collect();
    for gone in [plain, plain2] {
        assert!(deleted.contains(&gone.to_string().as_str()));
    }
    assert!(
        sync["changes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c["type"] == "subscription_deleted")
    );

    let cursor = sync["cursor"].as_i64().unwrap();
    assert_eq!(
        alice.delete(&path).await.status,
        StatusCode::NO_CONTENT,
        "repeat"
    );
    assert_eq!(
        alice.get(&format!("/sync?cursor={cursor}")).await.json["changes"],
        json!([])
    );
}

#[tokio::test]
async fn two_people_following_one_feed_do_not_affect_each_other() {
    let server = TestServer::start().await;
    let alice = server.admin("alice").await;
    let bob = server.member(&alice, "bob").await;
    let a = follow_feed(
        &server.store(),
        alice.id,
        "https://shared.test/feed",
        "Shared",
    )
    .await;
    let b = follow_feed(
        &server.store(),
        bob.id,
        "https://shared.test/feed",
        "Shared",
    )
    .await;
    assert_eq!(a.feed_id, b.feed_id, "one feed, one poll");
    add_feed_document(
        &server.store(),
        FeedDocument {
            user: alice.id,
            feed: &a,
            guid: "ga",
            title: "P",
            text: "text",
            sort_at: 1,
        },
    )
    .await;
    add_feed_document(
        &server.store(),
        FeedDocument {
            user: bob.id,
            feed: &b,
            guid: "gb",
            title: "P",
            text: "text",
            sort_at: 1,
        },
    )
    .await;

    assert_eq!(
        alice
            .delete(&format!("/subscriptions/{}", a.subscription_id))
            .await
            .status,
        StatusCode::NO_CONTENT
    );
    assert_eq!(alice.get("/documents").await.json["documents"], json!([]));
    assert_eq!(
        bob.get("/documents").await.json["documents"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        bob.get("/subscriptions")
            .await
            .json
            .as_array()
            .unwrap()
            .len(),
        1
    );
}
