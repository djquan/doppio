use doppio_server::now_ms;
use doppio_server::test_support::{Account, Reply, TestServer, with_query};
use reqwest::StatusCode;
use serde_json::{Value, json};
use uuid::Uuid;

const MOBY: &str = "/kindle/books/B0MOBY";
const LAST_WEEK: i64 = 7 * 24 * 60 * 60 * 1000;

fn mark(place: i64, quote: &str) -> Value {
    json!({
        "external_id": format!("{place}:HIGHLIGHT:{place}"), "quote": quote, "truncated": false,
        "note": "", "color": "yellow", "position": place / 150 + 1, "offset": place,
    })
}

fn with(mut mark: Value, changes: Value) -> Value {
    for (field, value) in changes.as_object().unwrap() {
        mark[field] = value.clone();
    }
    mark
}

fn moby(highlights: &[Value]) -> Value {
    json!({
        "title": "Moby Dick", "author": "Herman Melville", "marker": "May 13",
        "cover_url": "https://m.media-amazon.com/images/I/whale.jpg",
        "at": now_ms() - LAST_WEEK, "highlights": highlights,
    })
}

async fn alice() -> (TestServer, Account) {
    let server = TestServer::start().await;
    let alice = server.admin("alice").await;
    (server, alice)
}

async fn send(who: &Account, highlights: &[Value]) -> Reply {
    let reply = who.put(MOBY, &moby(highlights)).await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.json);
    reply
}

/// Added, updated, unchanged and deleted.
fn counts(reply: &Reply) -> [i64; 4] {
    ["added", "updated", "unchanged", "deleted"].map(|name| reply.json[name].as_i64().unwrap())
}

/// The highlights in the order of their ids.
async fn highlights(who: &Account) -> Vec<Value> {
    let mut all = who.get("/highlights").await.json["highlights"]
        .as_array()
        .unwrap()
        .clone();
    all.sort_by_key(|highlight| highlight["id"].as_str().unwrap().to_owned());
    all
}

async fn only(who: &Account) -> Value {
    let all = highlights(who).await;
    assert_eq!(all.len(), 1, "{all:?}");
    all[0].clone()
}

async fn edit(who: &Account, highlight: &Value, mut change: Value) {
    change["at"] = json!(now_ms());
    let path = format!("/highlights/{}", highlight["id"].as_str().unwrap());
    let reply = who.patch(&path, &change).await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.json);
}

#[tokio::test]
async fn a_book_arrives_with_its_cover_author_and_highlights_in_reading_order() {
    let (_server, alice) = alice().await;
    let reply = send(
        &alice,
        &[
            with(mark(70_000, "the last"), json!({"color": "blue"})),
            mark(301, "the second at one location"),
            with(
                mark(300, "the first at one location"),
                json!({"note": "hm"}),
            ),
        ],
    )
    .await;
    assert_eq!(counts(&reply), [3, 0, 0, 0]);
    let book = &reply.json["document"];
    assert_eq!(book["kind"], "book");
    assert_eq!(book["source"], "kindle");
    assert_eq!(book["title"], "Moby Dick");
    assert_eq!(book["author"], "Herman Melville");
    assert_eq!(book["content_state"], "none");
    assert_eq!(book["location"], "archive", "a book is nothing to triage");
    let cover = book["image_url"].as_str().unwrap();
    assert!(cover.starts_with("/api/v1/images/"), "{cover}");
    assert!(cover.contains("whale.jpg"), "{cover}");

    let stored = highlights(&alice).await;
    let quotes: Vec<&str> = stored
        .iter()
        .map(|h| h["quote"].as_str().unwrap())
        .collect();
    assert_eq!(
        quotes,
        [
            "the first at one location",
            "the second at one location",
            "the last"
        ]
    );
    assert_eq!(stored[0]["note"], "hm");
    assert_eq!(stored[2]["color"], "blue");
    assert_eq!(stored[2]["position"], 467);
    assert_eq!(stored[2]["source"], "kindle");
    assert_eq!(stored[2]["document_id"], book["id"]);
}

