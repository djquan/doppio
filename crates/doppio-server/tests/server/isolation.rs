use std::collections::BTreeSet;

use doppio_server::api::types::Location;
use doppio_server::now_ms;
use doppio_server::test_support::{
    Account, FeedDocument, Reply, TestServer, add_feed_document, add_saved_document, follow_feed,
};
use reqwest::{Method, StatusCode};
use serde_json::{Value, json};
use uuid::Uuid;

struct Fixture {
    feed_doc: Uuid,
    pdf_doc: Uuid,
    highlight: Uuid,
    subscription: Uuid,
    token: Uuid,
    bobs_doc: Uuid,
}

type Probe = fn(&Fixture) -> (Method, String, Option<Value>);

enum Kind {
    /// Needs no account, or touches nothing that belongs to anyone.
    Open,
    /// Returns only the caller's rows. `leaks_nothing_to_a_second_user` reads each one.
    Collection,
    /// Takes the id of a row. A second user must get a 404 for another user's.
    Id(Probe),
}

use Kind::{Collection, Id, Open};

fn table() -> Vec<(&'static str, &'static str, Kind)> {
    vec![
        ("GET", "/api/v1/status", Open),
        ("POST", "/api/v1/setup", Open),
        ("POST", "/api/v1/session", Open),
        ("DELETE", "/api/v1/session", Open),
        ("GET", "/api/v1/me", Collection),
        ("PUT", "/api/v1/me/password", Open),
        ("POST", "/api/v1/invites", Open),
        ("POST", "/api/v1/invites/accept", Open),
        ("GET", "/api/v1/tokens", Collection),
        ("POST", "/api/v1/tokens", Open),
        (
            "DELETE",
            "/api/v1/tokens/{id}",
            Id(|f| (Method::DELETE, format!("/tokens/{}", f.token), None)),
        ),
        ("GET", "/api/v1/sync", Collection),
        ("GET", "/api/v1/documents", Collection),
        ("POST", "/api/v1/documents/seen", Collection),
        (
            "GET",
            "/api/v1/documents/{id}",
            Id(|f| (Method::GET, format!("/documents/{}", f.feed_doc), None)),
        ),
        (
            "PUT",
            "/api/v1/documents/{id}",
            Id(|f| {
                (
                    Method::PUT,
                    format!("/documents/{}", f.feed_doc),
                    Some(json!({"url": "https://example.test/x", "at": 1})),
                )
            }),
        ),
        (
            "PATCH",
            "/api/v1/documents/{id}",
            Id(|f| {
                (
                    Method::PATCH,
                    format!("/documents/{}", f.feed_doc),
                    Some(json!({"seen": true, "location": "archive", "at": 1})),
                )
            }),
        ),
        (
            "DELETE",
            "/api/v1/documents/{id}",
            Id(|f| (Method::DELETE, format!("/documents/{}", f.feed_doc), None)),
        ),
        (
            "GET",
            "/api/v1/documents/{id}/content",
            Id(|f| {
                (
                    Method::GET,
                    format!("/documents/{}/content", f.feed_doc),
                    None,
                )
            }),
        ),
        (
            "POST",
            "/api/v1/documents/{id}/refetch",
            Id(|f| {
                (
                    Method::POST,
                    format!("/documents/{}/refetch", f.feed_doc),
                    None,
                )
            }),
        ),
        (
            "PUT",
            "/api/v1/documents/{id}/file",
            Id(|f| {
                (
                    Method::PUT,
                    format!("/documents/{}/file?at=1", f.pdf_doc),
                    None,
                )
            }),
        ),
        (
            "GET",
            "/api/v1/documents/{id}/file",
            Id(|f| (Method::GET, format!("/documents/{}/file", f.pdf_doc), None)),
        ),
        (
            "GET",
            "/api/v1/documents/{id}/pages",
            Id(|f| (Method::GET, format!("/documents/{}/pages", f.pdf_doc), None)),
        ),
        ("GET", "/api/v1/highlights", Collection),
        (
            "PUT",
            "/api/v1/highlights/{id}",
            Id(|f| {
                (
                    Method::PUT,
                    format!("/highlights/{}", f.highlight),
                    Some(json!({"document_id": f.bobs_doc, "quote": "taken", "at": 1})),
                )
            }),
        ),
        (
            "PATCH",
            "/api/v1/highlights/{id}",
            Id(|f| {
                (
                    Method::PATCH,
                    format!("/highlights/{}", f.highlight),
                    Some(json!({"note": "defaced", "color": "pink", "at": 1})),
                )
            }),
        ),
        (
            "DELETE",
            "/api/v1/highlights/{id}",
            Id(|f| (Method::DELETE, format!("/highlights/{}", f.highlight), None)),
        ),
        ("GET", "/api/v1/kindle/books", Collection),
        ("PUT", "/api/v1/kindle/books/{asin}", Collection),
        (
            "PUT",
            "/api/v1/books/{id}",
            Id(|f| {
                (
                    Method::PUT,
                    format!("/books/{}", f.feed_doc),
                    Some(json!({"title": "mine now", "at": 1})),
                )
            }),
        ),
        ("POST", "/api/v1/subscriptions/discover", Open),
        ("GET", "/api/v1/subscriptions", Collection),
        ("GET", "/api/v1/feed-rules", Collection),
        (
            "PUT",
            "/api/v1/feed-rules",
            Id(|f| {
                (
                    Method::PUT,
                    "/feed-rules".into(),
                    Some(json!({"rules":[{"subscription_id":f.subscription,"mark_seen":true}]})),
                )
            }),
        ),
        (
            "PUT",
            "/api/v1/subscriptions/{id}",
            Id(|f| {
                (
                    Method::PUT,
                    format!("/subscriptions/{}", f.subscription),
                    Some(json!({"feed_url": "https://example.test/f"})),
                )
            }),
        ),
        (
            "PATCH",
            "/api/v1/subscriptions/{id}",
            Id(|f| {
                (
                    Method::PATCH,
                    format!("/subscriptions/{}", f.subscription),
                    Some(json!({"title": "defaced", "folder": "x"})),
                )
            }),
        ),
        (
            "DELETE",
            "/api/v1/subscriptions/{id}",
            Id(|f| {
                (
                    Method::DELETE,
                    format!("/subscriptions/{}", f.subscription),
                    None,
                )
            }),
        ),
        (
            "POST",
            "/api/v1/subscriptions/{id}/refresh",
            Id(|f| {
                (
                    Method::POST,
                    format!("/subscriptions/{}/refresh", f.subscription),
                    None,
                )
            }),
        ),
        ("GET", "/api/v1/mailbox", Collection),
        ("PUT", "/api/v1/mailbox", Collection),
        ("DELETE", "/api/v1/mailbox", Collection),
        ("POST", "/api/v1/mailbox/check", Collection),
        ("POST", "/api/v1/mailbox/unmute", Collection),
        ("GET", "/api/v1/opml", Collection),
        ("POST", "/api/v1/opml", Open),
        ("GET", "/api/v1/search", Collection),
        ("GET", "/api/v1/images/{signature}/{url}", Open),
    ]
}

