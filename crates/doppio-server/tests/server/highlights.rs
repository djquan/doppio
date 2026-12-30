use doppio_server::api::types::Location;
use doppio_server::now_ms;
use doppio_server::test_support::{Account, TestServer, add_kindle_highlight, add_saved_document};
use reqwest::StatusCode;
use serde_json::{Value, json};
use uuid::Uuid;

struct World {
    server: TestServer,
    alice: Account,
    document: Uuid,
    content_id: i64,
}

const TEXT: &str = "Emoji 😀 then the quick brown fox jumps over the lazy dog";

async fn world() -> World {
    let server = TestServer::start().await;
    let alice = server.admin("alice").await;
    let (document, content_id) =
        add_saved_document(&server.store(), alice.id, "Fox", TEXT, Location::Inbox).await;
    World {
        server,
        alice,
        document,
        content_id,
    }
}

fn utf16_range(text: &str, needle: &str) -> (usize, usize) {
    let byte = text.find(needle).expect("the needle is in the text");
    let start: usize = text[..byte].encode_utf16().count();
    (start, start + needle.encode_utf16().count())
}

fn create(w: &World, quote: &str, anchor: Option<Value>) -> Value {
    json!({"document_id": w.document, "quote": quote, "anchor": anchor, "at": now_ms() - 1000})
}

#[tokio::test]
async fn a_highlight_is_created_once_and_a_repeat_returns_it_unchanged() {
    let w = world().await;
    let id = Uuid::now_v7();
    let path = format!("/highlights/{id}");
    let body = create(&w, "quick brown fox", None);
    let first = w.alice.put(&path, &body).await;
    assert_eq!(first.status, StatusCode::CREATED);
    assert_eq!(first.json["color"], "yellow");
    assert_eq!(first.json["source"], "doppio");

    let cursor = w.alice.get("/sync").await.json["cursor"].as_i64().unwrap();
    let second = w.alice.put(&path, &body).await;
    assert_eq!(second.status, StatusCode::OK);
    assert_eq!(first.json, second.json);
    let other = w
        .alice
        .put(&path, &create(&w, "something else", None))
        .await;
    assert_eq!(
        other.json["quote"], "quick brown fox",
        "the stored row wins"
    );
    assert_eq!(
        w.alice.get(&format!("/sync?cursor={cursor}")).await.json["changes"],
        json!([])
    );
}

#[tokio::test]
async fn a_quote_found_at_its_utf16_anchor_is_stored_anchored() {
    let w = world().await;
    let (start, end) = utf16_range(TEXT, "quick brown fox");
    assert_ne!(
        start,
        TEXT.find("quick").unwrap(),
        "the emoji makes bytes and units differ"
    );
    let anchor = json!({"content_id": w.content_id, "start": start, "end": end, "prefix": "then the ", "suffix": " jumps"});
    let reply = w
        .alice
        .put(
            &format!("/highlights/{}", Uuid::now_v7()),
            &create(&w, "quick brown fox", Some(anchor)),
        )
        .await;
    assert_eq!(reply.status, StatusCode::CREATED);
    assert_eq!(reply.json["anchor"]["start"], start);
    assert_eq!(reply.json["anchor"]["end"], end);
    assert_eq!(reply.json["anchor"]["content_id"], w.content_id);
    assert!(
        reply.json["anchor"]["prefix"]
            .as_str()
            .unwrap()
            .ends_with("then the ")
    );
}