#[tokio::test]
async fn reading_the_same_book_again_changes_nothing() {
    let (_server, alice) = alice().await;
    let marks = [mark(1, "one"), with(mark(2, "two"), json!({"note": "n"}))];
    let first = send(&alice, &marks).await;
    let cursor = alice.get("/sync").await.json["cursor"].as_i64().unwrap();
    let again = send(&alice, &marks).await;
    assert_eq!(counts(&again), [0, 0, 2, 0]);
    assert_eq!(first.json["document"], again.json["document"]);
    let sync = alice.get(&format!("/sync?cursor={cursor}")).await.json;
    assert_eq!(sync["changes"], json!([]));
    assert_eq!(sync["cursor"], cursor);
}

#[tokio::test]
async fn what_is_new_or_changed_in_kindle_arrives_and_what_is_gone_there_stays() {
    let (_server, alice) = alice().await;
    let before = [
        mark(1, "gone from Kindle later"),
        with(mark(2, "a quote"), json!({"note": "first thought"})),
    ];
    send(&alice, &before).await;
    let after = [
        with(
            mark(2, "a longer quote"),
            json!({"note": "second thought", "color": "pink"}),
        ),
        mark(3, "new"),
    ];
    assert_eq!(counts(&send(&alice, &after).await), [1, 1, 0, 0]);
    let stored = highlights(&alice).await;
    assert_eq!(stored.len(), 3);
    assert_eq!(stored[0]["quote"], "gone from Kindle later");
    assert_eq!(stored[1]["quote"], "a longer quote");
    assert_eq!(stored[1]["note"], "second thought");
    assert_eq!(stored[1]["color"], "pink");
    assert_eq!(counts(&send(&alice, &after).await), [0, 0, 2, 0]);
}

#[tokio::test]
async fn an_edit_made_here_survives_every_refresh() {
    let (_server, alice) = alice().await;
    let marks = [with(mark(1, "a quote"), json!({"note": "from Kindle"}))];
    send(&alice, &marks).await;
    let highlight = only(&alice).await;
    edit(
        &alice,
        &highlight,
        json!({"note": "mine", "note_was": "from Kindle", "color": "green", "tags": ["sea"]}),
    )
    .await;
    let mine = only(&alice).await;
    assert_eq!(counts(&send(&alice, &marks).await), [0, 0, 1, 0]);
    assert_eq!(only(&alice).await, mine);

    let changed = [with(
        mark(1, "a quote"),
        json!({"note": "from Kindle, later", "color": "blue"}),
    )];
    send(&alice, &changed).await;
    let both = only(&alice).await;
    assert_eq!(both["note"], "mine\n\nfrom Kindle, later");
    assert_eq!(both["color"], "green");
    assert_eq!(both["tags"], json!(["sea"]));
    assert_eq!(counts(&send(&alice, &changed).await), [0, 0, 1, 0]);

    let more = [with(
        mark(1, "a quote"),
        json!({"note": "again", "color": "pink"}),
    )];
    send(&alice, &more).await;
    let last = only(&alice).await;
    assert_eq!(
        last["note"], "mine\n\nagain",
        "Kindle's own part follows Kindle"
    );
    assert_eq!(last["color"], "green");
}

#[tokio::test]
async fn a_note_cleared_here_stays_cleared_until_kindle_has_a_new_one() {
    let (_server, alice) = alice().await;
    let marks = [with(mark(1, "a quote"), json!({"note": "from Kindle"}))];
    send(&alice, &marks).await;
    let highlight = only(&alice).await;
    edit(
        &alice,
        &highlight,
        json!({"note": "", "note_was": "from Kindle"}),
    )
    .await;
    send(&alice, &marks).await;
    assert_eq!(only(&alice).await["note"], "");
    send(&alice, &[with(mark(1, "a quote"), json!({"note": "new"}))]).await;
    assert_eq!(only(&alice).await["note"], "new");
}