#[test]
fn every_route_has_an_entry_in_the_isolation_table() {
    let doc: Value = serde_json::from_str(&doppio_server::api::openapi_json()).unwrap();
    let mut routes = BTreeSet::new();
    for (path, item) in doc["paths"].as_object().unwrap() {
        for method in item.as_object().unwrap().keys() {
            routes.insert(format!("{} {path}", method.to_uppercase()));
        }
    }
    let listed: BTreeSet<String> = table().iter().map(|(m, p, _)| format!("{m} {p}")).collect();
    let missing: Vec<_> = routes.difference(&listed).collect();
    let stale: Vec<_> = listed.difference(&routes).collect();
    assert!(
        missing.is_empty() && stale.is_empty(),
        "add each new route to the isolation table in tests/server/isolation.rs.\nmissing: {missing:?}\nno longer routes: {stale:?}"
    );
    for (method, path, kind) in table() {
        if path.contains("{id}") {
            assert!(
                matches!(kind, Id(_)),
                "{method} {path} takes an id, so it needs a probe"
            );
        }
    }
}

async fn attempt(who: &Account, verb: Method, url: &str, body: Option<&Value>) -> Reply {
    let mut request = who.request(verb, url);
    if let Some(body) = body {
        request = request.json(body);
    }
    who.send(request).await
}