#[tokio::test]
async fn offsets_that_miss_the_quote_are_corrected_by_searching_for_it() {
    let w = world().await;
    let (start, end) = utf16_range(TEXT, "quick brown fox");
    let cases = [
        json!({"content_id": w.content_id, "start": start + 1, "end": end + 1, "prefix": "", "suffix": ""}),
        json!({"content_id": w.content_id, "start": end, "end": start, "prefix": "", "suffix": ""}),
        json!({"content_id": w.content_id, "start": 0, "end": 99999, "prefix": "", "suffix": ""}),
        json!({"content_id": w.content_id, "start": -4, "end": 3, "prefix": "", "suffix": ""}),
        json!({"content_id": w.content_id + 1000, "start": 5, "end": 9, "prefix": "", "suffix": ""}),
    ];
    for anchor in cases {
        let reply = w
            .alice
            .put(
                &format!("/highlights/{}", Uuid::now_v7()),
                &create(&w, "quick brown fox", Some(anchor.clone())),
            )
            .await;
        assert_eq!(reply.status, StatusCode::CREATED, "{anchor}");
        assert_eq!(reply.json["anchor"]["start"], start, "{anchor}");
        assert_eq!(reply.json["anchor"]["end"], end, "{anchor}");
        assert_eq!(reply.json["anchor"]["content_id"], w.content_id, "{anchor}");
    }
}

#[tokio::test]
async fn a_quote_that_is_nowhere_in_the_body_is_stored_unanchored_not_refused() {
    let w = world().await;
    let anchor =
        json!({"content_id": w.content_id, "start": 0, "end": 5, "prefix": "", "suffix": ""});
    let reply = w
        .alice
        .put(
            &format!("/highlights/{}", Uuid::now_v7()),
            &create(&w, "a sentence this article never said", Some(anchor)),
        )
        .await;
    assert_eq!(reply.status, StatusCode::CREATED);
    assert_eq!(reply.json["anchor"], Value::Null);
    assert_eq!(reply.json["quote"], "a sentence this article never said");
}

#[tokio::test]
async fn a_highlight_cannot_probe_another_users_content_through_an_anchor() {
    let w = world().await;
    let bob = w.server.member(&w.alice, "bob").await;
    let (bobs_doc, bobs_content) = add_saved_document(
        &w.server.store(),
        bob.id,
        "Private",
        "secret words here",
        Location::Inbox,
    )
    .await;
    let anchor =
        json!({"content_id": bobs_content, "start": 0, "end": 6, "prefix": "", "suffix": ""});
    let reply = bob
        .put(
            &format!("/highlights/{}", Uuid::now_v7()),
            &json!({"document_id": bobs_doc, "quote": "secret", "anchor": anchor, "at": 1}),
        )
        .await;
    assert_eq!(reply.json["anchor"]["start"], 0);
    let mine = w
        .alice
        .put(
            &format!("/highlights/{}", Uuid::now_v7()),
            &create(&w, "secret", Some(anchor)),
        )
        .await;
    assert_eq!(
        mine.json["anchor"],
        Value::Null,
        "an anchor into content that is not this document's is dropped"
    );
}

#[tokio::test]
async fn highlight_input_is_validated() {
    let w = world().await;
    let put = |id: Uuid, body: Value| {
        let alice = w.alice.clone();
        async move { alice.put(&format!("/highlights/{id}"), &body).await.status }
    };
    assert_eq!(
        put(Uuid::now_v7(), create(&w, "   ", None)).await,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        put(
            Uuid::from_u128(0x1234_5678_9abc_4def_8123_4567_89ab_cdef),
            create(&w, "ok", None)
        )
        .await,
        StatusCode::BAD_REQUEST,
        "ids are v7"
    );
    assert_eq!(
        put(Uuid::now_v7(), create(&w, &"x".repeat(20_001), None)).await,
        StatusCode::BAD_REQUEST
    );
    let missing = json!({"document_id": Uuid::now_v7(), "quote": "q", "at": 1});
    assert_eq!(put(Uuid::now_v7(), missing).await, StatusCode::NOT_FOUND);
    let mut bad_color = create(&w, "q", None);
    bad_color["color"] = json!("purple");
    assert_eq!(
        put(Uuid::now_v7(), bad_color).await,
        StatusCode::BAD_REQUEST
    );
}

