use doppio_server::api::types::Location;
use doppio_server::now_ms;
use doppio_server::test_support::{Account, TestServer, add_saved_document, with_query};
use serde_json::{Value, json};
use uuid::Uuid;

async fn search(account: &Account, q: &str) -> Value {
    let reply = account.get(&with_query("/search", &[("q", q)])).await;
    assert_eq!(
        reply.status, 200,
        "search for {q:?} answered {}: {}",
        reply.status, reply.json
    );
    reply.json
}

fn titles(results: &Value) -> Vec<String> {
    results["hits"]
        .as_array()
        .unwrap()
        .iter()
        .map(|hit| match hit["type"].as_str().unwrap() {
            "document" => hit["document"]["title"].as_str().unwrap().to_owned(),
            _ => format!("highlight:{}", hit["highlight"]["quote"].as_str().unwrap()),
        })
        .collect()
}

#[tokio::test]
async fn search_finds_documents_by_title_and_body_with_stemming_and_a_prefix_on_the_last_word() {
    let server = TestServer::start().await;
    let alice = server.admin("alice").await;
    add_saved_document(
        &server.store(),
        alice.id,
        "Gardening",
        "tomatoes need sunshine and regular watering",
        Location::Inbox,
    )
    .await;
    add_saved_document(
        &server.store(),
        alice.id,
        "Cooking",
        "pasta with garlic",
        Location::Inbox,
    )
    .await;

    assert_eq!(
        titles(&search(&alice, "tomato").await),
        ["Gardening"],
        "stemming"
    );
    assert_eq!(
        titles(&search(&alice, "regular wat").await),
        ["Gardening"],
        "prefix on the last word"
    );
    assert_eq!(
        titles(&search(&alice, "garlic pasta").await),
        ["Cooking"],
        "every word must match"
    );
    assert_eq!(
        titles(&search(&alice, "garlic tomatoes").await),
        Vec::<String>::new()
    );
    assert_eq!(
        titles(&search(&alice, "COOKING").await),
        ["Cooking"],
        "case does not matter"
    );
    assert_eq!(
        titles(&search(&alice, "wat regular").await),
        Vec::<String>::new(),
        "only the last word is a prefix"
    );
}

#[tokio::test]
async fn a_title_match_ranks_above_a_body_match() {
    let server = TestServer::start().await;
    let alice = server.admin("alice").await;
    add_saved_document(
        &server.store(),
        alice.id,
        "A day at the zoo",
        "we saw a zebra and then another zebra",
        Location::Inbox,
    )
    .await;
    add_saved_document(
        &server.store(),
        alice.id,
        "Zebra",
        "an animal with stripes",
        Location::Inbox,
    )
    .await;
    assert_eq!(
        titles(&search(&alice, "zebra").await),
        ["Zebra", "A day at the zoo"]
    );
}

#[tokio::test]
async fn a_search_scope_applies_before_the_page_limit_and_never_crosses_accounts() {
    let server = TestServer::start().await;
    let alice = server.admin("alice").await;
    let bob = server.member(&alice, "bob").await;
    let (doc, _) = add_saved_document(
        &server.store(),
        alice.id,
        "Dunes",
        "wind across sand",
        Location::Inbox,
    )
    .await;
    let id = Uuid::now_v7();
    let mark = json!({"document_id": doc, "quote": "wind", "note": "across sand", "at": now_ms()});
    alice.put(&format!("/highlights/{id}"), &mark).await;

    for (term, scope, expected) in [
        ("wind", "articles", "Dunes"),
        ("sand", "highlights", "highlight:wind"),
    ] {
        let combined = format!("/search?q={term}&limit=1");
        assert_ne!(titles(&alice.get(&combined).await.json), [expected]);
        let path = format!("{combined}&scope={scope}");
        assert_eq!(titles(&alice.get(&path).await.json), [expected]);
        assert_eq!(bob.get(&path).await.json["hits"], json!([]));
    }
    assert_eq!(alice.get("/search?q=wind&scope=unknown").await.status, 400);
}

#[tokio::test]
async fn documents_win_tied_scores_and_a_short_highlight_page_leaves_room_for_articles() {
    let server = TestServer::start().await;
    let alice = server.admin("alice").await;
    let (doc, _) = add_saved_document(
        &server.store(),
        alice.id,
        "Dunes",
        "wind across sand",
        Location::Inbox,
    )
    .await;
    let id = Uuid::now_v7();
    let mark = json!({"document_id": doc, "quote": "wind", "note": "across sand", "at": now_ms()});
    alice.put(&format!("/highlights/{id}"), &mark).await;
    let first = |q: &str| format!("/search?q={q}&limit=1");
    // Each index has one row. The body and note give "sand" identical weight.
    assert_eq!(titles(&alice.get(&first("sand")).await.json), ["Dunes"]);
    assert_eq!(
        titles(&search(&alice, "sand").await),
        ["Dunes", "highlight:wind"]
    );
    assert_eq!(
        titles(&alice.get(&first("wind")).await.json),
        ["highlight:wind"]
    );
    assert_eq!(
        titles(&search(&alice, "wind").await),
        ["highlight:wind", "Dunes"]
    );
}