async fn setup() -> (TestServer, Account, Account, Fixture) {
    let server = TestServer::start().await;
    let alice = server.admin("alice").await;
    let bob = server.member(&alice, "bob").await;
    let feed = follow_feed(
        &server.store(),
        alice.id,
        "https://a.test/f",
        "Alice's feed",
    )
    .await;
    let (feed_doc, _) = add_feed_document(
        &server.store(),
        FeedDocument {
            user: alice.id,
            feed: &feed,
            guid: "g",
            title: "Alice only",
            text: "alice private text",
            sort_at: 5,
        },
    )
    .await;
    let (saved, _) = add_saved_document(
        &server.store(),
        alice.id,
        "Alice saved",
        "more private text",
        Location::Inbox,
    )
    .await;
    let highlight = Uuid::now_v7();
    let made = alice
        .put(
            &format!("/highlights/{highlight}"),
            &json!({"document_id": saved, "quote": "private text", "at": now_ms() - 10}),
        )
        .await;
    assert_eq!(made.status, StatusCode::CREATED);
    let book = alice
        .put(
            "/kindle/books/B0ALICE",
            &json!({"title": "Alice only", "at": 1, "marker": "private text", "highlights": []}),
        )
        .await;
    assert_eq!(book.status, StatusCode::OK);
    let token = alice.post("/tokens", &json!({"name": "alice's"})).await;
    let (bobs_doc, _) = add_saved_document(
        &server.store(),
        bob.id,
        "Bob saved",
        "bob text",
        Location::Inbox,
    )
    .await;
    let sent = alice
        .send(
            alice
                .request(
                    Method::PUT,
                    &format!("/documents/{}/file?at=1", Uuid::now_v7()),
                )
                .body(crate::fixtures::pdf("alice private file", "")),
        )
        .await;
    assert_eq!(sent.status, StatusCode::CREATED);
    let fixture = Fixture {
        feed_doc,
        pdf_doc: sent.json["id"].as_str().unwrap().parse().unwrap(),
        highlight,
        subscription: feed.subscription_id,
        token: token.json["id"].as_str().unwrap().parse().unwrap(),
        bobs_doc,
    };
    (server, alice, bob, fixture)
}

#[tokio::test]
async fn a_second_user_cannot_read_or_write_the_first_users_rows_on_any_endpoint_that_takes_an_id()
{
    let (_server, alice, bob, fixture) = setup().await;
    let before = alice.get("/sync").await.json;

    for (method, path, kind) in table() {
        let Id(probe) = kind else { continue };
        let (verb, url, body) = probe(&fixture);
        let theirs = attempt(&bob, verb.clone(), &url, body.as_ref()).await;
        assert_eq!(
            theirs.status,
            StatusCode::NOT_FOUND,
            "{method} {path} answered {} for another user's id",
            theirs.status
        );

        if verb == Method::PUT {
            continue;
        }
        let nowhere = url
            .replace(&fixture.feed_doc.to_string(), &Uuid::now_v7().to_string())
            .replace(&fixture.pdf_doc.to_string(), &Uuid::now_v7().to_string())
            .replace(&fixture.highlight.to_string(), &Uuid::now_v7().to_string())
            .replace(
                &fixture.subscription.to_string(),
                &Uuid::now_v7().to_string(),
            )
            .replace(&fixture.token.to_string(), &Uuid::now_v7().to_string());
        let nothing = attempt(&bob, verb, &nowhere, body.as_ref()).await;
        assert_eq!(
            theirs.json, nothing.json,
            "{method} {path} tells another user's id from one that does not exist"
        );
    }

    let after = alice.get("/sync").await.json;
    assert_eq!(
        before, after,
        "nothing the second user tried changed the first user's data"
    );
    assert_eq!(
        alice
            .get(&format!("/documents/{}", fixture.feed_doc))
            .await
            .status,
        StatusCode::OK
    );
    assert_eq!(alice.get("/tokens").await.json.as_array().unwrap().len(), 2);
}

