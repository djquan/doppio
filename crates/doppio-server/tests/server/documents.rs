use doppio_server::api::types::Location;
use doppio_server::now_ms;
use doppio_server::test_support::{
    Account, FeedDocument, TestServer, add_feed_document, add_saved_document, follow_feed,
};
use reqwest::{Method, StatusCode};
use serde_json::{Value, json};
use uuid::Uuid;

struct World {
    server: TestServer,
    alice: Account,
}

async fn world() -> World {
    let server = TestServer::start().await;
    let alice = server.admin("alice").await;
    World { server, alice }
}

async fn seed_feed_docs(w: &World, count: i64, same_time: bool) -> Vec<Uuid> {
    let feed = follow_feed(
        &w.server.store(),
        w.alice.id,
        "https://example.test/feed",
        "Example",
    )
    .await;
    let mut ids = Vec::new();
    for n in 0..count {
        let (id, _) = add_feed_document(
            &w.server.store(),
            FeedDocument {
                user: w.alice.id,
                feed: &feed,
                guid: &format!("guid-{n}"),
                title: &format!("Post {n}"),
                text: "the quick brown fox",
                sort_at: if same_time { 1_000 } else { 1_000 + n },
            },
        )
        .await;
        ids.push(id);
    }
    ids
}

fn ids(page: &Value) -> Vec<String> {
    page["documents"]
        .as_array()
        .expect("documents")
        .iter()
        .map(|d| d["id"].as_str().expect("id").to_owned())
        .collect()
}

#[tokio::test]
async fn the_list_is_newest_first_and_pages_return_every_document_once() {
    let w = world().await;
    let made = seed_feed_docs(&w, 7, false).await;
    let mut seen = Vec::new();
    let mut next: Option<String> = None;
    loop {
        let path = match &next {
            Some(cursor) => format!("/documents?limit=3&before={cursor}"),
            None => "/documents?limit=3".to_owned(),
        };
        let page = w.alice.get(&path).await;
        assert_eq!(page.status, StatusCode::OK);
        seen.extend(ids(&page.json));
        next = page.json["next"].as_str().map(str::to_owned);
        if next.is_none() {
            break;
        }
    }
    let expected: Vec<String> = made.iter().rev().map(Uuid::to_string).collect();
    assert_eq!(seen, expected);
}

#[tokio::test]
async fn documents_with_the_same_time_still_page_without_loss_or_repeats() {
    let w = world().await;
    let made = seed_feed_docs(&w, 5, true).await;
    let mut seen = Vec::new();
    let mut next: Option<String> = None;
    loop {
        let path = match &next {
            Some(cursor) => format!("/documents?limit=2&before={cursor}"),
            None => "/documents?limit=2".to_owned(),
        };
        let page = w.alice.get(&path).await;
        seen.extend(ids(&page.json));
        next = page.json["next"].as_str().map(str::to_owned);
        if next.is_none() {
            break;
        }
    }
    let mut want: Vec<String> = made.iter().map(Uuid::to_string).collect();
    want.sort();
    want.reverse();
    assert_eq!(seen, want);
}

#[tokio::test]
async fn a_cursor_the_server_did_not_make_is_a_400() {
    let w = world().await;
    let reply = w.alice.get("/documents?before=garbage").await;
    assert_eq!(reply.status, StatusCode::BAD_REQUEST);
    assert_eq!(reply.error_code(), "invalid");
    assert_eq!(
        w.alice.get("/documents?location=nowhere").await.status,
        StatusCode::BAD_REQUEST
    );
}