#[tokio::test]
async fn snippets_are_plain_parts_with_the_matches_marked_and_no_html() {
    let server = TestServer::start().await;
    let alice = server.admin("alice").await;
    add_saved_document(
        &server.store(),
        alice.id,
        "Doc",
        "<b>bold</b> claims about the quokka at the zoo",
        Location::Inbox,
    )
    .await;
    let results = search(&alice, "quokka").await;
    let parts = results["hits"][0]["snippet"].as_array().unwrap();
    let matched: Vec<&str> = parts
        .iter()
        .filter(|p| p["matched"] == true)
        .map(|p| p["text"].as_str().unwrap())
        .collect();
    assert_eq!(matched, ["quokka"]);
    let joined: String = parts.iter().map(|p| p["text"].as_str().unwrap()).collect();
    assert!(joined.contains("claims about the quokka"));
    assert!(
        !joined.contains('\u{1}') && !joined.contains('\u{2}'),
        "no marker leaks"
    );
}

#[tokio::test]
async fn highlights_are_searchable_by_quote_and_note_and_carry_their_documents_title() {
    let server = TestServer::start().await;
    let alice = server.admin("alice").await;
    let (doc, _) = add_saved_document(
        &server.store(),
        alice.id,
        "Birds",
        "the heron stood still in the reeds",
        Location::Inbox,
    )
    .await;
    let id = Uuid::now_v7();
    alice
        .put(&format!("/highlights/{id}"), &json!({"document_id": doc, "quote": "heron stood still", "note": "patience is a virtue", "at": now_ms() - 5}))
        .await;
    let by_quote = search(&alice, "heron").await;
    assert!(titles(&by_quote).contains(&"highlight:heron stood still".to_owned()));
    let hit = by_quote["hits"]
        .as_array()
        .unwrap()
        .iter()
        .find(|h| h["type"] == "highlight")
        .unwrap();
    assert_eq!(hit["document_title"], "Birds");

    let by_note = search(&alice, "virtue").await;
    assert_eq!(titles(&by_note), ["highlight:heron stood still"]);

    alice
        .patch(
            &format!("/highlights/{id}"),
            &json!({"note": "changed entirely", "at": now_ms()}),
        )
        .await;
    assert_eq!(
        titles(&search(&alice, "virtue").await),
        Vec::<String>::new(),
        "an edited note leaves the index"
    );
    assert_eq!(
        titles(&search(&alice, "entirely").await),
        ["highlight:heron stood still"]
    );
}