#[tokio::test]
async fn the_first_user_can_still_use_every_id_route_the_second_was_refused() {
    let (_server, alice, _bob, fixture) = setup().await;
    for (method, path, kind) in table() {
        let Id(probe) = kind else { continue };
        if method == "DELETE"
            || path.ends_with("/refetch")
            || path.ends_with("/refresh")
            || method == "PUT"
        {
            continue;
        }
        let (verb, url, body) = probe(&fixture);
        let mut request = alice.request(verb, &url);
        if let Some(body) = body {
            request = request.json(&body);
        }
        let reply = alice.send(request).await;
        assert!(
            reply.status.is_success(),
            "{method} {path} should work for the owner, got {}",
            reply.status
        );
    }
}

#[tokio::test]
async fn a_second_user_sees_none_of_the_first_users_rows_in_any_collection() {
    let (_server, alice, bob, fixture) = setup().await;
    let rules = json!({"rules":[{"subscription_id":fixture.subscription,"phrase":"Alice only","mark_seen":true}]});
    assert_eq!(
        alice.put("/feed-rules", &rules).await.status,
        StatusCode::OK
    );
    let alices: Vec<String> = [
        fixture.feed_doc.to_string(),
        fixture.pdf_doc.to_string(),
        fixture.highlight.to_string(),
        fixture.subscription.to_string(),
        fixture.token.to_string(),
    ]
    .into();
    let mut bodies = Vec::new();
    for path in [
        "/documents",
        "/highlights",
        "/subscriptions",
        "/feed-rules",
        "/tokens",
        "/kindle/books",
        "/sync",
        "/search?q=private",
        "/search?q=alice",
    ] {
        bodies.push((path, bob.get(path).await.json.to_string()));
    }
    for (path, body) in &bodies {
        for id in &alices {
            assert!(!body.contains(id), "{path} leaked {id}");
        }
        assert!(
            !body.to_lowercase().contains("alice only") && !body.contains("private text"),
            "{path} leaked text: {body}"
        );
    }
    let sync = bob.get("/sync").await.json;
    let ids: Vec<String> = sync["changes"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|c| c["document"]["id"].as_str().map(str::to_owned))
        .collect();
    assert_eq!(ids, [fixture.bobs_doc.to_string()]);
}

#[tokio::test]
async fn marking_another_users_documents_seen_changes_nothing_for_them() {
    let (_server, alice, bob, fixture) = setup().await;
    let reply = bob
        .post(
            "/documents/seen",
            &json!({"ids": [fixture.feed_doc], "at": now_ms() - 1}),
        )
        .await;
    assert_eq!(reply.status, StatusCode::NO_CONTENT);
    let doc = alice.get(&format!("/documents/{}", fixture.feed_doc)).await;
    assert_eq!(doc.json["seen"], false);
}

#[tokio::test]
async fn a_second_user_cannot_use_the_first_users_session_or_token_by_guessing_a_neighbor() {
    let (_server, alice, bob, _fixture) = setup().await;
    assert_eq!(alice.get("/me").await.json["username"], "alice");
    assert_eq!(bob.get("/me").await.json["username"], "bob");
    let swapped = reqwest::Client::new()
        .get(_server.api("/me"))
        .bearer_auth(format!("{}x", alice.token))
        .send()
        .await
        .unwrap();
    assert_eq!(swapped.status(), StatusCode::UNAUTHORIZED);
}
