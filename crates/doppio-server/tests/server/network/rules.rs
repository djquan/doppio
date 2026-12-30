use doppio_server::test_support::TestServer;
use reqwest::StatusCode;
use serde_json::json;
use uuid::Uuid;

use super::{HOUR, documents, feed_xml, long_body, subscribe};
use crate::origin::{Origin, Route};

const PATH: &str = "/feed-rules";

#[tokio::test]
async fn feed_rules_are_private_and_stale_edits_cannot_remove_a_newer_rule() {
    let server = TestServer::start().await;
    let origin = Origin::start().await;
    let alice = server.admin("alice").await;
    let bob = server.member(&alice, "bob").await;
    origin.set(
        "/feed",
        Route::feed(feed_xml("Coffee", "cup", 1, &long_body())),
    );
    let (_, feed) = subscribe(&alice, &origin.url("/feed")).await;
    let empty = json!({"version": null, "rules": []});
    assert_eq!(alice.get(PATH).await.json, empty);
    let initial = json!({"rules": [{"subscription_id":feed["id"],"mark_seen":true}]});
    let saved = alice.put(PATH, &initial).await;
    assert_eq!(saved.status, StatusCode::OK, "{}", saved.json);
    assert!(saved.json["version"].is_string());
    assert_eq!(alice.put(PATH, &initial).await.json, saved.json);
    assert_eq!(bob.get(PATH).await.json, empty);
    assert_eq!(bob.put(PATH, &initial).await.status, StatusCode::NOT_FOUND);
    assert_eq!(bob.get(PATH).await.json, empty);
    assert_eq!(alice.put(PATH, &empty).await.status, StatusCode::CONFLICT);
    assert_eq!(alice.get(PATH).await.json, saved.json);
    let clear = json!({"rules":[],"version":saved.json["version"]});
    let cleared = alice.put(PATH, &clear).await;
    assert_eq!(cleared.status, StatusCode::OK);
    assert_eq!(cleared.json["rules"], json!([]));
    assert_ne!(cleared.json["version"], saved.json["version"]);
    assert_eq!(alice.put(PATH, &initial).await.status, StatusCode::CONFLICT);
    assert_eq!(alice.put(PATH, &clear).await.json, cleared.json);
}