#[tokio::test]
async fn deleted_documents_and_highlights_do_not_turn_up() {
    let server = TestServer::start().await;
    let alice = server.admin("alice").await;
    let (doc, _) = add_saved_document(
        &server.store(),
        alice.id,
        "Ephemeral",
        "a passing thought about marmalade",
        Location::Inbox,
    )
    .await;
    let id = Uuid::now_v7();
    alice
        .put(
            &format!("/highlights/{id}"),
            &json!({"document_id": doc, "quote": "marmalade", "at": now_ms() - 5}),
        )
        .await;
    assert_eq!(
        search(&alice, "marmalade").await["hits"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    alice.delete(&format!("/documents/{doc}")).await;
    assert_eq!(search(&alice, "marmalade").await["hits"], json!([]));
}

#[tokio::test]
async fn one_user_never_finds_another_users_text() {
    let server = TestServer::start().await;
    let alice = server.admin("alice").await;
    let bob = server.member(&alice, "bob").await;
    let (doc, _) = add_saved_document(
        &server.store(),
        alice.id,
        "Private",
        "alice's secret pomegranate recipe",
        Location::Inbox,
    )
    .await;
    alice
        .put(
            &format!("/highlights/{}", Uuid::now_v7()),
            &json!({"document_id": doc, "quote": "pomegranate recipe", "at": 1}),
        )
        .await;
    assert_eq!(search(&bob, "pomegranate").await["hits"], json!([]));
    assert_eq!(
        search(&alice, "pomegranate").await["hits"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
}

#[tokio::test]
async fn no_string_a_person_can_type_is_a_search_syntax_error() {
    let server = TestServer::start().await;
    let alice = server.admin("alice").await;
    add_saved_document(
        &server.store(),
        alice.id,
        "Plain",
        "ordinary words live here",
        Location::Inbox,
    )
    .await;
    let hostile = [
        "\"",
        "\"\"",
        "\"unterminated",
        "*",
        "**",
        "ordinary*",
        "ordinary AND",
        "OR",
        "NOT",
        "AND OR NOT",
        "NEAR(",
        "NEAR(a b, 5)",
        "(",
        ")",
        "((ordinary)",
        "title:ordinary",
        "text:",
        "{title text}:x",
        "-ordinary",
        "^ordinary",
        "ordinary +",
        "a:b:c",
        "'",
        "'; DROP TABLE documents;--",
        "\\",
        "%00",
        "\u{0}",
        "\u{1}\u{2}",
        "ordinary\u{0}words",
        "🙂",
        "日本語",
        "   ",
        "",
        "?",
        "ordinary - words",
        "col1 col2 col3 col4 col5 col6 col7 col8 col9 col10 col11 col12 col13 col14",
    ];
    for query in hostile {
        search(&alice, query).await;
    }
    let long = "word ".repeat(5000);
    search(&alice, &long).await;
    assert_eq!(titles(&search(&alice, "ordinary words").await), ["Plain"]);
    assert_eq!(search(&alice, "\"").await["hits"], json!([]));
}

#[tokio::test]
async fn the_limit_is_honored_and_clamped() {
    let server = TestServer::start().await;
    let alice = server.admin("alice").await;
    for n in 0..5 {
        add_saved_document(
            &server.store(),
            alice.id,
            &format!("Doc {n}"),
            "shared needle words",
            Location::Inbox,
        )
        .await;
    }
    let limited = alice
        .get(&with_query("/search", &[("q", "needle"), ("limit", "2")]))
        .await;
    assert_eq!(limited.json["hits"].as_array().unwrap().len(), 2);
    let zero = alice
        .get(&with_query("/search", &[("q", "needle"), ("limit", "0")]))
        .await;
    assert_eq!(zero.json["hits"].as_array().unwrap().len(), 1);
    assert_eq!(alice.get("/search").await.status, 400, "q is required");
}

#[tokio::test]
async fn matches_that_are_not_a_persons_own_do_not_push_theirs_out() {
    let server = TestServer::start().await;
    let alice = server.admin("alice").await;
    let bob = server.member(&alice, "bob").await;
    let (mine, _) = add_saved_document(
        &server.store(),
        bob.id,
        "Mine",
        "one cup of coffee",
        Location::Inbox,
    )
    .await;
    bob.put(
        &format!("/highlights/{}", Uuid::now_v7()),
        &json!({"document_id": mine, "quote": "cup of coffee", "at": now_ms()}),
    )
    .await;
    let hers = 6000;
    server.sql(&format!(
        "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < {hers})
         INSERT INTO contents (title, html, text, word_count, created_at)
             SELECT 'Hers', '', 'more coffee', 2, 1 FROM n;"
    ));
    assert_eq!(
        titles(&search(&bob, "coffee").await),
        ["highlight:cup of coffee", "Mine"]
    );
    assert!(titles(&search(&alice, "coffee").await).is_empty());
}

#[tokio::test]
async fn tied_matches_keep_their_own_snippets_across_another_readers_rows() {
    let server = TestServer::start().await;
    let alice = server.admin("alice").await;
    let bob = server.member(&alice, "bob").await;
    for (reader, title) in [(&alice, "First"), (&bob, "Private"), (&alice, "Last")] {
        let (document, _) = add_saved_document(
            &server.store(),
            reader.id,
            title,
            &format!("{title} railway journey"),
            Location::Inbox,
        )
        .await;
        reader
            .put(
                &format!("/highlights/{}", Uuid::now_v7()),
                &json!({"document_id": document, "quote": format!("{title} platform"), "at": now_ms()}),
            )
            .await;
    }

    for query in ["railw", "platf"] {
        let results = search(&alice, query).await;
        let hits = results["hits"].as_array().unwrap();
        assert_eq!(hits.len(), 2);
        for (hit, title) in hits.iter().zip(["Last", "First"]) {
            let (name, word) = match hit["type"].as_str().unwrap() {
                "document" => (&hit["document"]["title"], "railway"),
                "highlight" => (&hit["document_title"], "platform"),
                other => panic!("unexpected hit {other}"),
            };
            assert_eq!(name, title);
            assert_eq!(hit["snippet"][0]["text"], format!("{title} "));
            assert_eq!(hit["snippet"][1], json!({"text": word, "matched": true}));
        }
    }
}