#[tokio::test]
async fn note_color_and_tags_each_have_their_own_last_writer_wins_clock() {
    let w = world().await;
    let id = Uuid::now_v7();
    let path = format!("/highlights/{id}");
    let t = now_ms() - 20_000;
    w.alice
        .put(
            &path,
            &json!({"document_id": w.document, "quote": "fox", "at": t - 1000}),
        )
        .await;

    let laptop = w
        .alice
        .patch(&path, &json!({"color": "blue", "at": t + 3000}))
        .await;
    assert_eq!(laptop.json["color"], "blue");
    let phone = w
        .alice
        .patch(
            &path,
            &json!({"note": "written offline", "color": "pink", "tags": ["t"], "at": t + 1000}),
        )
        .await;
    assert_eq!(phone.json["color"], "blue", "the later color edit stands");
    assert_eq!(
        phone.json["note"], "written offline",
        "the offline note edit is not lost"
    );
    assert_eq!(phone.json["tags"], json!(["t"]));
}

#[tokio::test]
async fn a_review_only_moves_forward_and_leaves_the_words_and_their_clocks_alone() {
    let w = world().await;
    let path = format!("/highlights/{}", Uuid::now_v7());
    let t = now_ms() - 20_000;
    let made = json!({"document_id": w.document, "quote": "fox", "at": t - 1000});
    let made = w.alice.put(&path, &made).await;
    assert_eq!(made.json["reviewed_at"], json!(null), "never reviewed");

    let review = json!({"reviewed_at": t + 5000, "at": t + 5000});
    let first = w.alice.patch(&path, &review).await;
    assert_eq!(first.status, StatusCode::OK);
    assert_eq!(first.json["reviewed_at"], t + 5000);
    let cursor = w.alice.get("/sync").await.json["cursor"].as_i64().unwrap();
    for late in [review, json!({"reviewed_at": t, "at": t + 9000})] {
        let answer = w.alice.patch(&path, &late).await;
        assert_eq!(answer.json, first.json, "the latest review stands");
    }
    let changes = format!("/sync?cursor={cursor}");
    assert_eq!(w.alice.get(&changes).await.json["changes"], json!([]));

    let edit = json!({"note": "typed before the review was sent", "at": t + 1000});
    let edited = w.alice.patch(&path, &edit).await;
    assert_eq!(edited.json["note"], "typed before the review was sent");
    assert_eq!(edited.json["reviewed_at"], t + 5000);

    let ahead = json!({"reviewed_at": now_ms() + 86_400_000, "at": t});
    let clamped = w.alice.patch(&path, &ahead).await;
    assert!(
        clamped.json["reviewed_at"].as_i64().unwrap() <= now_ms(),
        "a clock that runs ahead does not hide a highlight from later reviews"
    );
    let synced = w.alice.get(&changes).await;
    assert_eq!(synced.json["changes"][0]["highlight"], clamped.json);
}

#[tokio::test]
async fn a_review_interval_stays_with_the_review_that_won() {
    let w = world().await;
    let path = format!("/highlights/{}", Uuid::now_v7());
    let t = now_ms() - 20_000;
    w.alice.put(&path, &create(&w, "fox", None)).await;
    let change = json!({"at": t, "reviewed_at": t, "review_interval_days": 7});
    let chosen = w.alice.patch(&path, &change).await;
    assert_eq!(chosen.status, StatusCode::OK);
    assert_eq!(chosen.json["review_interval_days"], 7);
    let cursor = w.alice.get("/sync").await.json["cursor"].as_i64().unwrap();
    for other in [
        change,
        json!({"at": t + 1, "reviewed_at": t - 1, "review_interval_days": 30}),
        json!({"at": t + 1, "reviewed_at": t}),
    ] {
        assert_eq!(w.alice.patch(&path, &other).await.json, chosen.json);
    }
    let changes = format!("/sync?cursor={cursor}");
    assert_eq!(w.alice.get(&changes).await.json["changes"], json!([]));
    let edit = json!({"at": now_ms(), "note": "the quick brown fox"});
    let updated = w.alice.patch(&path, &edit).await;
    assert_eq!(updated.json["review_interval_days"], 7);
    assert_eq!(
        w.alice.get(&changes).await.json["changes"][0]["highlight"],
        updated.json
    );

    let legacy = json!({"at": t + 1000, "reviewed_at": t + 1000});
    let latest = w.alice.patch(&path, &legacy).await;
    assert_eq!(latest.json["reviewed_at"], t + 1000);
    assert!(latest.json.get("review_interval_days").is_none());
}