#[tokio::test]
async fn a_rule_needs_a_condition_and_a_safe_action() {
    let server = TestServer::start().await;
    let alice = server.admin("alice").await;
    for rule in [
        json!({"mark_seen":true}),
        json!({"mark_seen":true,"phrase":"  "}),
        json!({"mark_seen":false,"author":"Taylor"}),
        json!({"mark_seen":false,"author":"Taylor","location":"feed"}),
        json!({"mark_seen":true,"phrase":"a".repeat(201)}),
        json!({"mark_seen":true,"phrase":"Tea","tag":"b".repeat(65)}),
        json!({"mark_seen":true,"phrase":"Tea","authro":"typo"}),
    ] {
        let result = alice.put(PATH, &json!({"rules":[rule]})).await;
        assert_eq!(
            result.status,
            StatusCode::BAD_REQUEST,
            "{rule} {}",
            result.json
        );
    }
    let too_many = vec![json!({"phrase":"x","mark_seen":true}); 33];
    assert_eq!(
        alice.put(PATH, &json!({"rules":too_many})).await.status,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(alice.get(PATH).await.json["rules"], json!([]));
}

#[tokio::test]
async fn new_arrivals_get_their_own_readers_rules_and_later_edits_stay_put() {
    let server = TestServer::start().await;
    let origin = Origin::start().await;
    let alice = server.admin("alice").await;
    let bob = server.member(&alice, "bob").await;
    let feed = |n, body: &str| {
        Route::feed(
            feed_xml("Coffee", "cup", n, body)
                .replace("<item>", "<item><author>Frédéric Lane</author>"),
        )
    };
    origin.set("/feed", feed(1, &long_body()));
    let (_, subscription) = subscribe(&alice, &origin.url("/feed")).await;
    subscribe(&bob, &origin.url("/feed")).await;
    let cursor = alice.get("/sync").await.json["cursor"].clone();
    let settings = json!({"rules":[
        {"subscription_id":subscription["id"],"location":"inbox","mark_seen":false,"tag":" Coffee "},
        {"phrase":"CUP TITLE 1","author":" FRÉDÉRIC ","mark_seen":true,"location":"archive","tag":"Beans"},
        {"phrase":"entry1","tag":"Coffee","mark_seen":false},
        {"phrase":"cup","author":"someone else","mark_seen":false,"tag":"wrong author"}
    ]});
    let saved = alice.put(PATH, &settings).await;
    assert_eq!(saved.status, StatusCode::OK, "{}", saved.json);
    assert_eq!(saved.json["rules"][0]["tag"], "Coffee");
    assert_eq!(
        alice.get(&format!("/sync?cursor={cursor}")).await.json["changes"],
        json!([])
    );
    origin.set("/feed", feed(3, &long_body()));
    server.advance(HOUR);
    server.settle().await;
    let docs = documents(&alice, "").await;
    assert_eq!(docs.len(), 3);
    let by_title = |title| docs.iter().find(|d| d["title"] == title).unwrap();
    let older = by_title("cup title 0");
    assert_eq!(older["location"], "feed");
    assert_eq!(older["tags"], json!([]));
    let muted = by_title("cup title 1");
    assert_eq!(muted["location"], "inbox");
    assert_eq!(muted["seen"], true);
    assert_eq!(muted["tags"], json!(["Coffee", "Beans"]));
    assert_eq!(by_title("cup title 2")["seen"], false);
    let others = documents(&bob, "").await;
    assert_eq!(others.len(), 3);
    assert!(
        others
            .iter()
            .all(|d| d["location"] == "feed" && d["seen"] == false && d["tags"] == json!([]))
    );
    let path = format!("/documents/{}", muted["id"].as_str().unwrap());
    alice
        .patch(
            &path,
            &json!({"at":12,"location":"later","tags":[],"seen":false}),
        )
        .await;
    origin.set("/feed", feed(3, &format!("<p>Edits</p>{}", long_body())));
    server.advance(HOUR);
    server.settle().await;
    let edited = alice.get(&path).await.json;
    assert_eq!(edited["location"], "later");
    assert_eq!(edited["tags"], json!([]));
    assert_eq!(edited["seen"], false);
}

#[tokio::test]
async fn a_rule_for_a_missing_subscription_cannot_become_a_global_rule() {
    let server = TestServer::start().await;
    let alice = server.admin("alice").await;
    let rules = json!({"rules":[{"subscription_id":Uuid::now_v7(),"mark_seen":true}]});
    assert_eq!(alice.put(PATH, &rules).await.status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn an_unfollowed_feed_rule_stays_inactive_and_does_not_block_other_rules() {
    let server = TestServer::start().await;
    let origin = Origin::start().await;
    let alice = server.admin("alice").await;
    origin.set(
        "/one",
        Route::feed(feed_xml("First", "cup", 1, &long_body())),
    );
    origin.set(
        "/two",
        Route::feed(feed_xml("Second", "bean", 1, &long_body())),
    );
    let (_, sub) = subscribe(&alice, &origin.url("/one")).await;
    let id = sub["id"].as_str().unwrap();
    let rule = json!({"subscription_id":id,"mark_seen":true});
    let saved = alice.put(PATH, &json!({"rules":[rule]})).await.json;
    assert!(
        alice
            .delete(&format!("/subscriptions/{id}"))
            .await
            .status
            .is_success()
    );
    let updated = json!({"version":saved["version"],"rules":[rule,{"phrase":"entry1","location":"archive","mark_seen":false,"tag":"morning"}]});
    assert_eq!(alice.put(PATH, &updated).await.status, StatusCode::OK);
    subscribe(&alice, &origin.url("/two")).await;
    let new = documents(&alice, "?location=archive").await;
    assert_eq!(new.len(), 1);
    assert_eq!(new[0]["seen"], false);
    assert_eq!(new[0]["tags"], json!(["morning"]));
    assert_eq!(new[0]["title"], "bean title 0");
}