#[tokio::test]
async fn the_list_filters_by_location_subscription_tag_seen_and_source() {
    let w = world().await;
    let feed_ids = seed_feed_docs(&w, 3, false).await;
    let (saved, _) = add_saved_document(
        &w.server.store(),
        w.alice.id,
        "Saved",
        "some text here",
        Location::Inbox,
    )
    .await;
    let patch = |id: Uuid, body: Value| {
        let alice = w.alice.clone();
        async move { alice.patch(&format!("/documents/{id}"), &body).await }
    };
    patch(
        feed_ids[0],
        json!({"seen": true, "tags": ["rust"], "at": now_ms()}),
    )
    .await;

    let list = |query: &str| {
        let path = format!("/documents?{query}");
        let alice = w.alice.clone();
        async move { ids(&alice.get(&path).await.json) }
    };
    assert_eq!(list("location=inbox").await, [saved.to_string()]);
    assert_eq!(list("location=feed").await.len(), 3);
    assert_eq!(list("tag=rust").await, [feed_ids[0].to_string()]);
    assert_eq!(list("seen=true").await, [feed_ids[0].to_string()]);
    assert_eq!(list("seen=false").await.len(), 3);
    assert_eq!(list("source=saved").await, [saved.to_string()]);
    let subscription = w.alice.get("/subscriptions").await.json[0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(
        list(&format!("subscription_id={subscription}")).await.len(),
        3
    );
    assert_eq!(
        list(&format!("subscription_id={}", Uuid::now_v7()))
            .await
            .len(),
        0
    );
}

#[tokio::test]
async fn patching_a_document_changes_only_the_fields_sent_and_returns_it() {
    let w = world().await;
    let id = seed_feed_docs(&w, 1, false).await[0];
    let at = now_ms();
    let reply = w
        .alice
        .patch(
            &format!("/documents/{id}"),
            &json!({"location": "later", "progress": 0.4, "tags": [" b ", "a", "b", ""], "at": at}),
        )
        .await;
    assert_eq!(reply.status, StatusCode::OK);
    assert_eq!(reply.json["location"], "later");
    assert_eq!(reply.json["progress"], 0.4);
    assert_eq!(reply.json["tags"], json!(["b", "a"]));
    assert_eq!(reply.json["seen"], false, "an absent field stays");
}

#[tokio::test]
async fn a_patch_with_bad_values_is_a_400() {
    let w = world().await;
    let id = seed_feed_docs(&w, 1, false).await[0];
    let path = format!("/documents/{id}");
    assert_eq!(
        w.alice
            .patch(&path, &json!({"progress": 1.5, "at": 1}))
            .await
            .status,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        w.alice
            .patch(&path, &json!({"progress": -0.1, "at": 1}))
            .await
            .status,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        w.alice
            .patch(&path, &json!({"location": "mars", "at": 1}))
            .await
            .status,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        w.alice.patch(&path, &json!({"seen": true})).await.status,
        StatusCode::BAD_REQUEST,
        "at is required"
    );
    let long = "x".repeat(65);
    assert_eq!(
        w.alice
            .patch(&path, &json!({"tags": [long], "at": 1}))
            .await
            .status,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        w.alice
            .patch("/documents/not-a-uuid", &json!({"at": 1}))
            .await
            .status,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn an_older_at_loses_for_that_field_but_wins_for_a_field_nobody_touched_later() {
    let w = world().await;
    let id = seed_feed_docs(&w, 1, false).await[0];
    let path = format!("/documents/{id}");
    let t = now_ms() - 10_000;

    w.alice
        .patch(&path, &json!({"location": "archive", "at": t + 2000}))
        .await;
    let stale = w
        .alice
        .patch(
            &path,
            &json!({"location": "later", "seen": true, "at": t + 1000}),
        )
        .await;
    assert_eq!(
        stale.json["location"], "archive",
        "the later write to location wins"
    );
    assert_eq!(
        stale.json["seen"], true,
        "nobody wrote seen later, so this older write lands"
    );

    let fresh = w
        .alice
        .patch(&path, &json!({"location": "inbox", "at": t + 3000}))
        .await;
    assert_eq!(fresh.json["location"], "inbox");
}

#[tokio::test]
async fn tags_progress_and_seen_each_keep_their_own_clock() {
    let w = world().await;
    let id = seed_feed_docs(&w, 1, false).await[0];
    let path = format!("/documents/{id}");
    let t = now_ms() - 10_000;
    w.alice
        .patch(&path, &json!({"tags": ["new"], "at": t + 500}))
        .await;
    w.alice
        .patch(&path, &json!({"progress": 0.9, "at": t + 300}))
        .await;
    let doc = w
        .alice
        .patch(
            &path,
            &json!({"tags": ["old"], "progress": 0.2, "at": t + 200}),
        )
        .await;
    assert_eq!(doc.json["tags"], json!(["new"]));
    assert_eq!(doc.json["progress"], 0.9);
}

#[tokio::test]
async fn an_at_in_the_future_is_clamped_to_now_so_it_cannot_win_forever() {
    let w = world().await;
    let id = seed_feed_docs(&w, 1, false).await[0];
    let path = format!("/documents/{id}");
    let far_future = now_ms() + 365 * 24 * 3600 * 1000;
    assert_eq!(
        w.alice
            .patch(&path, &json!({"seen": true, "at": far_future}))
            .await
            .json["seen"],
        true
    );
    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    let later = w
        .alice
        .patch(&path, &json!({"seen": false, "at": now_ms()}))
        .await;
    assert_eq!(
        later.json["seen"], false,
        "an honest later write beats a clamped future one"
    );
}

async fn changes_after(alice: &Account, cursor: i64) -> Value {
    alice.get(&format!("/sync?cursor={cursor}")).await.json
}

#[tokio::test]
async fn retrying_a_fast_phone_cannot_move_the_reader_back_after_a_laptop_reset() {
    let w = world().await;
    let id = seed_feed_docs(&w, 1, false).await[0];
    let path = format!("/documents/{id}");
    let doc = w.alice.get(&path).await.json;
    let position = json!({"content_id": doc["content_id"], "offset": 8});
    let phone = json!({"progress": 0.8, "reading_position": position, "location": "archive",
        "seen": true, "tags": ["train"], "at": now_ms() + 86_400_000});
    let saved = w.alice.patch(&path, &phone).await.json;
    assert_eq!(saved["progress"], 0.8);
    assert!(saved["progress_at"].as_i64().unwrap() <= now_ms());
    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    let reset = json!({"progress": 0.0, "location": "later", "seen": false, "tags": ["desk"], "at": now_ms()});
    let latest = w.alice.patch(&path, &reset).await.json;
    assert_eq!(latest["location"], "later");
    assert_eq!(latest["progress"], 0.0);
    let cursor = changes_after(&w.alice, 0).await["cursor"].as_i64().unwrap();
    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    assert_eq!(w.alice.patch(&path, &phone).await.json, latest);
    assert_eq!(changes_after(&w.alice, cursor).await["changes"], json!([]));
}

#[tokio::test]
async fn replaying_a_fast_bulk_mark_cannot_hide_an_article_later_marked_unseen() {
    let w = world().await;
    let ids = seed_feed_docs(&w, 2, false).await;
    let body = json!({"ids": ids, "at": now_ms() + 86_400_000});
    let path = format!("/documents/{}", ids[0]);
    assert_eq!(
        w.alice.post("/documents/seen", &body).await.status,
        StatusCode::NO_CONTENT
    );
    assert_eq!(w.alice.get(&path).await.json["seen"], true);
    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    let reset = json!({"seen": false, "at": now_ms()});
    assert_eq!(w.alice.patch(&path, &reset).await.json["seen"], false);
    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    assert_eq!(
        w.alice.post("/documents/seen", &body).await.status,
        StatusCode::NO_CONTENT
    );
    assert_eq!(w.alice.get(&path).await.json["seen"], false);
    assert_eq!(
        w.alice.get(&format!("/documents/{}", ids[1])).await.json["seen"],
        true
    );
}

#[tokio::test]
async fn a_reading_position_follows_progress_across_devices_and_only_for_its_reader() {
    let w = world().await;
    let bob = w.server.member(&w.alice, "bob").await;
    let id = seed_feed_docs(&w, 1, false).await[0];
    let path = format!("/documents/{id}");
    let doc = w.alice.get(&path).await.json;
    let position = json!({"content_id": doc["content_id"], "offset": 8});
    let at = now_ms() - 100;
    let edit = json!({"progress": 0.5, "reading_position": position, "at": at});
    let cursor = changes_after(&w.alice, 0).await["cursor"].as_i64().unwrap();
    assert_eq!(bob.patch(&path, &edit).await.status, StatusCode::NOT_FOUND);
    assert_eq!(bob.get(&path).await.status, StatusCode::NOT_FOUND);
    let saved = w.alice.patch(&path, &edit).await.json;
    assert_eq!(saved["reading_position"], position);
    assert_eq!(saved["progress_at"], at);
    let page = changes_after(&w.alice, cursor).await;
    assert_eq!(page["changes"][0]["document"], saved);
    let cursor = page["cursor"].as_i64().unwrap();
    assert_eq!(w.alice.patch(&path, &edit).await.json, saved);
    let stale = json!({"progress": 0.8, "at": at - 1});
    assert_eq!(w.alice.patch(&path, &stale).await.json, saved);
    assert_eq!(changes_after(&w.alice, cursor).await["changes"], json!([]));
    let tagged = w
        .alice
        .patch(&path, &json!({"tags": ["one"], "at": at + 1}))
        .await
        .json;
    assert_eq!(tagged["reading_position"], position);
    assert_eq!(tagged["progress_at"], at);
    let legacy = w
        .alice
        .patch(&path, &json!({"progress": 0.7, "at": at + 2}))
        .await
        .json;
    assert_eq!(legacy["progress"], 0.7);
    assert!(legacy["reading_position"].is_null());
    assert_eq!(legacy["progress_at"], at + 2);
}

#[tokio::test]
async fn offline_readers_keep_the_furthest_percentage_and_the_latest_passage_in_either_order() {
    let w = world().await;
    let at = now_ms() - 1000;
    for (i, id) in seed_feed_docs(&w, 2, false).await.into_iter().enumerate() {
        let path = format!("/documents/{id}");
        let doc = w.alice.get(&path).await.json;
        let read = |progress: f64, offset: i64, time: i64| json!({"progress": progress, "reading_position": {"content_id": doc["content_id"], "offset": offset}, "at": time});
        let ahead = read(0.8, 18, at);
        let earlier = read(0.3, 5, at + 10);
        let order = if i == 0 {
            [&ahead, &earlier]
        } else {
            [&earlier, &ahead]
        };
        w.alice.patch(&path, order[0]).await;
        let cursor = changes_after(&w.alice, 0).await["cursor"].as_i64().unwrap();
        let combined = w.alice.patch(&path, order[1]).await.json;
        assert_eq!(combined["progress"], 0.8);
        assert_eq!(combined["progress_at"], at + 10);
        assert_eq!(combined["reading_position"]["offset"], 5);
        let synced = changes_after(&w.alice, cursor).await;
        assert_eq!(synced["changes"][0]["document"], combined);
        let cursor = synced["cursor"].as_i64().unwrap();
        for patch in order {
            assert_eq!(w.alice.patch(&path, patch).await.json, combined);
        }
        assert_eq!(changes_after(&w.alice, cursor).await["changes"], json!([]));

        // A percentage-only client can still reset progress. An old retry cannot undo the reset.
        w.alice
            .patch(&path, &json!({"progress": 0, "at": at + 20}))
            .await;
        let fresh = w.alice.patch(&path, &read(0.2, 4, at + 30)).await.json;
        assert_eq!(fresh["progress"], 0.2);
        assert_eq!(w.alice.patch(&path, &ahead).await.json, fresh);

        let left = read(0.6, 9, at + 40);
        let right = read(0.5, 15, at + 40);
        let order = if i == 0 {
            [&left, &right]
        } else {
            [&right, &left]
        };
        w.alice.patch(&path, order[0]).await;
        let tied = w.alice.patch(&path, order[1]).await.json;
        assert_eq!(tied["progress"], 0.6);
        assert_eq!(tied["reading_position"]["offset"], 15);
    }
}

#[tokio::test]
async fn a_delayed_reset_keeps_only_progress_from_the_new_reading_in_every_order() {
    let w = world().await;
    let at = now_ms() - 1000;
    let mut ids = seed_feed_docs(&w, 24, false).await;
    for a in 0..4 {
        for b in (0..4).filter(|&b| b != a) {
            for c in (0..4).filter(|&c| c != a && c != b) {
                let order = [a, b, c, 6 - a - b - c];
                let path = format!("/documents/{}", ids.pop().unwrap());
                let doc = w.alice.get(&path).await.json;
                let read = |progress: f64, offset: i64, time: i64| {
                    json!({
                        "progress": progress,
                        "reading_position": {"content_id": doc["content_id"], "offset": offset},
                        "at": time
                    })
                };
                let updates = [
                    read(0.99, 18, at),
                    json!({"progress": 0, "at": at + 1}),
                    read(0.6, 15, at + 2),
                    read(0.2, 5, at + 3),
                ];
                for i in order {
                    w.alice.patch(&path, &updates[i]).await;
                }
                let result = w.alice.get(&path).await.json;
                assert_eq!(result["progress"], 0.6, "{order:?}");
                assert_eq!(result["progress_at"], at + 3);
                assert_eq!(result["reading_position"]["offset"], 5);
                let cursor = changes_after(&w.alice, 0).await["cursor"].as_i64().unwrap();
                for patch in updates.iter().rev() {
                    assert_eq!(w.alice.patch(&path, patch).await.json, result);
                }
                assert_eq!(changes_after(&w.alice, cursor).await["changes"], json!([]));
            }
        }
    }
}

#[tokio::test]
async fn a_late_percentage_only_read_fences_off_old_bookmarks_without_spurious_sync() {
    let w = world().await;
    let id = seed_feed_docs(&w, 1, false).await[0];
    let path = format!("/documents/{id}");
    let doc = w.alice.get(&path).await.json;
    let at = now_ms() - 1000;
    let read = |time: i64, progress: f64| {
        json!({
            "progress": progress, "at": at + time,
            "reading_position": {"content_id": doc["content_id"], "offset": time}
        })
    };
    let latest = w.alice.patch(&path, &read(10, 0.25)).await.json;
    let cursor = changes_after(&w.alice, 0).await["cursor"].as_i64().unwrap();
    let boundary = json!({"at": at + 5, "progress": 0.7});
    for patch in [&boundary, &read(4, 0.9), &read(5, 0.8), &boundary] {
        assert_eq!(w.alice.patch(&path, patch).await.json, latest);
    }
    assert_eq!(changes_after(&w.alice, cursor).await["changes"], json!([]));

    let ahead = w.alice.patch(&path, &read(7, 0.6)).await.json;
    assert_eq!(ahead["progress"], 0.6);
    assert_eq!(ahead["reading_position"], latest["reading_position"]);
    let reset = json!({"at": at + 8, "progress": 0.1});
    assert_eq!(w.alice.patch(&path, &reset).await.json, latest);
    assert_eq!(w.alice.patch(&path, &read(7, 0.6)).await.json, latest);
}

#[tokio::test]
async fn a_position_from_another_body_cannot_change_the_reading_place() {
    let w = world().await;
    let id = seed_feed_docs(&w, 1, false).await[0];
    let path = format!("/documents/{id}");
    let doc = w.alice.get(&path).await.json;
    let content = doc["content_id"].as_i64().unwrap();
    let position = json!({"content_id": content + 1, "offset": 5});
    let at = now_ms() - 100;
    let old = json!({"progress": 0.5, "reading_position": position, "at": at});
    assert_eq!(w.alice.patch(&path, &old).await.json, doc);
    let orphan = json!({"reading_position": position, "at": at});
    assert_eq!(
        w.alice.patch(&path, &orphan).await.status,
        StatusCode::BAD_REQUEST
    );
    let place = json!({"content_id": content, "offset": 5});
    let fresh = json!({"progress": 0.6, "reading_position": place, "at": at - 1});
    assert_eq!(
        w.alice.patch(&path, &fresh).await.json["reading_position"],
        place
    );
}

#[tokio::test]
async fn replacing_a_page_retires_its_position_even_when_an_older_device_reads_on() {
    let w = world().await;
    let path = format!("/documents/{}", Uuid::now_v7());
    let mut request = json!({
        "url": "https://example.test/tide", "html": "<p>A rising tide.</p>", "at": 1
    });
    let first = w.alice.put(&path, &request).await.json;
    let place = json!({"content_id": first["content_id"], "offset": 5});
    let mut patch = json!({"reading_position": place, "progress": 0.4, "at": 10});
    let reading = w.alice.patch(&path, &patch).await.json;
    assert_eq!(reading["reading_position"], place);
    request["html"] = json!("<p>A different forecast.</p>");
    request["replace"] = json!(true);
    request["at"] = json!(20);
    let other = format!("/documents/{}", Uuid::now_v7());
    let replaced = w.alice.put(&other, &request).await.json;
    assert_eq!(replaced["id"], first["id"]);
    assert_ne!(replaced["content_id"], first["content_id"]);
    assert!(replaced["reading_position"].is_null());
    patch["at"] = json!(30);
    patch["progress"] = json!(0.9);
    assert_eq!(w.alice.patch(&path, &patch).await.json, replaced);
}

#[tokio::test]
async fn replaying_a_patch_changes_nothing_and_makes_no_new_revision() {
    let w = world().await;
    let id = seed_feed_docs(&w, 1, false).await[0];
    let path = format!("/documents/{id}");
    let body = json!({"location": "later", "seen": true, "tags": ["x"], "progress": 0.5, "at": now_ms() - 1000});
    let first = w.alice.patch(&path, &body).await;
    let cursor = changes_after(&w.alice, 0).await["cursor"].as_i64().unwrap();
    let second = w.alice.patch(&path, &body).await;
    assert_eq!(first.json, second.json);
    let after = changes_after(&w.alice, cursor).await;
    assert_eq!(after["changes"], json!([]), "a replay is invisible to sync");
    assert_eq!(after["cursor"], cursor);
}

#[tokio::test]
async fn deleting_a_document_deletes_its_highlights_and_each_gets_a_tombstone() {
    let w = world().await;
    let id = seed_feed_docs(&w, 1, false).await[0];
    let mut highlights = Vec::new();
    for n in 0..2 {
        let hid = Uuid::now_v7();
        let reply = w
            .alice
            .put(
                &format!("/highlights/{hid}"),
                &json!({"document_id": id, "quote": format!("fox {n}"), "at": now_ms()}),
            )
            .await;
        assert_eq!(reply.status, StatusCode::CREATED);
        highlights.push(hid.to_string());
    }
    let cursor = changes_after(&w.alice, 0).await["cursor"].as_i64().unwrap();

    assert_eq!(
        w.alice.delete(&format!("/documents/{id}")).await.status,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        w.alice.get(&format!("/documents/{id}")).await.status,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        w.alice.get("/highlights").await.json["highlights"],
        json!([])
    );
    assert_eq!(
        ids(&w.alice.get("/documents").await.json),
        Vec::<String>::new()
    );

    let sync = changes_after(&w.alice, cursor).await;
    let changes = sync["changes"].as_array().unwrap();
    assert_eq!(changes.len(), 3);
    let deleted_highlights: Vec<&str> = changes
        .iter()
        .filter(|c| c["type"] == "highlight_deleted")
        .map(|c| c["id"].as_str().unwrap())
        .collect();
    for h in &highlights {
        assert!(
            deleted_highlights.contains(&h.as_str()),
            "{h} has no tombstone"
        );
    }
    assert!(
        changes
            .iter()
            .any(|c| c["type"] == "document_deleted" && c["id"] == id.to_string())
    );

    let cursor = sync["cursor"].as_i64().unwrap();
    assert_eq!(
        w.alice.delete(&format!("/documents/{id}")).await.status,
        StatusCode::NO_CONTENT,
        "repeat"
    );
    assert_eq!(changes_after(&w.alice, cursor).await["changes"], json!([]));
    assert_eq!(
        w.alice
            .put(
                &format!("/highlights/{}", highlights[0]),
                &json!({"document_id": id, "quote": "fox 0", "at": 1})
            )
            .await
            .status,
        StatusCode::NOT_FOUND,
        "a deleted highlight does not come back"
    );
}

#[tokio::test]
async fn marking_documents_seen_works_in_bulk_ignores_unknown_ids_and_repeats_cleanly() {
    let w = world().await;
    let made = seed_feed_docs(&w, 3, false).await;
    let body = json!({"ids": [made[0], made[1], Uuid::now_v7()], "at": now_ms() - 500});
    assert_eq!(
        w.alice.post("/documents/seen", &body).await.status,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        ids(&w.alice.get("/documents?seen=true").await.json).len(),
        2
    );
    assert_eq!(
        ids(&w.alice.get("/documents?seen=false").await.json),
        [made[2].to_string()]
    );

    let cursor = changes_after(&w.alice, 0).await["cursor"].as_i64().unwrap();
    assert_eq!(
        w.alice.post("/documents/seen", &body).await.status,
        StatusCode::NO_CONTENT
    );
    assert_eq!(changes_after(&w.alice, cursor).await["changes"], json!([]));

    let unseen = json!({"ids": made, "seen": false, "at": now_ms() - 400});
    assert_eq!(
        w.alice.post("/documents/seen", &unseen).await.status,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        ids(&w.alice.get("/documents?seen=false").await.json).len(),
        3
    );
    let cursor = changes_after(&w.alice, 0).await["cursor"].as_i64().unwrap();
    let late = json!({"ids": made, "seen": true, "at": now_ms() - 60_000});
    w.alice.post("/documents/seen", &late).await;
    assert_eq!(
        ids(&w.alice.get("/documents?seen=true").await.json).len(),
        0,
        "a mark that is older than the last one loses"
    );
    let told = changes_after(&w.alice, cursor).await;
    let told = told["changes"].as_array().unwrap();
    assert_eq!(told.len(), 3, "the client hears which marks lost");
    assert!(told.iter().all(|c| c["document"]["seen"] == false));

    let too_many: Vec<Uuid> = (0..1001).map(|_| Uuid::now_v7()).collect();
    let reply = w
        .alice
        .post("/documents/seen", &json!({"ids": too_many, "at": 1}))
        .await;
    assert_eq!(reply.status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn content_carries_an_etag_and_answers_304_to_a_matching_if_none_match() {
    let w = world().await;
    let id = seed_feed_docs(&w, 1, false).await[0];
    let path = format!("/documents/{id}/content");
    let first = w.alice.get(&path).await;
    assert_eq!(first.status, StatusCode::OK);
    assert_eq!(first.json["document_id"], id.to_string());
    assert!(
        first.json["html"]
            .as_str()
            .unwrap()
            .contains("quick brown fox")
    );
    let etag = first
        .headers
        .get("etag")
        .expect("an etag")
        .to_str()
        .unwrap()
        .to_owned();
    assert_eq!(etag, format!("\"{}\"", first.json["content_id"]));

    let revalidated = w
        .alice
        .send(
            w.alice
                .request(Method::GET, &path)
                .header("if-none-match", &etag),
        )
        .await;
    assert_eq!(revalidated.status, StatusCode::NOT_MODIFIED);
    assert!(revalidated.headers.get("etag").is_some());
    let weak = w
        .alice
        .send(
            w.alice
                .request(Method::GET, &path)
                .header("if-none-match", format!("W/{etag}")),
        )
        .await;
    assert_eq!(weak.status, StatusCode::NOT_MODIFIED);
    let other = w
        .alice
        .send(
            w.alice
                .request(Method::GET, &path)
                .header("if-none-match", "\"999999\""),
        )
        .await;
    assert_eq!(other.status, StatusCode::OK);
}

#[tokio::test]
async fn a_replaced_body_has_a_new_content_id_so_a_stale_etag_gets_the_new_body() {
    let w = world().await;
    let id = seed_feed_docs(&w, 1, false).await[0];
    let path = format!("/documents/{id}/content");
    let old = w.alice.get(&path).await;
    let old_etag = old
        .headers
        .get("etag")
        .unwrap()
        .to_str()
        .unwrap()
        .to_owned();
    w.server.sql(&format!(
        "INSERT INTO contents (id, title, html, text, word_count, created_at) VALUES (900, 't', '<p>new body</p>', 'new body', 2, 1);
         UPDATE users SET rev = rev + 1;
         UPDATE documents SET content_id = 900, rev = (SELECT rev FROM users) WHERE id = '{id}';"
    ));
    let reply = w
        .alice
        .send(
            w.alice
                .request(Method::GET, &path)
                .header("if-none-match", &old_etag),
        )
        .await;
    assert_eq!(reply.status, StatusCode::OK);
    assert_eq!(reply.json["content_id"], 900);
    assert_eq!(reply.headers.get("etag").unwrap(), "\"900\"");
}