#[tokio::test]
async fn retrying_a_fast_highlight_patch_cannot_remove_more_recent_edits() {
    let w = world().await;
    let path = format!("/highlights/{}", Uuid::now_v7());
    w.alice.put(&path, &create(&w, "fox", None)).await;
    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    let phone =
        json!({"at": now_ms() + 86_400_000, "color": "pink", "note": "train", "tags": ["early"]});
    let first = w.alice.patch(&path, &phone).await.json;
    assert_eq!(first["note"], "train");
    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    let desktop = json!({"at": now_ms(), "color": "blue", "note": "desk", "tags": ["later"]});
    let latest = w.alice.patch(&path, &desktop).await.json;
    assert_eq!(latest["note"], "desk");
    let cursor = w.alice.get("/sync").await.json["cursor"].as_i64().unwrap();
    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    assert_eq!(w.alice.patch(&path, &phone).await.json, latest);
    assert_eq!(
        w.alice.get(&format!("/sync?cursor={cursor}")).await.json["changes"],
        json!([])
    );
}

#[tokio::test]
async fn a_review_retry_from_a_fast_clock_cannot_postpone_a_highlight_again() {
    let w = world().await;
    let path = format!("/highlights/{}", Uuid::now_v7());
    w.alice.put(&path, &create(&w, "fox", None)).await;
    let ahead = now_ms() + 86_400_000;
    let review = json!({"at": ahead, "reviewed_at": ahead, "review_interval_days": 7});
    let first = w.alice.patch(&path, &review).await;
    let cursor = w.alice.get("/sync").await.json["cursor"].as_i64().unwrap();
    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    assert_eq!(w.alice.patch(&path, &review).await.json, first.json);
    let changes = format!("/sync?cursor={cursor}");
    assert_eq!(w.alice.get(&changes).await.json["changes"], json!([]));
    let next = json!({"at": now_ms(), "reviewed_at": now_ms(), "review_interval_days": 1});
    let newest = w.alice.patch(&path, &next).await;
    assert_eq!(newest.json["review_interval_days"], 1);
    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    assert_eq!(w.alice.patch(&path, &review).await.json, newest.json);
}

#[tokio::test]
async fn an_invalid_review_interval_cannot_change_the_highlight() {
    let w = world().await;
    let path = format!("/highlights/{}", Uuid::now_v7());
    w.alice.put(&path, &create(&w, "fox", None)).await;
    let t = now_ms();
    for invalid in [
        json!({"at": t, "review_interval_days": 1}),
        json!({"at": t, "reviewed_at": t, "review_interval_days": 0}),
        json!({"at": t, "reviewed_at": t, "review_interval_days": 366}),
    ] {
        assert_eq!(
            w.alice.patch(&path, &invalid).await.status,
            StatusCode::BAD_REQUEST
        );
    }
    assert_eq!(
        w.alice.get("/highlights").await.json["highlights"][0]["reviewed_at"],
        json!(null)
    );
}

#[tokio::test]
async fn nobody_reviews_the_highlights_of_someone_else() {
    let w = world().await;
    let bob = w.server.member(&w.alice, "bob").await;
    let path = format!("/highlights/{}", Uuid::now_v7());
    w.alice.put(&path, &create(&w, "fox", None)).await;
    let review = json!({"reviewed_at": now_ms(), "review_interval_days": 7, "at": now_ms()});
    let attempt = bob.patch(&path, &review).await;
    assert_eq!(attempt.status, StatusCode::NOT_FOUND);
    let kept = w.alice.get("/highlights").await;
    assert_eq!(kept.json["highlights"][0]["reviewed_at"], json!(null));
}

