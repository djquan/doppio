use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use doppio_server::api::types::Location;
use doppio_server::now_ms;
use doppio_server::test_support::{
    Account, FeedDocument, TestServer, add_feed_document, add_saved_document, follow_feed,
};
use reqwest::StatusCode;
use serde_json::{Value, json};
use uuid::Uuid;

fn rev_key(change: &Value) -> String {
    let kind = change["type"].as_str().unwrap();
    let id = change["id"]
        .as_str()
        .or_else(|| change["document"]["id"].as_str())
        .or_else(|| change["highlight"]["id"].as_str())
        .or_else(|| change["subscription"]["id"].as_str())
        .unwrap();
    format!("{kind}:{id}")
}

#[tokio::test]
async fn a_bootstrap_returns_live_rows_without_tombstones_and_the_cursor_ends_at_the_head() {
    let server = TestServer::start().await;
    let alice = server.admin("alice").await;
    let feed = follow_feed(&server.store(), alice.id, "https://a.test/f", "F").await;
    let (kept, _) = add_feed_document(
        &server.store(),
        FeedDocument {
            user: alice.id,
            feed: &feed,
            guid: "1",
            title: "k",
            text: "t",
            sort_at: 1,
        },
    )
    .await;
    let (gone, _) = add_feed_document(
        &server.store(),
        FeedDocument {
            user: alice.id,
            feed: &feed,
            guid: "2",
            title: "g",
            text: "t",
            sort_at: 2,
        },
    )
    .await;
    alice.delete(&format!("/documents/{gone}")).await;

    let page = alice.get("/sync").await;
    assert_eq!(page.status, StatusCode::OK);
    let types: Vec<&str> = page.json["changes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["type"].as_str().unwrap())
        .collect();
    assert_eq!(types, ["subscription", "document"]);
    assert_eq!(page.json["changes"][1]["document"]["id"], kept.to_string());
    assert_eq!(page.json["has_more"], false);

    let cursor = page.json["cursor"].as_i64().unwrap();
    let after = alice.get(&format!("/sync?cursor={cursor}")).await;
    assert_eq!(after.json["changes"], json!([]));
    assert_eq!(after.json["cursor"], cursor);

    let tombstones = alice.get("/sync?cursor=1").await;
    assert!(
        tombstones.json["changes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c["type"] == "document_deleted")
    );
}

#[tokio::test]
async fn changes_come_oldest_first_and_cover_documents_highlights_and_subscriptions() {
    let server = TestServer::start().await;
    let alice = server.admin("alice").await;
    let feed = follow_feed(&server.store(), alice.id, "https://a.test/f", "F").await;
    let (doc, _) = add_saved_document(
        &server.store(),
        alice.id,
        "S",
        "some saved text",
        Location::Inbox,
    )
    .await;
    let hid = Uuid::now_v7();
    alice
        .put(
            &format!("/highlights/{hid}"),
            &json!({"document_id": doc, "quote": "saved", "at": now_ms() - 5}),
        )
        .await;
    alice
        .patch(
            &format!("/subscriptions/{}", feed.subscription_id),
            &json!({"folder": "x"}),
        )
        .await;

    let page = alice.get("/sync").await;
    let types: Vec<&str> = page.json["changes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["type"].as_str().unwrap())
        .collect();
    assert_eq!(
        types,
        ["document", "highlight", "subscription"],
        "each row once, at its latest revision"
    );

    let mut cursor = 0;
    for (index, expected) in page.json["changes"].as_array().unwrap().iter().enumerate() {
        let one = alice
            .get(&format!("/sync?cursor={cursor}&limit=1"))
            .await
            .json;
        assert_eq!(one["changes"], json!([expected]));
        assert_eq!(one["has_more"], index + 1 < types.len());
        cursor = one["cursor"].as_i64().unwrap();
    }
    assert_eq!(page.json["rev"], cursor);
}

#[tokio::test]
async fn paging_with_a_tiny_limit_returns_every_change_exactly_once() {
    let server = TestServer::start().await;
    let alice = server.admin("alice").await;
    let feed = follow_feed(&server.store(), alice.id, "https://a.test/f", "F").await;
    for n in 0..12 {
        add_feed_document(
            &server.store(),
            FeedDocument {
                user: alice.id,
                feed: &feed,
                guid: &format!("g{n}"),
                title: "p",
                text: "t",
                sort_at: n,
            },
        )
        .await;
    }
    let mut seen = Vec::new();
    let mut cursor = 0;
    loop {
        let page = alice.get(&format!("/sync?cursor={cursor}&limit=5")).await;
        seen.extend(page.json["changes"].as_array().unwrap().iter().map(rev_key));
        cursor = page.json["cursor"].as_i64().unwrap();
        if !page.json["has_more"].as_bool().unwrap() {
            break;
        }
    }
    assert_eq!(seen.len(), 13);
    let mut unique = seen.clone();
    unique.sort();
    unique.dedup();
    assert_eq!(unique.len(), 13);
}

#[tokio::test]
async fn later_pages_of_a_bootstrap_leave_out_only_what_was_gone_before_it_began() {
    let server = TestServer::start().await;
    let alice = server.admin("alice").await;
    let mut ids = Vec::new();
    for n in 0..8 {
        let title = format!("n{n}");
        let (id, _) =
            add_saved_document(&server.store(), alice.id, &title, "t", Location::Inbox).await;
        ids.push(id);
    }
    for id in &ids[..4] {
        alice.delete(&format!("/documents/{id}")).await;
    }

    let first = alice.get("/sync?limit=2").await.json;
    assert_eq!(
        rev_key(&first["changes"][0]),
        format!("document:{}", ids[4])
    );
    let began = first["rev"].as_i64().unwrap();
    alice.delete(&format!("/documents/{}", ids[4])).await;

    let mut cursor = first["cursor"].as_i64().unwrap();
    let mut rest = Vec::new();
    loop {
        let path = format!("/sync?limit=2&cursor={cursor}&bootstrap_rev={began}");
        let page = alice.get(&path).await.json;
        rest.extend(page["changes"].as_array().unwrap().iter().map(rev_key));
        cursor = page["cursor"].as_i64().unwrap();
        if page["has_more"] == false {
            break;
        }
    }
    let expected = [
        format!("document:{}", ids[6]),
        format!("document:{}", ids[7]),
        format!("document_deleted:{}", ids[4]),
    ];
    assert_eq!(rest, expected);
}

async fn drain(alice: &Account, cursor: &mut i64, seen: &mut HashMap<String, i64>) {
    loop {
        let page = alice.get(&format!("/sync?cursor={cursor}&limit=7")).await;
        assert_eq!(page.status, StatusCode::OK);
        for change in page.json["changes"].as_array().unwrap() {
            if change["type"] == "document" {
                let id = change["document"]["id"].as_str().unwrap().to_owned();
                *seen.entry(id).or_default() += 1;
            }
        }
        *cursor = page.json["cursor"].as_i64().unwrap();
        if !page.json["has_more"].as_bool().unwrap() {
            return;
        }
    }
}

#[tokio::test]
async fn paging_while_a_writer_runs_never_skips_a_row() {
    let server = TestServer::start().await;
    let alice = server.admin("alice").await;
    let feed = follow_feed(&server.store(), alice.id, "https://a.test/f", "F").await;
    let total = 150;
    let writing = Arc::new(AtomicBool::new(true));

    let store = server.store();
    let user = alice.id;
    let flag = Arc::clone(&writing);
    let writer = tokio::spawn(async move {
        let mut made = Vec::new();
        for n in 0..total {
            let (id, _) = add_feed_document(
                &store,
                FeedDocument {
                    user,
                    feed: &feed,
                    guid: &format!("g{n}"),
                    title: "p",
                    text: "t",
                    sort_at: n,
                },
            )
            .await;
            made.push(id);
        }
        flag.store(false, Ordering::SeqCst);
        made
    });

    let mut cursor = 0;
    let mut seen = HashMap::new();
    while writing.load(Ordering::SeqCst) {
        drain(&alice, &mut cursor, &mut seen).await;
    }
    drain(&alice, &mut cursor, &mut seen).await;

    let made = writer.await.unwrap();
    for id in made {
        assert!(
            seen.contains_key(&id.to_string()),
            "{id} never reached the client"
        );
    }
    assert_eq!(seen.len(), usize::try_from(total).unwrap());
}

#[tokio::test]
async fn a_cursor_ahead_of_the_server_is_a_410() {
    let server = TestServer::start().await;
    let alice = server.admin("alice").await;
    let head = alice.get("/sync").await.json["cursor"].as_i64().unwrap();
    assert_eq!(
        alice.get(&format!("/sync?cursor={head}")).await.status,
        StatusCode::OK
    );
    let ahead = alice.get(&format!("/sync?cursor={}", head + 1)).await;
    assert_eq!(ahead.status, StatusCode::GONE);
    assert_eq!(ahead.error_code(), "cursor_gone");
    assert_eq!(
        alice.get("/sync?cursor=-1").await.status,
        StatusCode::BAD_REQUEST
    );
}

#[tokio::test]
async fn a_device_that_saw_more_than_a_restored_backup_holds_is_told_to_start_over() {
    let mut server = TestServer::start().await;
    let alice = server.admin("alice").await;
    let save = async |server: &TestServer, count: usize| {
        for n in 0..count {
            add_saved_document(
                &server.store(),
                alice.id,
                &format!("page {n}"),
                "text",
                Location::Inbox,
            )
            .await;
        }
    };
    let sync = async |server: &TestServer, cursor: i64| {
        let reply = server
            .raw(reqwest::Method::GET, &format!("/sync?cursor={cursor}"))
            .bearer_auth(&alice.token)
            .send()
            .await
            .unwrap();
        let status = reply.status();
        (status, reply.json::<Value>().await.unwrap())
    };
    save(&server, 2).await;
    let old_phone = sync(&server, 0).await.1["cursor"].as_i64().unwrap();

    let database = server.stop().await;
    let backup = database.with_extension("backup");
    std::fs::copy(&database, &backup).unwrap();
    server.restart().await;
    let (status, page) = sync(&server, old_phone).await;
    assert_eq!(status, StatusCode::OK, "a plain restart costs nothing");
    assert_eq!(page["changes"], json!([]));

    save(&server, 3).await;
    let phone = sync(&server, old_phone).await.1["cursor"].as_i64().unwrap();
    server.stop().await;
    std::fs::copy(&backup, &database).unwrap();
    server.restart().await;
    save(&server, 7).await;

    let (status, body) = sync(&server, phone).await;
    assert_eq!(status, StatusCode::GONE, "{body}");
    let (status, page) = sync(&server, old_phone).await;
    assert_eq!(status, StatusCode::OK, "this one saw nothing that was lost");
    assert_eq!(page["changes"].as_array().unwrap().len(), 7);
    let (_, page) = sync(&server, 0).await;
    assert_eq!(page["changes"].as_array().unwrap().len(), 9);
}

#[tokio::test]
async fn revisions_belong_to_each_user_so_one_users_cursor_means_nothing_to_another() {
    let server = TestServer::start().await;
    let alice = server.admin("alice").await;
    let bob = server.member(&alice, "bob").await;
    let feed = follow_feed(&server.store(), alice.id, "https://a.test/f", "F").await;
    for n in 0..5 {
        add_feed_document(
            &server.store(),
            FeedDocument {
                user: alice.id,
                feed: &feed,
                guid: &format!("g{n}"),
                title: "p",
                text: "t",
                sort_at: n,
            },
        )
        .await;
    }
    let head = alice.get("/sync").await.json["cursor"].as_i64().unwrap();
    assert!(head >= 6);
    assert_eq!(
        bob.get(&format!("/sync?cursor={head}")).await.status,
        StatusCode::GONE
    );
    assert_eq!(bob.get("/sync").await.json["changes"], json!([]));
}

#[tokio::test]
async fn a_rolled_back_write_leaves_no_gap_that_hides_a_later_row() {
    let server = TestServer::start().await;
    let alice = server.admin("alice").await;
    let store = server.store();
    let user = alice.id;
    let feed = follow_feed(&store, user, "https://a.test/f", "F").await;
    let before = alice.get("/sync").await.json["cursor"].as_i64().unwrap();

    let failed = store
        .write(move |tx| {
            let _taken = tx.bump(&user.to_string())?;
            let _also = tx.bump(&user.to_string())?;
            Err::<(), _>(doppio_server::error::Error::internal(
                "the write failed after taking revisions",
            ))
        })
        .await;
    assert!(failed.is_err());

    let (id, _) = add_feed_document(
        &store,
        FeedDocument {
            user,
            feed: &feed,
            guid: "g",
            title: "p",
            text: "t",
            sort_at: 1,
        },
    )
    .await;
    let page = alice.get(&format!("/sync?cursor={before}")).await;
    let changes = page.json["changes"].as_array().unwrap();
    assert_eq!(changes.len(), 1);
    assert_eq!(changes[0]["document"]["id"], id.to_string());
    assert_eq!(
        page.json["cursor"],
        before + 1,
        "the revision counter did not move for the failed write"
    );
}

#[tokio::test]
async fn the_database_refuses_a_synced_row_written_without_the_users_current_revision() {
    let server = TestServer::start().await;
    let alice = server.admin("alice").await;
    let feed = follow_feed(&server.store(), alice.id, "https://a.test/f", "F").await;
    let (id, _) = add_feed_document(
        &server.store(),
        FeedDocument {
            user: alice.id,
            feed: &feed,
            guid: "g",
            title: "p",
            text: "t",
            sort_at: 1,
        },
    )
    .await;

    let conn = rusqlite::Connection::open(server.dir.join("doppio.db")).unwrap();
    let skipped = conn.execute(
        "UPDATE documents SET seen = 1 WHERE id = ?1",
        [id.to_string()],
    );
    assert!(
        skipped.is_err(),
        "an update that keeps the old rev must abort"
    );
    let stale = conn.execute(
        "UPDATE documents SET seen = 1, rev = 1 WHERE id = ?1",
        [id.to_string()],
    );
    assert!(
        stale.is_err(),
        "an update with a rev that is not the user's current one must abort"
    );
}