#[tokio::test]
async fn a_highlight_deleted_here_never_comes_back() {
    let (_server, alice) = alice().await;
    send(&alice, &[mark(1, "one"), mark(2, "two")]).await;
    let id = highlights(&alice).await[0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    alice.delete(&format!("/highlights/{id}")).await;
    let changed = with(mark(1, "one, changed"), json!({"note": "new"}));
    let reply = send(&alice, &[changed, mark(2, "two")]).await;
    assert_eq!(counts(&reply), [0, 0, 1, 1]);
    assert_eq!(only(&alice).await["quote"], "two");
}

#[tokio::test]
async fn a_book_deleted_here_never_comes_back_and_the_list_says_so() {
    let (_server, alice) = alice().await;
    let book = send(&alice, &[mark(1, "one")]).await.json["document"].clone();
    let listed = alice.get("/kindle/books").await.json;
    assert_eq!(listed["books"][0]["asin"], "B0MOBY");
    assert_eq!(listed["books"][0]["document_id"], book["id"]);
    assert_eq!(listed["books"][0]["marker"], "May 13");
    assert!(listed["books"][0]["read_at"].is_i64());

    let path = format!("/documents/{}", book["id"].as_str().unwrap());
    alice.delete(&path).await;
    let reply = send(&alice, &[mark(1, "one"), mark(2, "two")]).await;
    assert_eq!(counts(&reply), [0, 0, 0, 2]);
    assert_eq!(reply.json["document"], Value::Null);
    assert_eq!(highlights(&alice).await, Vec::<Value>::new());
    let listed = alice.get("/kindle/books").await.json;
    assert_eq!(listed["books"][0]["document_id"], Value::Null);
}

#[tokio::test]
async fn a_page_that_shows_less_than_before_takes_nothing_away() {
    let (_server, alice) = alice().await;
    let whole = with(mark(1, "Call me Ishmael."), json!({"note": "n"}));
    send(&alice, &[whole, mark(2, "two")]).await;
    let before = highlights(&alice).await;
    let cut = with(
        mark(1, "Call me…"),
        json!({"truncated": true, "color": null}),
    );
    let hidden = with(
        mark(1, ""),
        json!({"truncated": true, "note": "n", "position": null}),
    );
    for less in [vec![cut], vec![hidden], vec![]] {
        let mut body = moby(&less);
        body["author"] = Value::Null;
        body["cover_url"] = Value::Null;
        let reply = alice.put(MOBY, &body).await;
        assert_eq!(reply.json["updated"], 0, "{less:?}");
        assert_eq!(reply.json["document"]["author"], "Herman Melville");
        assert!(reply.json["document"]["image_url"].is_string());
        assert_eq!(highlights(&alice).await, before);
    }
}

#[tokio::test]
async fn a_cut_quote_gives_way_to_the_whole_one() {
    let (_server, alice) = alice().await;
    send(
        &alice,
        &[with(mark(1, "Call me…"), json!({"truncated": true}))],
    )
    .await;
    send(&alice, &[mark(1, "Call me Ishmael.")]).await;
    assert_eq!(only(&alice).await["quote"], "Call me Ishmael.");
}

#[tokio::test]
async fn a_note_without_a_highlight_is_kept_with_an_empty_quote() {
    let (_server, alice) = alice().await;
    let note = with(mark(1, ""), json!({"note": "on its own", "color": null}));
    assert_eq!(
        counts(&send(&alice, std::slice::from_ref(&note)).await),
        [1, 0, 0, 0]
    );
    let stored = only(&alice).await;
    assert_eq!(stored["quote"], "");
    assert_eq!(stored["note"], "on its own");
    assert_eq!(counts(&send(&alice, &[note]).await), [0, 0, 1, 0]);
}

#[tokio::test]
async fn a_book_in_several_requests_is_marked_as_read_only_by_the_one_that_says_so() {
    let (_server, alice) = alice().await;
    let mut part = moby(&[mark(1, "one")]);
    part["marker"] = Value::Null;
    alice.put(MOBY, &part).await;
    let listed = alice.get("/kindle/books").await.json;
    assert_eq!(listed["books"][0]["marker"], Value::Null);
    assert_eq!(listed["books"][0]["read_at"], Value::Null);
    send(&alice, &[mark(2, "two")]).await;
    assert_eq!(highlights(&alice).await.len(), 2);
    let listed = alice.get("/kindle/books").await.json;
    assert_eq!(listed["books"][0]["marker"], "May 13");
}

#[tokio::test]
async fn search_finds_a_book_by_title_and_author_and_its_highlights_by_quote_and_note() {
    let (_server, alice) = alice().await;
    let marks = [with(mark(1, "the whale"), json!({"note": "leviathan"}))];
    send(&alice, &marks).await;
    let find = async |words: &str| -> Vec<String> {
        let found = alice.get(&with_query("/search", &[("q", words)])).await;
        let hits = found.json["hits"].as_array().unwrap().clone();
        hits.iter()
            .map(|hit| hit["type"].as_str().unwrap().to_owned())
            .collect()
    };
    assert_eq!(find("moby").await, ["document"]);
    assert_eq!(find("herman melville").await, ["document"]);
    assert_eq!(find("whale").await, ["highlight"]);
    assert_eq!(find("leviathan").await, ["highlight"]);

    let mut renamed = moby(&marks);
    renamed["title"] = json!("The Whale, annotated");
    alice.put(MOBY, &renamed).await;
    assert_eq!(find("moby").await, Vec::<String>::new());
    assert_eq!(find("annotated").await, ["document"]);
}

#[tokio::test]
async fn two_people_with_the_same_book_each_have_their_own() {
    let (server, alice) = alice().await;
    let bob = server.member(&alice, "bob").await;
    send(&alice, &[mark(1, "one")]).await;
    let mine = alice.get("/sync").await.json;
    assert_eq!(bob.get("/kindle/books").await.json["books"], json!([]));

    let theirs = send(&bob, &[mark(1, "one, read by bob")]).await;
    assert_eq!(counts(&theirs), [1, 0, 0, 0]);
    let id = theirs.json["document"]["id"].as_str().unwrap().to_owned();
    bob.delete(&format!("/documents/{id}")).await;
    assert_eq!(alice.get("/sync").await.json, mine);
    assert_eq!(only(&alice).await["quote"], "one");
}

/// A device gives back what an older backup lost, before Kindle is read again.
#[tokio::test]
async fn a_highlight_that_a_device_gave_back_after_a_restore_is_not_doubled() {
    let (mut server, alice) = alice().await;
    send(&alice, &[]).await;
    let database = server.stop().await;
    let backup = database.with_extension("backup");
    std::fs::copy(&database, &backup).unwrap();
    server.restart().await;
    let alice = server.rejoin(&alice);
    let marks = [with(mark(1, "a quote"), json!({"note": "from Kindle"}))];
    send(&alice, &marks).await;
    let lost = only(&alice).await;

    server.stop().await;
    std::fs::copy(&backup, &database).unwrap();
    server.restart().await;
    let alice = server.rejoin(&alice);
    assert_eq!(highlights(&alice).await, Vec::<Value>::new());
    let given = json!({
        "document_id": lost["document_id"], "quote": lost["quote"], "note": "mine",
        "tags": ["sea"], "at": now_ms(),
    });
    let path = format!("/highlights/{}", lost["id"].as_str().unwrap());
    assert_eq!(alice.put(&path, &given).await.status, StatusCode::CREATED);

    assert_eq!(counts(&send(&alice, &marks).await), [0, 1, 0, 0]);
    let kept = only(&alice).await;
    assert_eq!(kept["source"], "kindle");
    assert_eq!(kept["position"], 1);
    assert_eq!(kept["note"], "mine");
    assert_eq!(kept["tags"], json!(["sea"]));
    assert_eq!(counts(&send(&alice, &marks).await), [0, 0, 1, 0]);
}

#[tokio::test]
async fn a_malformed_book_is_refused_whole() {
    let (_server, alice) = alice().await;
    let fine = mark(1, "fine");
    let too_many: Vec<Value> = (0..201).map(|place| mark(place, "x")).collect();
    let cases = [
        ("no title", with(moby(&[]), json!({"title": " "}))),
        ("too many", moby(&too_many)),
        ("nothing in it", moby(&[fine.clone(), mark(2, " ")])),
        (
            "no id",
            moby(&[fine.clone(), with(mark(2, "x"), json!({"external_id": ""}))]),
        ),
        (
            "before the book",
            moby(&[fine.clone(), with(mark(2, "x"), json!({"offset": -1}))]),
        ),
        (
            "past any book",
            moby(&[
                fine.clone(),
                with(mark(2, "x"), json!({"offset": 1_i64 << 48})),
            ]),
        ),
        (
            "an unknown color",
            moby(&[fine, with(mark(2, "x"), json!({"color": "orange"}))]),
        ),
    ];
    for (name, body) in cases {
        let reply = alice.put(MOBY, &body).await;
        assert_eq!(reply.status, StatusCode::BAD_REQUEST, "{name}");
        assert_eq!(reply.error_code(), "invalid", "{name}");
    }
    assert_eq!(alice.get("/kindle/books").await.json["books"], json!([]));
    assert_eq!(highlights(&alice).await, Vec::<Value>::new());
}

#[tokio::test]
async fn a_cover_that_is_no_web_address_is_left_out() {
    let (_server, alice) = alice().await;
    let body = with(moby(&[]), json!({"cover_url": "javascript:alert(1)"}));
    let reply = alice.put(MOBY, &body).await;
    assert_eq!(reply.json["document"]["image_url"], Value::Null);
}

#[tokio::test]
async fn ids_are_those_of_a_client_so_a_device_can_give_them_back() {
    let (_server, alice) = alice().await;
    send(&alice, &[mark(1, "one")]).await;
    let id: Uuid = only(&alice).await["id"].as_str().unwrap().parse().unwrap();
    assert_eq!(id.get_version_num(), 7);
}

#[tokio::test]
async fn a_color_follows_kindle_until_someone_here_picks_one_even_the_same() {
    let (_server, alice) = alice().await;
    send(&alice, &[with(mark(1, "a"), json!({"color": null}))]).await;
    send(&alice, &[with(mark(1, "a"), json!({"color": "blue"}))]).await;
    assert_eq!(only(&alice).await["color"], "blue");

    edit(&alice, &only(&alice).await, json!({"color": "pink"})).await;
    send(&alice, &[with(mark(1, "a"), json!({"color": "pink"}))]).await;
    send(&alice, &[with(mark(1, "a"), json!({"color": "green"}))]).await;
    assert_eq!(only(&alice).await["color"], "pink");
}

#[tokio::test]
async fn a_blank_quote_or_note_replaces_nothing() {
    let (_server, alice) = alice().await;
    send(&alice, &[with(mark(1, "words"), json!({"note": "n"}))]).await;
    send(&alice, &[with(mark(1, " "), json!({"note": "n"}))]).await;
    let reply = send(&alice, &[with(mark(1, "words"), json!({"note": " "}))]).await;
    assert_eq!(counts(&reply), [0, 0, 1, 0]);
    assert_eq!(only(&alice).await["quote"], "words");
    assert_eq!(only(&alice).await["note"], "n");
}

#[tokio::test]
async fn a_book_that_a_restored_backup_lost_comes_back_from_a_device_with_all_that_was_done_here() {
    let (mut server, alice) = alice().await;
    let database = server.stop().await;
    let backup = database.with_extension("backup");
    std::fs::copy(&database, &backup).unwrap();
    server.restart().await;
    let alice = server.rejoin(&alice);
    let marks = [
        with(mark(1, "words"), json!({"note": "from Kindle"})),
        with(mark(2, ""), json!({"note": "alone"})),
    ];
    let book = send(&alice, &marks).await.json["document"].clone();
    let lost = highlights(&alice).await;

    server.stop().await;
    std::fs::copy(&backup, &database).unwrap();
    server.restart().await;
    let alice = server.rejoin(&alice);
    let give = async |highlight: &Value, note: &str| {
        let path = format!("/highlights/{}", highlight["id"].as_str().unwrap());
        let body = json!({
            "document_id": book["id"], "quote": highlight["quote"], "note": note,
            "color": "pink", "tags": ["mine"], "at": now_ms(),
        });
        alice.put(&path, &body).await.status
    };
    assert_eq!(give(&lost[0], "my own").await, StatusCode::NOT_FOUND);
    let path = format!("/books/{}", book["id"].as_str().unwrap());
    let body = json!({
        "title": book["title"], "author": book["author"], "tags": ["sea"], "at": book["sort_at"],
    });
    assert_eq!(alice.put(&path, &body).await.status, StatusCode::CREATED);
    assert_eq!(alice.put(&path, &body).await.status, StatusCode::OK);
    assert_eq!(give(&lost[0], "my own").await, StatusCode::CREATED);
    assert_eq!(give(&lost[1], "").await, StatusCode::CREATED);
    let hits = alice.get("/search?q=melville").await.json;
    assert_eq!(hits["hits"].as_array().unwrap().len(), 1);

    for _ in 0..2 {
        let reply = send(&alice, &marks).await;
        assert_eq!(reply.json["added"], 0);
        assert_eq!(reply.json["document"]["id"], book["id"]);
        assert_eq!(reply.json["document"]["tags"], json!(["sea"]));
        assert_eq!(reply.json["document"]["image_url"], book["image_url"]);
    }
    let all = highlights(&alice).await;
    assert_eq!(all.len(), 2);
    assert_eq!(all[0]["note"], "my own");
    for highlight in &all {
        assert_eq!(highlight["color"], "pink");
        assert_eq!(highlight["tags"], json!(["mine"]));
    }
    let listed = alice.get("/kindle/books").await.json;
    assert_eq!(listed["books"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn a_book_that_was_deleted_is_not_given_back() {
    let (_server, alice) = alice().await;
    let book = send(&alice, &[]).await.json["document"].clone();
    let id = book["id"].as_str().unwrap();
    alice.delete(&format!("/documents/{id}")).await;
    let reply = alice
        .put(&format!("/books/{id}"), &json!({"title": "again", "at": 1}))
        .await;
    assert_eq!(reply.status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn a_device_that_comes_after_kindle_was_read_again_gives_back_only_what_nobody_touched() {
    let (_server, alice) = alice().await;
    let marks = [with(mark(1, "words"), json!({"note": "from Kindle"}))];
    let book = send(&alice, &marks).await.json["document"].clone();
    let row = only(&alice).await;
    let book_path = format!("/books/{}", book["id"].as_str().unwrap());
    let row_path = format!("/highlights/{}", row["id"].as_str().unwrap());
    let give = async |note: &str, color: &str, tags: Value| {
        let body = json!({
            "document_id": book["id"], "quote": "words", "note": note, "color": color,
            "tags": tags, "at": row["highlighted_at"],
        });
        let reply = alice.put(&row_path, &body).await;
        assert_eq!(reply.status, StatusCode::OK, "{}", reply.json);
        let shelf = json!({"title": "x", "tags": tags, "at": 1});
        assert_eq!(alice.put(&book_path, &shelf).await.status, StatusCode::OK);
        only(&alice).await
    };
    assert_eq!(give(" ", "yellow", json!([])).await, row, "nothing to give");

    let mine = give("mine", "pink", json!(["sea"])).await;
    assert_eq!(mine["note"], "mine");
    assert_eq!(mine["color"], "pink");
    assert_eq!(mine["tags"], json!(["sea"]));
    let listed = alice.get("/documents").await.json["documents"][0].clone();
    assert_eq!(listed["tags"], json!(["sea"]));
    assert_eq!(listed["title"], "Moby Dick");

    assert_eq!(give("older", "blue", json!(["old"])).await, mine);
    assert_eq!(alice.get("/documents").await.json["documents"][0], listed);
    let blue = [with(marks[0].clone(), json!({"color": "blue"}))];
    assert_eq!(counts(&send(&alice, &blue).await), [0, 0, 1, 0]);
    assert_eq!(only(&alice).await, mine);
}

#[tokio::test]
async fn tags_and_notes_that_were_cleared_here_are_not_brought_back_by_a_device() {
    let (_server, alice) = alice().await;
    let book = send(&alice, &[with(mark(1, "words"), json!({"note": "n"}))])
        .await
        .json["document"]
        .clone();
    let row = only(&alice).await;
    edit(&alice, &row, json!({"note": "", "tags": ["a"]})).await;
    edit(&alice, &row, json!({"tags": []})).await;
    let body = json!({
        "document_id": book["id"], "quote": "words", "note": "older", "tags": ["a"], "at": 1,
    });
    let path = format!("/highlights/{}", row["id"].as_str().unwrap());
    alice.put(&path, &body).await;
    let kept = only(&alice).await;
    assert_eq!(kept["note"], "");
    assert_eq!(kept["tags"], json!([]));
}