#[tokio::test]
async fn notes_written_apart_on_two_devices_are_both_kept_whatever_their_clocks_say() {
    let w = world().await;
    let path = format!("/highlights/{}", Uuid::now_v7());
    let mut body = create(&w, "fox", None);
    body["note"] = json!("start");
    w.alice.put(&path, &body).await;
    let t = now_ms();
    let laptop = json!({"note": "from the laptop", "note_was": "start", "at": t});
    w.alice.patch(&path, &laptop).await;

    let phone = json!({"note": "from the phone", "note_was": "start", "at": t - 60_000});
    let first = w.alice.patch(&path, &phone).await;
    assert_eq!(first.json["note"], "from the laptop\n\nfrom the phone");
    let cursor = w.alice.get("/sync").await.json["cursor"].as_i64().unwrap();
    let again = w.alice.patch(&path, &phone).await;
    assert_eq!(again.json, first.json, "the phone lost the first answer");
    assert_eq!(
        w.alice.get(&format!("/sync?cursor={cursor}")).await.json["changes"],
        json!([])
    );

    let next = json!({"note": "phone, longer", "note_was": "from the phone", "at": t - 50_000});
    let next = w.alice.patch(&path, &next).await;
    assert_eq!(next.json["note"], "from the laptop\n\nphone, longer");
    let changes = w.alice.get(&format!("/sync?cursor={cursor}")).await.json["changes"].clone();
    assert_eq!(
        changes,
        json!([{"type": "highlight", "highlight": next.json}]),
        "the laptop hears of it"
    );
}

#[tokio::test]
async fn retrying_an_edit_after_another_device_wrote_does_not_repeat_it_or_advance_sync() {
    let w = world().await;
    let path = format!("/highlights/{}", Uuid::now_v7());
    let mut body = create(&w, "fox", None);
    body["note"] = json!("start");
    w.alice.put(&path, &body).await;
    let at = now_ms();
    let edits = ["laptop", "phone", "tablet"]
        .map(|note| json!({"note": note, "note_was": "start", "at": at}));
    for edit in &edits {
        let reply = w.alice.patch(&path, edit).await;
        assert_eq!(reply.status, StatusCode::OK);
    }
    let cursor = w.alice.get("/sync").await.json["cursor"].as_i64().unwrap();
    for edit in &edits {
        let reply = w.alice.patch(&path, edit).await;
        assert_eq!(reply.json["note"], "laptop\n\nphone\n\ntablet");
    }
    assert_eq!(
        w.alice.get(&format!("/sync?cursor={cursor}")).await.json["changes"],
        json!([])
    );
}

#[tokio::test]
async fn retrying_a_note_after_a_correction_or_removal_cannot_resurrect_the_old_text() {
    let w = world().await;
    let path = format!("/highlights/{}", Uuid::now_v7());
    w.alice.put(&path, &create(&w, "fox", None)).await;
    let at = now_ms() + 86_400_000;
    let original = json!({"note": "Meet at ten", "note_was": "", "at": at});
    let updated = json!({"note": "Meet at noon", "note_was": "Meet at ten", "at": at + 1});
    let clear = json!({"note": "", "note_was": "Meet at noon", "at": at + 2});
    assert_eq!(
        w.alice.patch(&path, &original).await.json["note"],
        "Meet at ten"
    );
    let corrected = w.alice.patch(&path, &updated).await.json;
    assert_eq!(corrected["note"], "Meet at noon");
    assert_eq!(w.alice.patch(&path, &original).await.json, corrected);
    let empty = w.alice.patch(&path, &clear).await.json;
    assert_eq!(empty["note"], "");
    let cursor = w.alice.get("/sync").await.json["cursor"].as_i64().unwrap();
    for edit in [&original, &updated, &clear] {
        assert_eq!(w.alice.patch(&path, edit).await.json, empty);
    }
    assert_eq!(
        w.alice.get(&format!("/sync?cursor={cursor}")).await.json["changes"],
        json!([])
    );

    // Another edit at a new time can deliberately restore the exact text.
    let again = json!({"note": "Meet at ten", "note_was": "", "at": at + 3});
    assert_eq!(
        w.alice.patch(&path, &again).await.json["note"],
        "Meet at ten"
    );
    assert_eq!(
        w.alice.patch(&path, &clear).await.json["note"],
        "Meet at ten"
    );
}

#[tokio::test]
async fn a_rejected_tag_merge_does_not_consume_the_note_edit_in_the_same_request() {
    let w = world().await;
    let path = format!("/highlights/{}", Uuid::now_v7());
    let mut body = create(&w, "fox", None);
    body["tags"] = json!((1..=50).map(|n| n.to_string()).collect::<Vec<_>>());
    assert_eq!(w.alice.put(&path, &body).await.status, StatusCode::CREATED);
    let mut edit = tag_edit(&[], &["new"], now_ms());
    edit["note"] = json!("camp here");
    edit["note_was"] = json!("");
    assert_eq!(
        w.alice.patch(&path, &edit).await.status,
        StatusCode::BAD_REQUEST
    );
    let free = tag_edit(&["50"], &[], now_ms());
    assert_eq!(w.alice.patch(&path, &free).await.json["note"], "");
    let accepted = w.alice.patch(&path, &edit).await;
    assert_eq!(accepted.json["note"], "camp here");
    assert_eq!(accepted.json["tags"][49], "new");
}

#[tokio::test]
async fn a_merged_note_may_be_longer_than_one_edit_and_can_be_stored_again_whole() {
    let w = world().await;
    let path = format!("/highlights/{}", Uuid::now_v7());
    let (laptop, phone) = ("l".repeat(20_000), "p".repeat(20_000));
    let mut body = create(&w, "fox", None);
    body["note"] = json!(laptop);
    w.alice.put(&path, &body).await;
    let edit = json!({"note": phone, "note_was": "", "at": now_ms()});
    let merged = w.alice.patch(&path, &edit).await;
    assert_eq!(merged.json["note"], format!("{laptop}\n\n{phone}"));

    body["note"] = merged.json["note"].clone();
    let copy = w
        .alice
        .put(&format!("/highlights/{}", Uuid::now_v7()), &body)
        .await;
    assert_eq!(copy.status, StatusCode::CREATED);
    assert_eq!(copy.json["note"], merged.json["note"]);

    let too_long = json!({"note": "x".repeat(20_001), "note_was": "", "at": now_ms()});
    assert_eq!(
        w.alice.patch(&path, &too_long).await.status,
        StatusCode::BAD_REQUEST
    );
}

#[tokio::test]
async fn replaying_a_highlight_patch_or_delete_changes_nothing() {
    let w = world().await;
    let id = Uuid::now_v7();
    let path = format!("/highlights/{id}");
    w.alice.put(&path, &create(&w, "fox", None)).await;
    let body = json!({"note": "n", "color": "green", "at": now_ms() - 100});
    let first = w.alice.patch(&path, &body).await;
    let cursor = w.alice.get("/sync").await.json["cursor"].as_i64().unwrap();
    assert_eq!(w.alice.patch(&path, &body).await.json, first.json);
    assert_eq!(
        w.alice.get(&format!("/sync?cursor={cursor}")).await.json["changes"],
        json!([])
    );

    assert_eq!(w.alice.delete(&path).await.status, StatusCode::NO_CONTENT);
    let cursor = w.alice.get("/sync").await.json["cursor"].as_i64().unwrap();
    assert_eq!(w.alice.delete(&path).await.status, StatusCode::NO_CONTENT);
    assert_eq!(
        w.alice.get(&format!("/sync?cursor={cursor}")).await.json["changes"],
        json!([])
    );
    assert_eq!(
        w.alice.patch(&path, &body).await.status,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn the_words_of_a_deleted_highlight_are_gone_from_the_library() {
    let w = world().await;
    let path = format!("/highlights/{}", Uuid::now_v7());
    let mut body = create(&w, "quick brown fox", None);
    body["note"] = json!("private thought");
    body["tags"] = json!(["secret"]);
    w.alice.put(&path, &body).await;
    w.alice.delete(&path).await;

    let left: (String, String, String) = w
        .server
        .store()
        .read(|conn| {
            Ok(
                conn.query_row("SELECT quote, note, tags FROM highlights", [], |row| {
                    Ok((row.get(0)?, row.get(1)?, row.get(2)?))
                })?,
            )
        })
        .await
        .unwrap();
    assert_eq!(left, (String::new(), String::new(), "[]".into()));
    let hits = w.alice.get("/search?q=thought").await;
    assert_eq!(hits.json["hits"], json!([]), "{}", hits.json);
}

#[tokio::test]
async fn the_list_is_newest_first_filters_by_document_and_tag_and_pages() {
    let w = world().await;
    let (other_doc, _) = add_saved_document(
        &w.server.store(),
        w.alice.id,
        "Other",
        "other text",
        Location::Inbox,
    )
    .await;
    let mut made = Vec::new();
    for n in 0..5 {
        let id = Uuid::now_v7();
        let doc = if n == 4 { other_doc } else { w.document };
        let mut body = json!({"document_id": doc, "quote": format!("q{n}"), "at": 1_000 + n});
        if n == 2 {
            body["tags"] = json!(["keep"]);
        }
        w.alice.put(&format!("/highlights/{id}"), &body).await;
        made.push(id.to_string());
    }
    let page = w.alice.get("/highlights?limit=2").await;
    let first: Vec<&str> = page.json["highlights"]
        .as_array()
        .unwrap()
        .iter()
        .map(|h| h["id"].as_str().unwrap())
        .collect();
    assert_eq!(first, [made[4].as_str(), made[3].as_str()]);
    let next = page.json["next"].as_str().unwrap();
    let rest = w
        .alice
        .get(&format!("/highlights?limit=10&before={next}"))
        .await;
    assert_eq!(rest.json["highlights"].as_array().unwrap().len(), 3);
    assert_eq!(rest.json["next"], Value::Null);

    let by_doc = w
        .alice
        .get(&format!("/highlights?document_id={other_doc}"))
        .await;
    assert_eq!(by_doc.json["highlights"].as_array().unwrap().len(), 1);
    let by_tag = w.alice.get("/highlights?tag=keep").await;
    assert_eq!(by_tag.json["highlights"][0]["id"], made[2]);
}

#[tokio::test]
async fn a_highlight_id_owned_by_someone_else_is_a_404_that_reveals_nothing() {
    let w = world().await;
    let bob = w.server.member(&w.alice, "bob").await;
    let id = Uuid::now_v7();
    w.alice
        .put(&format!("/highlights/{id}"), &create(&w, "mine", None))
        .await;
    let (bobs_doc, _) =
        add_saved_document(&w.server.store(), bob.id, "B", "bob text", Location::Inbox).await;
    let attempt = bob
        .put(
            &format!("/highlights/{id}"),
            &json!({"document_id": bobs_doc, "quote": "stolen", "at": 1}),
        )
        .await;
    let unknown = bob
        .put(
            &format!("/highlights/{}", Uuid::now_v7()),
            &json!({"document_id": Uuid::now_v7(), "quote": "x", "at": 1}),
        )
        .await;
    assert_eq!(attempt.status, StatusCode::NOT_FOUND);
    assert_eq!(
        attempt.json, unknown.json,
        "the same answer as for an id that exists nowhere"
    );
    let kept = w.alice.get("/highlights").await;
    assert_eq!(kept.json["highlights"][0]["quote"], "mine");
}

#[tokio::test]
async fn kindle_highlights_keep_their_position_and_source() {
    let w = world().await;
    let id = add_kindle_highlight(
        &w.server.store(),
        w.alice.id,
        w.document,
        "from a book",
        4242,
    )
    .await;
    let list = w.alice.get("/highlights").await;
    let found = &list.json["highlights"][0];
    assert_eq!(found["id"], id.to_string());
    assert_eq!(found["source"], "kindle");
    assert_eq!(found["position"], 4242);
}

fn tag_edit(before: &[&str], tags: &[&str], at: i64) -> Value {
    json!({"tags": tags, "tag_edit": {"id": Uuid::now_v7(), "before": before}, "at": at})
}

#[tokio::test]
async fn offline_tag_edits_preserve_other_devices_changes_and_retries_do_not_undo_removals() {
    let w = world().await;
    let bob = w.server.member(&w.alice, "bob").await;
    let mark = format!("/highlights/{}", Uuid::now_v7());
    w.alice.put(&mark, &create(&w, "fox", None)).await;
    for path in [format!("/documents/{}", w.document), mark] {
        let t = now_ms();
        let first = tag_edit(&[], &["old", "keep"], t);
        assert_eq!(bob.patch(&path, &first).await.status, StatusCode::NOT_FOUND);
        let seeded = w.alice.patch(&path, &first).await;
        assert_eq!(seeded.json["tags"], json!(["old", "keep"]));
        let laptop = tag_edit(&["old", "keep"], &["keep", "desk"], t + 1);
        let phone = tag_edit(&["old", "keep"], &["old", "keep", "train"], t - 5000);
        let desk = w.alice.patch(&path, &laptop).await;
        assert_eq!(desk.json["tags"], json!(["keep", "desk"]));
        let both = w.alice.patch(&path, &phone).await;
        assert_eq!(both.json["tags"], json!(["keep", "desk", "train"]));
        let remove = tag_edit(&["keep", "desk", "train"], &["keep", "desk"], t + 2);
        let removed = w.alice.patch(&path, &remove).await;
        assert_eq!(removed.json["tags"], json!(["keep", "desk"]));
        let cursor = w.alice.get("/sync").await.json["cursor"].as_i64().unwrap();
        assert_eq!(w.alice.patch(&path, &phone).await.json, removed.json);
        let sync = w.alice.get(&format!("/sync?cursor={cursor}")).await;
        assert_eq!(sync.json["changes"], json!([]));
    }
}

#[tokio::test]
async fn offline_tag_edits_reject_overflow_atomically_and_can_retry_after_freeing_space() {
    let w = world().await;
    let path = format!("/documents/{}", w.document);
    let t = now_ms();
    let full: Vec<_> = (1..=50).map(|n| n.to_string()).collect();
    let mut seed = tag_edit(&[], &[], t);
    seed["tags"] = json!(full);
    let saved = w.alice.patch(&path, &seed).await;
    assert_eq!(saved.json["tags"], json!(full));
    let add = tag_edit(&[], &["new"], t - 100);
    let cursor = w.alice.get("/sync").await.json["cursor"].as_i64().unwrap();
    for invalid in [
        add.clone(),
        json!({"tag_edit":{"id":Uuid::now_v7(),"before":[]},"at":t}),
        json!({"tag_edit":{"id":Uuid::nil(),"before":[]},"tags":["1"],"at":t}),
    ] {
        assert_eq!(
            w.alice.patch(&path, &invalid).await.status,
            StatusCode::BAD_REQUEST
        );
    }
    let sync = w.alice.get(&format!("/sync?cursor={cursor}")).await;
    assert_eq!(sync.json["changes"], json!([]));
    let remove = tag_edit(&["50"], &[], t);
    assert_eq!(
        w.alice.patch(&path, &remove).await.json["tags"],
        json!(full[..49])
    );
    let retried = w.alice.patch(&path, &add).await;
    assert_eq!(retried.json["tags"][49], "new");
    assert_eq!(retried.json["tags"].as_array().unwrap().len(), 50);
}

#[tokio::test]
async fn offline_tag_edits_that_add_an_existing_tag_are_still_acknowledged() {
    let w = world().await;
    let path = format!("/documents/{}", w.document);
    let t = now_ms();
    let add = tag_edit(&[], &["tea"], t);
    let same = tag_edit(&[], &["tea"], t);
    w.alice.patch(&path, &add).await;
    let cursor = w.alice.get("/sync").await.json["cursor"].as_i64().unwrap();
    assert_eq!(
        w.alice.patch(&path, &same).await.json["tags"],
        json!(["tea"])
    );
    let sync = w.alice.get(&format!("/sync?cursor={cursor}")).await;
    assert_eq!(sync.json["changes"], json!([]));
    w.alice.patch(&path, &tag_edit(&["tea"], &[], t)).await;
    assert_eq!(w.alice.patch(&path, &same).await.json["tags"], json!([]));
}
