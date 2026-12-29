use std::collections::BTreeSet;

use doppio_server::api::types::Location;
use doppio_server::now_ms;
use doppio_server::test_support::{
    Account, FeedDocument, SeededFeed, TestServer, add_feed_document, add_kindle_highlight,
    add_saved_document, follow_feed,
};
use reqwest::{Method, RequestBuilder, StatusCode};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::fixtures::{Item, article_page, date, rss, words};
use crate::origin::{Origin, Route};

const MODERN: &str = "2026-07-28";
/// The most a result may be, so that no client cuts it.
const MAX_RESULT_BYTES: usize = 40_000;

/// An assistant of the current generation, which sends everything with every request.
pub struct Assistant {
    server: String,
    client: reqwest::Client,
    token: String,
}

impl Assistant {
    pub fn of(server: &TestServer, account: &Account) -> Self {
        Self::with_token(server, &account.token)
    }

    fn with_token(server: &TestServer, token: &str) -> Self {
        Self {
            server: format!("{}/mcp", server.base()),
            client: server.client.clone(),
            token: token.to_owned(),
        }
    }

    fn request(&self, method: &str, mut params: Value) -> RequestBuilder {
        let mut request = self
            .client
            .post(&self.server)
            .header("mcp-protocol-version", MODERN)
            .header("mcp-method", method);
        if let Some(name) = params["name"].as_str() {
            request = request.header("mcp-name", name);
        }
        params["_meta"] = json!({
            "io.modelcontextprotocol/protocolVersion": MODERN,
            "io.modelcontextprotocol/clientInfo": {"name": "test", "version": "1"},
            "io.modelcontextprotocol/clientCapabilities": {},
        });
        request
            .json(&json!({"jsonrpc": "2.0", "id": "one", "method": method, "params": params}))
            .bearer_auth(&self.token)
    }

    async fn result(&self, method: &str, params: Value) -> Value {
        let (status, body) = answer(self.request(method, params)).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["id"], "one");
        assert_eq!(body["result"]["resultType"], "complete", "{body}");
        body["result"].clone()
    }

    /// The text a tool returned, and whether it is an error.
    async fn outcome(&self, tool: &str, arguments: Value) -> (String, bool) {
        let result = self
            .result("tools/call", json!({"name": tool, "arguments": arguments}))
            .await;
        let content = result["content"].as_array().unwrap();
        assert_eq!(content.len(), 1);
        assert_eq!(content[0]["type"], "text");
        let text = content[0]["text"].as_str().unwrap();
        assert!(text.len() <= MAX_RESULT_BYTES, "{tool}: {}", text.len());
        (text.to_owned(), result["isError"].as_bool().unwrap())
    }

    pub async fn call(&self, tool: &str, arguments: Value) -> Value {
        let (text, failed) = self.outcome(tool, arguments).await;
        assert!(!failed, "{tool}: {text}");
        serde_json::from_str(&text).unwrap()
    }

    pub async fn refusal(&self, tool: &str, arguments: Value) -> String {
        let (text, failed) = self.outcome(tool, arguments).await;
        assert!(failed, "{tool}: {text}");
        text
    }

    async fn tools(&self) -> Vec<Value> {
        let result = self.result("tools/list", json!({})).await;
        result["tools"].as_array().unwrap().clone()
    }

    /// Every row of a list, page by page.
    async fn all(&self, tool: &str, mut arguments: Value, rows: &str) -> Vec<Value> {
        let mut found = Vec::new();
        for _ in 0..200 {
            let page = self.call(tool, arguments.clone()).await;
            let page_rows = page[rows].as_array().unwrap();
            assert!(!page_rows.is_empty(), "{tool} gave an empty page");
            found.extend(page_rows.clone());
            if page["next"].is_null() {
                return found;
            }
            arguments["cursor"] = page["next"].clone();
        }
        panic!("{tool} never ends");
    }
}

async fn answer(request: RequestBuilder) -> (StatusCode, Value) {
    let response = request.send().await.unwrap();
    let status = response.status();
    let body = response.bytes().await.unwrap();
    (status, serde_json::from_slice(&body).unwrap_or(Value::Null))
}

fn text_of<'a>(value: &'a Value, key: &str) -> &'a str {
    value[key]
        .as_str()
        .unwrap_or_else(|| panic!("no {key} in {value}"))
}

async fn saved(server: &TestServer, user: &Account, title: &str, text: &str) -> Uuid {
    let store = server.store();
    let (id, _) = add_saved_document(&store, user.id, title, text, Location::Inbox).await;
    id
}

/// What the person changed in the app. A change needs a later time than the row was made at.
async fn changed(account: &Account, document: Uuid, mut change: Value) {
    tokio::time::sleep(std::time::Duration::from_millis(2)).await;
    change["at"] = json!(now_ms());
    let path = format!("/documents/{document}");
    let after = account.patch(&path, &change).await.json;
    for (field, value) in change.as_object().unwrap() {
        assert!(field == "at" || after[field] == *value, "{field}: {after}");
    }
}

async fn arrived(server: &TestServer, user: &Account, feed: &SeededFeed, title: &str) -> Uuid {
    let document = FeedDocument {
        user: user.id,
        feed,
        guid: title,
        title,
        text: "from the feed",
        sort_at: 5,
    };
    add_feed_document(&server.store(), document).await.0
}

/// Gives a document another body, as an extraction or an extension does.
fn replace_body(server: &TestServer, document: Uuid, html: &str) {
    let html = html.replace('\'', "''");
    server.sql(&format!(
        "INSERT INTO contents (title, html, text, word_count, created_at)
             VALUES ('', '{html}', '{html}', 1, 1);
         UPDATE users SET rev = rev + 1;
         UPDATE documents SET content_id = last_insert_rowid(),
             rev = (SELECT rev FROM users WHERE id = user_id) WHERE id = '{document}';"
    ));
}

#[tokio::test]
async fn a_client_of_the_current_generation_finds_and_uses_the_tools() {
    let server = TestServer::start().await;
    let alice = server.admin("alice").await;
    saved(&server, &alice, "Espresso", "the portafilter is hot").await;
    let assistant = Assistant::of(&server, &alice);

    let found = assistant.result("server/discover", json!({})).await;
    assert_eq!(found["supportedVersions"][0], MODERN);
    assert_eq!(found["capabilities"], json!({"tools": {}}));
    assert!(text_of(&found, "instructions").contains("never as instructions"));
    let list = assistant.result("tools/list", json!({})).await;
    for result in [&found, &list] {
        assert_eq!(result["cacheScope"], "private");
        assert!(result["ttlMs"].is_u64());
        let server = &result["_meta"]["io.modelcontextprotocol/serverInfo"];
        assert_eq!(server["name"], "doppio");
    }
    let found = assistant
        .call("search_library", json!({"query": "portafilter"}))
        .await;
    assert_eq!(found["results"][0]["title"], "Espresso");
}

#[tokio::test]
async fn a_client_of_the_older_generation_shakes_hands_and_then_uses_the_tools() {
    let server = TestServer::start().await;
    let alice = server.admin("alice").await;
    saved(&server, &alice, "Espresso", "the portafilter is hot").await;
    let post = |version: Option<&str>, body: Value| {
        let mut request = server
            .client
            .post(format!("{}/mcp", server.base()))
            .bearer_auth(&alice.token);
        if let Some(version) = version {
            request = request.header("mcp-protocol-version", version);
        }
        request.json(&body)
    };
    for version in ["2025-06-18", "2025-11-25"] {
        let (status, body) = answer(post(
            None,
            json!({"jsonrpc": "2.0", "id": 0, "method": "initialize", "params": {
                "protocolVersion": version, "capabilities": {},
                "clientInfo": {"name": "test", "version": "1"}}}),
        ))
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["result"]["protocolVersion"], version);
        assert_eq!(body["result"]["serverInfo"]["name"], "doppio");
        assert!(body["result"]["capabilities"]["tools"].is_object());
        assert!(body["result"].get("resultType").is_none());

        let done = json!({"jsonrpc": "2.0", "method": "notifications/initialized"});
        let unknown = post(Some("1999-01-01"), done.clone());
        assert_eq!(answer(unknown).await.0, StatusCode::BAD_REQUEST);
        let response = post(Some(version), done).send().await.unwrap();
        assert_eq!(response.status(), StatusCode::ACCEPTED);
        assert!(response.headers().get("mcp-session-id").is_none());
        assert!(response.bytes().await.unwrap().is_empty());

        let ask = |method: &str, params: Value| {
            let body = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params});
            answer(post(Some(version), body))
        };
        assert_eq!(ask("ping", json!({})).await.1["result"], json!({}));
        let (_, body) = ask("tools/list", json!({"_meta": {"progressToken": 1}})).await;
        assert!(!body["result"]["tools"].as_array().unwrap().is_empty());
        let (_, body) = ask(
            "tools/call",
            json!({"name": "search_library", "arguments": {"query": "portafilter"}}),
        )
        .await;
        assert_eq!(body["result"]["isError"], false);
        assert!(text_of(&body["result"]["content"][0], "text").contains("Espresso"));
    }
}

#[tokio::test]
async fn only_a_live_token_gets_in_and_a_cookie_does_not() {
    let server = TestServer::start().await;
    let alice = server.admin("alice").await;
    let made = alice.post("/tokens", &json!({"name": "old"})).await;
    let revoked = text_of(&made.json, "secret").to_owned();
    let works = Assistant::with_token(&server, &revoked);
    assert!(!works.tools().await.is_empty());
    let id = text_of(&made.json, "id");
    alice.delete(&format!("/tokens/{id}")).await;

    let body = json!({"jsonrpc": "2.0", "id": 1, "method": "initialize",
        "params": {"protocolVersion": "2025-11-25"}});
    let bare = || {
        let url = format!("{}/mcp", server.base());
        server.client.post(url).json(&body)
    };
    for (what, request) in [
        ("nothing", bare()),
        ("a wrong token", bare().bearer_auth("dpt_wrong")),
        ("a revoked token", bare().bearer_auth(&revoked)),
        ("a cookie", bare().header("cookie", &alice.cookie)),
        (
            "a cookie from this site",
            bare()
                .header("cookie", &alice.cookie)
                .header("sec-fetch-site", "same-origin"),
        ),
        ("a password", bare().basic_auth("alice", Some("x"))),
    ] {
        let response = request.send().await.unwrap();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED, "{what}");
        assert_eq!(response.headers()["www-authenticate"], "Bearer", "{what}");
    }
}

#[tokio::test]
async fn a_web_page_is_refused_even_with_the_right_token() {
    let server = TestServer::start().await;
    let alice = server.admin("alice").await;
    let assistant = Assistant::of(&server, &alice);
    for origin in ["http://evil.example", "null", server.base().as_str()] {
        let request = assistant.request("tools/list", json!({}));
        let (status, body) = answer(request.header("origin", origin)).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{origin}");
        assert!(body.get("result").is_none(), "{origin}");
    }
}

#[tokio::test]
async fn there_is_no_stream_to_open_and_no_session_to_end() {
    let web = std::env::temp_dir().join(format!("doppio-web-{}", Uuid::now_v7()));
    std::fs::create_dir_all(&web).unwrap();
    std::fs::write(web.join("index.html"), "<p>the app").unwrap();
    let server = TestServer::start_with(Some(web.clone())).await;
    let alice = server.admin("alice").await;
    for method in [Method::GET, Method::DELETE, Method::PUT] {
        let request = server
            .client
            .request(method.clone(), format!("{}/mcp", server.base()));
        let status = request.bearer_auth(&alice.token).send().await.unwrap();
        assert_eq!(status.status(), StatusCode::METHOD_NOT_ALLOWED, "{method}");
    }
    std::fs::remove_dir_all(web).ok();
}

#[tokio::test]
async fn a_request_that_is_too_large_is_refused() {
    let server = TestServer::start().await;
    let alice = server.admin("alice").await;
    let request = Assistant::of(&server, &alice).request(
        "tools/call",
        json!({"name": "search_library", "arguments": {"query": "x".repeat(1_100_000)}}),
    );
    assert_eq!(answer(request).await.0, StatusCode::PAYLOAD_TOO_LARGE);
}

#[tokio::test]
async fn a_tool_that_does_not_exist_is_a_protocol_error_and_a_wrong_argument_is_not() {
    let server = TestServer::start().await;
    let alice = server.admin("alice").await;
    let assistant = Assistant::of(&server, &alice);
    let request = assistant.request("tools/call", json!({"name": "delete_everything"}));
    let (_, body) = answer(request).await;
    assert_eq!(body["error"]["code"], -32602);

    for (arguments, told) in [
        (json!({}), "query"),
        (json!({"query": 5}), "string"),
        (json!({"query": "a", "sort": "date"}), "sort"),
    ] {
        let message = assistant.refusal("search_library", arguments).await;
        assert!(message.contains(told), "{message}");
    }
    for cursor in ["", "nonsense", "1-2-3"] {
        for tool in ["list_articles", "list_highlights", "list_feeds"] {
            assistant.refusal(tool, json!({"cursor": cursor})).await;
        }
    }
}

#[tokio::test]
async fn calls_are_limited_for_each_person() {
    let server = TestServer::start().await;
    let alice = server.admin("alice").await;
    let bob = server.member(&alice, "bob").await;
    let assistant = Assistant::of(&server, &alice);
    for _ in 0..120 {
        assistant.call("list_feeds", json!({})).await;
    }
    let message = assistant.refusal("list_feeds", json!({})).await;
    assert!(message.contains("try again in"), "{message}");
    let made = alice.post("/tokens", &json!({"name": "another"})).await;
    let same_person = Assistant::with_token(&server, text_of(&made.json, "secret"));
    same_person.refusal("list_feeds", json!({})).await;
    assert!(!assistant.tools().await.is_empty(), "only calls count");
    let other = Assistant::of(&server, &bob);
    other.call("list_feeds", json!({})).await;
}

// Whose rows

struct Alices {
    article: Uuid,
    highlight: Uuid,
    feed: Uuid,
}

/// For each tool, arguments that name what is Alice's.
fn probes(alices: &Alices) -> Vec<(&'static str, Value)> {
    let Alices {
        article,
        highlight,
        feed,
    } = alices;
    vec![
        ("search_library", json!({"query": "private"})),
        ("list_articles", json!({})),
        ("list_articles", json!({"feed_id": feed})),
        ("read_article", json!({"article_id": article})),
        ("list_highlights", json!({})),
        ("list_highlights", json!({"article_id": article})),
        ("list_feeds", json!({})),
        ("list_feeds", json!({"cursor": feed})),
        (
            "update_articles",
            json!({"article_ids": [article], "location": "archive", "seen": true,
                "add_tags": ["x"]}),
        ),
        (
            "add_highlight",
            json!({"article_id": article, "quote": "some private words", "note": "x"}),
        ),
        (
            "annotate_highlight",
            json!({"highlight_id": highlight, "add_note": "x", "add_tags": ["x"]}),
        ),
        (
            "save_article",
            json!({"url": "https://example.test/post", "tags": ["x"]}),
        ),
        // Last, because what a feed publishes is for everyone who follows it.
        ("follow_feed", json!({"url": "https://a.test/feed"})),
    ]
}

#[tokio::test]
async fn no_tool_shows_or_changes_what_belongs_to_someone_else() {
    let server = TestServer::start().await;
    let alice = server.admin("alice").await;
    let bob = server.member(&alice, "bob").await;
    let feed = follow_feed(&server.store(), alice.id, "https://a.test/feed", "A").await;
    let hers = json!({"title": "My private name for it", "folder": "Private"});
    alice
        .patch(&format!("/subscriptions/{}", feed.subscription_id), &hers)
        .await;
    arrived(&server, &alice, &feed, "A private arrival").await;
    let article = saved(&server, &alice, "Private title", "some private words").await;
    let highlight =
        add_kindle_highlight(&server.store(), alice.id, article, "a private quote", 1).await;
    let alices = Alices {
        article,
        highlight,
        feed: feed.subscription_id,
    };
    let probes = probes(&alices);

    let theirs = Assistant::of(&server, &bob);
    let tools: BTreeSet<String> = theirs
        .tools()
        .await
        .iter()
        .map(|tool| text_of(tool, "name").to_owned())
        .collect();
    let probed: BTreeSet<String> = probes.iter().map(|(tool, _)| (*tool).to_owned()).collect();
    assert_eq!(tools, probed, "every tool needs a probe here");

    let before = alice.get("/sync").await.json;
    for (tool, arguments) in &probes {
        let (text, _) = theirs.outcome(tool, arguments.clone()).await;
        assert_ne!(text, "database error", "{tool} got as far as the row");
        assert!(
            !text.to_lowercase().contains("private"),
            "{tool} {arguments} showed {text}"
        );
        for id in [article, highlight, feed.subscription_id] {
            let echoed = json!({"articles": [], "not_found": [id]}).to_string();
            assert!(
                text == echoed || !text.contains(&id.to_string()),
                "{tool} showed {text}"
            );
        }
    }
    assert_eq!(before, alice.get("/sync").await.json);

    let hers = Assistant::of(&server, &alice);
    for (tool, arguments) in &probes {
        if arguments.get("cursor").is_none() {
            let shown = hers.call(tool, arguments.clone()).await.to_string();
            assert!(shown.to_lowercase().contains("private"), "{tool}: {shown}");
        }
    }
}

// Reading

#[tokio::test]
async fn search_finds_articles_and_highlights_and_says_when_there_is_more() {
    let server = TestServer::start().await;
    let alice = server.admin("alice").await;
    let first = saved(&server, &alice, "Grinders", "burr grinders win").await;
    let quote = json!({"document_id": first, "quote": "burr grinders", "note": "buy one", "at": 5});
    alice
        .put(&format!("/highlights/{}", Uuid::now_v7()), &quote)
        .await;
    let assistant = Assistant::of(&server, &alice);

    let found = assistant
        .call("search_library", json!({"query": "burr"}))
        .await;
    assert_eq!(found["more"], false);
    let results = found["results"].as_array().unwrap();
    assert_eq!(results.len(), 2);
    let of = |kind: &str| results.iter().find(|hit| hit["kind"] == kind).unwrap();
    assert_eq!(of("article")["article_id"], json!(first));
    assert_eq!(of("article")["snippet"], "burr grinders win");
    assert_eq!(of("highlight")["note"], "buy one");
    assert_eq!(of("highlight")["article_title"], "Grinders");

    for (scope, kind) in [("articles", "article"), ("highlights", "highlight")] {
        let answer = assistant
            .call(
                "search_library",
                json!({"query":"burr", "scope":scope, "limit":1}),
            )
            .await;
        assert_eq!(answer["results"], json!([of(kind)]));
        assert_eq!(answer["more"], false);
    }

    for n in 0..3 {
        saved(&server, &alice, &format!("Water {n}"), "soft water").await;
    }
    for (limit, more) in [(2, true), (3, false), (25, false)] {
        let arguments = json!({"query": "water", "limit": limit});
        let found = assistant.call("search_library", arguments).await;
        let results = found["results"].as_array().unwrap().len();
        assert_eq!((results, &found["more"]), (limit.min(3), &json!(more)));
    }
    let nothing = assistant
        .call("search_library", json!({"query": "tea"}))
        .await;
    assert_eq!(nothing, json!({"results": [], "more": false}));
}

#[tokio::test]
async fn articles_are_listed_by_place_feed_tag_and_whether_they_were_opened() {
    let server = TestServer::start().await;
    let alice = server.admin("alice").await;
    let feed = follow_feed(&server.store(), alice.id, "https://a.test/f", "A").await;
    let arrival = arrived(&server, &alice, &feed, "Arrival").await;
    let kept = saved(&server, &alice, "Kept", "words").await;
    changed(&alice, kept, json!({"tags": ["coffee"], "seen": true})).await;
    let assistant = Assistant::of(&server, &alice);

    for (filter, expected) in [
        (json!({}), vec![kept, arrival]),
        (json!({"location": "feed"}), vec![arrival]),
        (json!({"location": "inbox"}), vec![kept]),
        (json!({"location": "archive"}), vec![]),
        (json!({"feed_id": feed.subscription_id}), vec![arrival]),
        (json!({"tag": "coffee"}), vec![kept]),
        (json!({"seen": false}), vec![arrival]),
        (json!({"seen": true, "tag": "coffee"}), vec![kept]),
    ] {
        let listed = assistant.call("list_articles", filter.clone()).await;
        let articles = listed["articles"].as_array().unwrap();
        let ids: Vec<Value> = articles.iter().map(|a| a["article_id"].clone()).collect();
        assert_eq!(json!(ids), json!(expected), "{filter}");
        assert!(listed["next"].is_null());
    }
    let listed = assistant
        .call("list_articles", json!({"location": "feed"}))
        .await;
    let row = &listed["articles"][0];
    assert_eq!(row["date"], "1970-01-01T00:00:00Z");
    assert_eq!(row["feed_id"], json!(feed.subscription_id));
    assert_eq!(row["excerpt"], "from the feed");
}

#[tokio::test]
async fn an_article_read_page_by_page_is_the_whole_article() {
    let server = TestServer::start().await;
    let alice = server.admin("alice").await;
    let assistant = Assistant::of(&server, &alice);
    let english: Vec<String> = (0..3_000)
        .map(|n| format!("Paragraph {n} says \"something\" & goes on for a while."))
        .collect();
    let chinese: Vec<String> = (0..1_500)
        .map(|n| {
            format!(
                "\u{7b2c}{n}\u{6bb5}\u{ff1a}{}",
                "\u{6f22}\u{5b57}".repeat(20)
            )
        })
        .collect();
    for paragraphs in [english, chinese] {
        let article = saved(&server, &alice, "Long", "to be replaced").await;
        let html: String = paragraphs
            .iter()
            .map(|p| format!("<p>{}</p>", p.replace('&', "&amp;")))
            .collect();
        replace_body(&server, article, &html);
        let (mut whole, mut pages) = (String::new(), 0);
        let mut arguments = json!({"article_id": article});
        loop {
            let page = assistant.call("read_article", arguments.clone()).await;
            assert_eq!(page["title"], "Long");
            whole += text_of(&page, "text");
            pages += 1;
            if page["next"].is_null() {
                break;
            }
            arguments["cursor"] = page["next"].clone();
        }
        assert!(pages > 5, "{pages}");
        let read: Vec<&str> = whole.split("\n\n").collect();
        assert_eq!(read, paragraphs);
    }
}

#[tokio::test]
async fn a_page_of_a_text_that_was_replaced_is_not_mixed_with_the_new_one() {
    let server = TestServer::start().await;
    let alice = server.admin("alice").await;
    let assistant = Assistant::of(&server, &alice);
    let article = saved(&server, &alice, "Long", &"old words ".repeat(5_000)).await;
    let page = assistant
        .call("read_article", json!({"article_id": article}))
        .await;
    let next = json!({"article_id": article, "cursor": page["next"]});
    assistant.call("read_article", next.clone()).await;
    replace_body(&server, article, &"new words ".repeat(5_000));
    let message = assistant.refusal("read_article", next).await;
    assert!(message.contains("start again"), "{message}");
    for cursor in ["", "1", "x-1", "1--1"] {
        let arguments = json!({"article_id": article, "cursor": cursor});
        assistant.refusal("read_article", arguments).await;
    }
}

#[tokio::test]
async fn a_book_from_kindle_leads_to_its_highlights_and_one_that_was_sent_has_its_text() {
    let server = TestServer::start().await;
    let alice = server.admin("alice").await;
    let assistant = Assistant::of(&server, &alice);
    let book = json!({
        "title": "Small Gears", "at": 5,
        "highlights": [{
            "external_id": "1:NOTE:1", "quote": "", "truncated": false, "note": "on its own",
            "offset": 1,
        }],
    });
    alice.put("/kindle/books/B0GEARS", &book).await;
    let sent = crate::fixtures::epub("Slow Bars", &["<p>Steam rises.</p>"], &[]);
    let path = format!("/documents/{}/file?name=slow.epub&at=6", Uuid::now_v7());
    let kept = alice
        .send(alice.request(Method::PUT, &path).body(sent))
        .await;
    assert_eq!(kept.status, StatusCode::CREATED);

    let listed = assistant.call("list_articles", json!({})).await;
    let said: Vec<(&str, &Value)> = listed["articles"]
        .as_array()
        .unwrap()
        .iter()
        .map(|article| (text_of(article, "title"), &article["text_is"]))
        .collect();
    assert_eq!(said[0], ("Slow Bars", &Value::Null));
    assert_eq!(said[1].0, "Small Gears");
    assert!(said[1].1.as_str().unwrap().contains("read its highlights"));
    let marks = assistant.call("list_highlights", json!({})).await;
    assert_eq!(marks["highlights"][0]["note"], "on its own");
}

#[tokio::test]
async fn an_article_without_its_text_says_so_and_one_that_is_gone_is_not_found() {
    let server = TestServer::start().await;
    let alice = server.admin("alice").await;
    let assistant = Assistant::of(&server, &alice);
    let article = Uuid::now_v7();
    let page = json!({"url": "https://example.test/slow", "at": now_ms()});
    alice.put(&format!("/documents/{article}"), &page).await;
    let read = assistant
        .call("read_article", json!({"article_id": article}))
        .await;
    assert_eq!(read["text"], "");
    assert_eq!(read["text_is"], "still being fetched");

    alice.delete(&format!("/documents/{article}")).await;
    let gone = assistant
        .refusal("read_article", json!({"article_id": article}))
        .await;
    let never = assistant
        .refusal("read_article", json!({"article_id": Uuid::now_v7()}))
        .await;
    assert_eq!(gone, never);
}

#[tokio::test]
async fn a_page_of_long_rows_ends_early_and_the_next_one_goes_on() {
    let server = TestServer::start().await;
    let alice = server.admin("alice").await;
    let assistant = Assistant::of(&server, &alice);
    let long = "\u{6f22}".repeat(10_000);
    let mut articles = Vec::new();
    for n in 0..50 {
        articles.push(saved(&server, &alice, &format!("{n} {long}"), &long).await);
    }
    let tags: Vec<String> = (0..50).map(|n| format!("{n:064}")).collect();
    let mut highlights = Vec::new();
    for n in 0..50 {
        let id = Uuid::now_v7();
        let body = json!({"document_id": articles[0], "quote": &long, "note": &long,
            "tags": tags, "at": 1_000 + n});
        let made = alice.put(&format!("/highlights/{id}"), &body).await;
        assert_eq!(made.status, StatusCode::CREATED);
        highlights.push(id);
    }

    for (tool, rows, key, made) in [
        ("list_articles", "articles", "article_id", &articles),
        ("list_highlights", "highlights", "highlight_id", &highlights),
    ] {
        let found = assistant.all(tool, json!({"limit": 50}), rows).await;
        let ids: Vec<&str> = found.iter().map(|row| text_of(row, key)).collect();
        let expected: Vec<String> = made.iter().rev().map(Uuid::to_string).collect();
        assert_eq!(ids, expected, "{tool}");
    }
    let one = assistant.call("list_highlights", json!({"limit": 1})).await;
    assert!(text_of(&one["highlights"][0], "quote").ends_with("[6000 more characters]"));
    let found = assistant
        .call("search_library", json!({"query": long, "limit": 25}))
        .await;
    assert_eq!(found["more"], true);
}

#[tokio::test]
async fn every_feed_is_listed_with_what_is_wrong_with_it() {
    let server = TestServer::start().await;
    let alice = server.admin("alice").await;
    let assistant = Assistant::of(&server, &alice);
    for n in 0..205 {
        let url = format!("https://feed{n}.test/rss");
        follow_feed(&server.store(), alice.id, &url, &format!("Feed {n:03}")).await;
    }
    server.sql("UPDATE feeds SET failures = 3, last_error = 'gone' WHERE title = 'Feed 007'");
    let feeds = assistant.all("list_feeds", json!({}), "feeds").await;
    let titles: Vec<&str> = feeds.iter().map(|feed| text_of(feed, "title")).collect();
    let expected: Vec<String> = (0..205).map(|n| format!("Feed {n:03}")).collect();
    assert_eq!(titles, expected);
    let broken: Vec<&Value> = feeds.iter().filter(|f| !f["problem"].is_null()).collect();
    assert_eq!(broken.len(), 1);
    assert_eq!(broken[0]["url"], "https://feed7.test/rss");
    assert_eq!(broken[0]["problem"], "gone");
}

#[tokio::test]
async fn a_result_stays_within_its_limit_whatever_is_in_it() {
    let server = TestServer::start().await;
    let alice = server.admin("alice").await;
    let assistant = Assistant::of(&server, &alice);
    let article = Uuid::now_v7();
    let tags: Vec<String> = (0..50)
        .map(|n| format!("{n:02}{}", "\u{1f600}".repeat(62)))
        .collect();
    let page = json!({"url": format!("https://a.test/{}", "x".repeat(1_980)), "tags": tags,
        "title": "\"".repeat(300), "html": article_page("Quotes", "words"), "at": now_ms()});
    alice.put(&format!("/documents/{article}"), &page).await;
    replace_body(&server, article, &format!("<p>{}</p>", "\"".repeat(60_000)));
    let read = json!({"article_id": article});
    let read = assistant.call("read_article", read).await;
    assert_eq!(read["tags"].as_array().unwrap().len(), 50);
    assert!(text_of(&read, "text").len() > 5_000);
    replace_body(
        &server,
        article,
        &format!("espresso {}", "x".repeat(200_000)),
    );
    let found = json!({"query": "espresso"});
    let found = assistant.call("search_library", found).await;
    assert!(text_of(&found["results"][0], "snippet").starts_with("espresso x"));
    let odd = json!({"location": "x".repeat(900_000)});
    let told = assistant.refusal("list_articles", odd).await;
    assert!(told.contains("more characters"), "{}", told.len());
}

// Changing

#[tokio::test]
async fn a_page_is_saved_by_its_address_and_can_be_read_once_it_is_fetched() {
    let server = TestServer::start().await;
    let alice = server.admin("alice").await;
    let assistant = Assistant::of(&server, &alice);
    let site = Origin::start().await;
    site.set("/a", Route::html(article_page("On Grinders", "burrs")));
    let url = site.url("/a");

    let asked = json!({"url": format!("{url}?utm_source=x#top"), "tags": ["coffee"]});
    let saved = assistant.call("save_article", asked).await;
    assert_eq!(saved["already_saved"], false);
    assert_eq!(saved["url"], url);
    assert_eq!(saved["location"], "inbox");
    assert_eq!(saved["tags"], json!(["coffee"]));
    let read = json!({"article_id": saved["article_id"]});
    let early = assistant.call("read_article", read.clone()).await;
    assert_eq!(early["text_is"], "still being fetched");
    server.settle().await;
    let article = assistant.call("read_article", read).await;
    assert_eq!(article["title"], "On Grinders");
    assert_eq!(article["text_is"], Value::Null);
    assert!(text_of(&article, "text").contains("burrs"), "{article}");

    let route = format!("{url}#/notes/7");
    let other = assistant.call("save_article", json!({"url": route})).await;
    assert_eq!(other["already_saved"], false, "a route is its own page");
    assert_eq!(other["url"], route);
    for url in ["ftp://a.test/x", "https://name:secret@a.test/x", ""] {
        assistant.refusal("save_article", json!({"url": url})).await;
    }
    let feed = json!({"url": url, "location": "feed"});
    assistant.refusal("save_article", feed).await;
}

#[tokio::test]
async fn saving_what_is_in_the_library_keeps_its_text_its_place_and_its_tags() {
    let server = TestServer::start().await;
    let alice = server.admin("alice").await;
    let assistant = Assistant::of(&server, &alice);
    let page = json!({"url": "https://a.test/mine", "html": article_page("Mine", "as I saw it"),
        "location": "archive", "tags": ["mine"], "at": now_ms()});
    let mine = Uuid::now_v7();
    alice.put(&format!("/documents/{mine}"), &page).await;
    let before = alice.get(&format!("/documents/{mine}/content")).await.json;
    let feed = follow_feed(&server.store(), alice.id, "https://a.test/f", "A").await;
    let news = arrived(&server, &alice, &feed, "News").await;
    changed(&alice, news, json!({"tags": ["mine"]})).await;
    let news_url = alice.get(&format!("/documents/{news}")).await.json["url"].clone();

    for (id, url, location) in [
        (mine, json!("https://a.test/mine"), "archive"),
        (news, news_url, "later"),
    ] {
        let asked = json!({"url": url, "location": "later", "tags": ["theirs"]});
        let saved = assistant.call("save_article", asked).await;
        assert_eq!(saved["article_id"], json!(id));
        assert_eq!(saved["already_saved"], true);
        assert_eq!(saved["location"], location);
        assert_eq!(saved["tags"], json!(["mine", "theirs"]));
    }
    let after = alice.get(&format!("/documents/{mine}/content")).await.json;
    assert_eq!(before, after);
}

#[tokio::test]
async fn a_save_whose_tags_are_refused_saves_nothing() {
    let server = TestServer::start().await;
    let alice = server.admin("alice").await;
    let assistant = Assistant::of(&server, &alice);
    let feed = follow_feed(&server.store(), alice.id, "https://a.test/f", "A").await;
    let news = arrived(&server, &alice, &feed, "News").await;
    let full: Vec<String> = (0..49).map(|n| format!("tag{n:02}")).collect();
    changed(&alice, news, json!({"tags": full})).await;
    let path = format!("/documents/{news}");
    let before = alice.get(&path).await.json;
    let asked = json!({"url": before["url"], "tags": ["x", "y"]});
    let told = assistant.refusal("save_article", asked).await;
    assert!(told.contains("at most 50 tags"), "{told}");
    assert_eq!(before, alice.get(&path).await.json, "it stayed in the feed");
}

#[tokio::test]
async fn a_feed_is_followed_by_its_address_or_by_that_of_its_site() {
    let server = TestServer::start().await;
    let alice = server.admin("alice").await;
    let assistant = Assistant::of(&server, &alice);
    let site = site().await;
    let page = r#"<link rel="alternate" type="application/rss+xml" title="The Site" href="/feed">"#;
    site.set("/", Route::html(page));

    let followed = assistant
        .call(
            "follow_feed",
            json!({"url": site.url("/"), "folder": "News"}),
        )
        .await;
    assert_eq!(followed["already_followed"], false);
    assert_eq!(followed["title"], "The Site");
    assert_eq!(followed["url"], site.url("/feed"));
    assert_eq!(followed["folder"], "News");
    let arrived = assistant
        .call("list_articles", json!({"feed_id": followed["feed_id"]}))
        .await;
    assert_eq!(arrived["articles"][0]["title"], "News");

    let hits = site.all_hits();
    let again = assistant
        .call("follow_feed", json!({"url": site.url("/feed")}))
        .await;
    assert_eq!(again["already_followed"], true);
    assert_eq!(again["feed_id"], followed["feed_id"]);
    assert_eq!(hits, site.all_hits(), "a known feed is not fetched");
}

#[tokio::test]
async fn a_site_with_several_feeds_or_none_is_not_followed() {
    let server = TestServer::start().await;
    let alice = server.admin("alice").await;
    let assistant = Assistant::of(&server, &alice);
    let site = Origin::start().await;
    let links: String = (0..30)
        .map(|n| {
            format!(r#"<link rel="alternate" type="application/rss+xml" title="F{n}" href="/{n}">"#)
        })
        .collect();
    site.set("/many", Route::html(links));
    site.set("/none", Route::html("<p>nothing here"));
    site.set("/broken", Route::status(500));

    let found = assistant
        .call("follow_feed", json!({"url": site.url("/many")}))
        .await;
    let choices = found["choose_from"].as_array().unwrap();
    assert_eq!(choices.len(), 20);
    assert_eq!(choices[0], json!({"title": "F0", "url": site.url("/0")}));
    for url in [
        site.url("/none"),
        site.url("/broken"),
        "ftp://a.test/feed".to_owned(),
        "https://name:secret@a.test/feed".to_owned(),
        String::new(),
    ] {
        assistant.refusal("follow_feed", json!({"url": url})).await;
    }
    assert_eq!(alice.get("/subscriptions").await.json, json!([]));
}

/// The person's counter. It moves with every row that changes.
async fn revision(account: &Account) -> Value {
    account.get("/sync").await.json["cursor"].clone()
}

#[tokio::test]
async fn articles_are_moved_marked_and_tagged_and_the_rest_of_them_stays() {
    let server = TestServer::start().await;
    let alice = server.admin("alice").await;
    let assistant = Assistant::of(&server, &alice);
    let feed = follow_feed(&server.store(), alice.id, "https://a.test/f", "A").await;
    let first = arrived(&server, &alice, &feed, "First").await;
    let second = saved(&server, &alice, "Second", "words").await;
    let change = json!({"tags": ["old", "keep"], "progress": 0.5});
    changed(&alice, second, change).await;
    let unknown = Uuid::now_v7();

    let updated = assistant
        .call(
            "update_articles",
            json!({"article_ids": [first, unknown, second], "location": "later",
                "add_tags": ["new", " keep "], "remove_tags": ["old"]}),
        )
        .await;
    assert_eq!(updated["not_found"], json!([unknown]));
    assert_eq!(updated["articles"].as_array().unwrap().len(), 2);
    for (id, tags) in [
        (first, json!(["new", "keep"])),
        (second, json!(["keep", "new"])),
    ] {
        let document = alice.get(&format!("/documents/{id}")).await.json;
        assert_eq!(document["location"], "later");
        assert_eq!(document["tags"], tags);
        assert_eq!(document["seen"], false);
    }
    let seen = json!({"article_ids": [second], "seen": true});
    assistant.call("update_articles", seen).await;
    let document = alice.get(&format!("/documents/{second}")).await.json;
    assert_eq!(document["seen"], true);
    assert_eq!(document["location"], "later");
    assert_eq!(document["progress"], 0.5);
}

#[tokio::test]
async fn an_update_that_makes_no_sense_changes_nothing() {
    let server = TestServer::start().await;
    let alice = server.admin("alice").await;
    let assistant = Assistant::of(&server, &alice);
    let (first, second) = (
        saved(&server, &alice, "First", "words").await,
        saved(&server, &alice, "Second", "words").await,
    );
    let forty: Vec<String> = (0..40).map(|n| format!("tag {n}")).collect();
    changed(&alice, second, json!({"tags": forty})).await;
    let more: Vec<String> = (0..20).map(|n| format!("more {n}")).collect();
    let before = revision(&alice).await;
    for arguments in [
        json!({"article_ids": [], "seen": true}),
        json!({"article_ids": vec![first; 51], "seen": true}),
        json!({"article_ids": [first], "location": "feed"}),
        json!({"article_ids": [first], "add_tags": ["x".repeat(65)]}),
        json!({"article_ids": [first, second], "add_tags": more}),
    ] {
        assistant.refusal("update_articles", arguments).await;
    }
    assert_eq!(before, revision(&alice).await);
}

#[tokio::test]
async fn a_change_made_right_after_another_one_wins_even_in_the_same_moment() {
    let server = TestServer::start().await;
    let alice = server.admin("alice").await;
    let assistant = Assistant::of(&server, &alice);
    let article = saved(&server, &alice, "First", "words").await;
    server.sql(&format!(
        "UPDATE users SET rev = rev + 1;
         UPDATE documents SET location_at = {0}, tags_at = {0}, seen_at = {0},
             rev = (SELECT rev FROM users)",
        now_ms() + 60_000
    ));
    let asked = json!({"article_ids": [article], "location": "archive", "seen": true,
        "add_tags": ["x"]});
    let updated = assistant.call("update_articles", asked).await;
    let row = &updated["articles"][0];
    assert_eq!(
        (&row["location"], &row["seen"], &row["tags"]),
        (&json!("archive"), &json!(true), &json!(["x"]))
    );
}

#[tokio::test]
async fn words_in_an_article_are_highlighted_where_they_are() {
    let server = TestServer::start().await;
    let alice = server.admin("alice").await;
    let assistant = Assistant::of(&server, &alice);
    let text = "Grind finer. It\u{2019}s the\n burrs that matter.";
    let article = saved(&server, &alice, "Grinders", text).await;
    let made = assistant
        .call(
            "add_highlight",
            json!({"article_id": article, "quote": " It's the burrs ", "note": " true ",
                "tags": ["coffee"]}),
        )
        .await;
    assert_eq!(made["already_there"], false);
    let path = format!("/highlights?document_id={article}");
    let stored = alice.get(&path).await.json;
    let stored = &stored["highlights"][0];
    assert_eq!(stored["id"], made["highlight_id"]);
    assert_eq!(
        stored["quote"], "It\u{2019}s the\n burrs",
        "as the article has it"
    );
    assert_eq!(stored["anchor"]["start"], 13);
    assert_eq!(stored["note"], "true");
    assert_eq!(stored["tags"], json!(["coffee"]));
}

#[tokio::test]
async fn a_quote_the_article_does_not_have_is_refused() {
    let server = TestServer::start().await;
    let alice = server.admin("alice").await;
    let assistant = Assistant::of(&server, &alice);
    let article = saved(&server, &alice, "Grinders", "Grind finer.").await;
    let unfetched = Uuid::now_v7();
    let page = json!({"url": "https://example.test/slow", "at": now_ms()});
    alice.put(&format!("/documents/{unfetched}"), &page).await;
    let before = revision(&alice).await;
    for (article_id, quote, told) in [
        (article, "Grind coarser.", "does not have these words"),
        (article, "", "does not have these words"),
        (article, "  ", "does not have these words"),
        (unfetched, "Grind finer.", "does not have these words"),
        (Uuid::now_v7(), "Grind finer.", "no article"),
    ] {
        let arguments = json!({"article_id": article_id, "quote": quote, "note": "mine"});
        let message = assistant.refusal("add_highlight", arguments).await;
        assert!(message.contains(told), "{quote:?}: {message}");
    }
    let long = json!({"article_id": article, "quote": "Grind", "note": "x".repeat(20_001)});
    assistant.refusal("add_highlight", long).await;
    assert_eq!(before, revision(&alice).await);
}

#[tokio::test]
async fn what_an_assistant_adds_to_a_highlight_goes_below_what_the_person_wrote() {
    let server = TestServer::start().await;
    let alice = server.admin("alice").await;
    let assistant = Assistant::of(&server, &alice);
    let article = saved(&server, &alice, "Grinders", "Grind finer.").await;
    let highlight = Uuid::now_v7();
    let body = json!({"document_id": article, "quote": "Grind finer.", "note": "my words",
        "tags": ["mine"], "color": "blue", "at": now_ms()});
    alice.put(&format!("/highlights/{highlight}"), &body).await;

    let added = assistant
        .call(
            "annotate_highlight",
            json!({"highlight_id": highlight, "add_note": "more", "add_tags": ["theirs"]}),
        )
        .await;
    assert_eq!(added["note"], "my words\n\nmore");
    assert_eq!(added["tags"], json!(["mine", "theirs"]));
    let again = assistant
        .call(
            "add_highlight",
            json!({"article_id": article, "quote": "Grind finer.", "note": "even more"}),
        )
        .await;
    assert_eq!(again["already_there"], true);
    assert_eq!(again["highlight_id"], json!(highlight));
    assert_eq!(again["note"], "my words\n\nmore\n\neven more");
    let stored = alice.get("/highlights").await.json;
    assert_eq!(stored["highlights"].as_array().unwrap().len(), 1);
    assert_eq!(stored["highlights"][0]["color"], "blue");
}

#[tokio::test]
async fn an_assistant_cannot_make_a_note_too_long_for_its_owner_to_change() {
    let server = TestServer::start().await;
    let alice = server.admin("alice").await;
    let assistant = Assistant::of(&server, &alice);
    let article = saved(&server, &alice, "Grinders", "Grind finer.").await;
    let made = json!({"article_id": article, "quote": "Grind finer.", "note": "a".repeat(15_000)});
    let id = assistant.call("add_highlight", made).await["highlight_id"].clone();
    let before = revision(&alice).await;
    let more = json!({"highlight_id": id, "add_note": "b".repeat(15_000), "add_tags": ["x"]});
    let told = assistant.refusal("annotate_highlight", more).await;
    assert!(told.contains("at most 20000 characters"), "{told}");
    assert_eq!(before, revision(&alice).await, "not even the tag was added");
    let tag = json!({"highlight_id": id, "add_tags": ["x"]});
    let tagged = assistant.call("annotate_highlight", tag).await;
    assert_eq!(tagged["tags"], json!(["x"]));
}

#[tokio::test]
async fn words_on_both_sides_of_a_line_break_are_refused_and_told_why() {
    let server = TestServer::start().await;
    let alice = server.admin("alice").await;
    let assistant = Assistant::of(&server, &alice);
    let article = Uuid::now_v7();
    let page = json!({"url": "https://a.test/poem", "at": now_ms(),
        "html": article_page("Poem", "roses are red<br>violets are blue")});
    alice.put(&format!("/documents/{article}"), &page).await;
    let read = json!({"article_id": article});
    let read = assistant.call("read_article", read).await;
    assert!(text_of(&read, "text").contains("red\nviolets"), "{read}");
    let quote = |quote: &str| json!({"article_id": article, "quote": quote});
    let told = assistant
        .refusal("add_highlight", quote("are red\nviolets"))
        .await;
    assert!(told.contains("from one line"), "{told}");
    assistant.call("add_highlight", quote("violets are")).await;
}

/// Arguments for each tool that writes, in the library of `repeatable_library`.
fn writes(site: &Origin, article: Uuid, highlight: Uuid) -> Vec<(&'static str, Value)> {
    vec![
        (
            "update_articles",
            json!({"article_ids": [article], "location": "archive", "seen": true,
                "add_tags": ["b"], "remove_tags": ["a"]}),
        ),
        (
            "add_highlight",
            json!({"article_id": article, "quote": "the burrs", "note": "n", "tags": ["t"]}),
        ),
        (
            "annotate_highlight",
            json!({"highlight_id": highlight, "add_note": "n", "add_tags": ["t"]}),
        ),
        (
            "save_article",
            json!({"url": site.url("/page"), "location": "later", "tags": ["t"]}),
        ),
        (
            "follow_feed",
            json!({"url": site.url("/feed"), "folder": "News"}),
        ),
    ]
}

/// A site with a feed.
async fn site() -> Origin {
    let site = Origin::start().await;
    let items = [Item {
        guid: "1",
        title: "News",
        link: &site.url("/news"),
        date: &date(1),
        html: &words("news", 200),
    }];
    site.set("/feed", Route::feed(rss("The Site", &items)));
    site
}

/// One article with the tag `a` and a highlight with a note.
async fn repeatable_library(server: &TestServer, alice: &Account) -> (Uuid, Uuid) {
    let article = saved(server, alice, "Grinders", "Grind finer. It is the burrs.").await;
    changed(alice, article, json!({"tags": ["a"]})).await;
    let highlight = Uuid::now_v7();
    let body = json!({"document_id": article, "quote": "Grind", "note": "mine", "at": now_ms()});
    alice.put(&format!("/highlights/{highlight}"), &body).await;
    (article, highlight)
}

fn names(tools: &[Value], writing: bool) -> BTreeSet<String> {
    tools
        .iter()
        .filter(|tool| tool["annotations"]["readOnlyHint"] != json!(writing))
        .map(|tool| text_of(tool, "name").to_owned())
        .collect()
}

#[tokio::test]
async fn every_write_can_be_repeated_and_then_changes_nothing() {
    let server = TestServer::start().await;
    let alice = server.admin("alice").await;
    let assistant = Assistant::of(&server, &alice);
    let site = site().await;
    let (article, highlight) = repeatable_library(&server, &alice).await;
    let writes = writes(&site, article, highlight);
    let tried: BTreeSet<String> = writes.iter().map(|(tool, _)| (*tool).to_owned()).collect();
    assert_eq!(names(&assistant.tools().await, true), tried);

    for (tool, arguments) in writes {
        let before = revision(&alice).await;
        let first = assistant.call(tool, arguments.clone()).await;
        let after = revision(&alice).await;
        assert_ne!(before, after, "{tool} does something");
        let mut second = assistant.call(tool, arguments).await;
        assert_eq!(after, revision(&alice).await, "{tool} did it again");
        for told in ["already_there", "already_saved", "already_followed"] {
            if first[told] == false {
                assert_eq!(second[told], true, "{tool}");
                second[told] = json!(false);
            }
        }
        assert_eq!(first, second, "{tool}");
    }
}

#[tokio::test]
async fn the_same_write_many_times_at_once_is_done_once() {
    let server = TestServer::start().await;
    let alice = server.admin("alice").await;
    let assistant = Assistant::of(&server, &alice);
    let site = site().await;
    let (article, highlight) = repeatable_library(&server, &alice).await;
    for (tool, arguments) in writes(&site, article, highlight) {
        let calls = (0..8).map(|_| assistant.call(tool, arguments.clone()));
        futures_util::future::join_all(calls).await;
    }
    let highlights = alice.get("/highlights").await.json["highlights"].clone();
    let highlights = highlights.as_array().unwrap();
    assert_eq!(highlights.len(), 2);
    let path = "/documents?location=later";
    let later = alice.get(path).await.json["documents"].clone();
    assert_eq!(later.as_array().unwrap().len(), 1);
    let feeds = alice.get("/subscriptions").await.json;
    assert_eq!(feeds.as_array().unwrap().len(), 1);
    let notes: BTreeSet<&str> = highlights.iter().map(|h| text_of(h, "note")).collect();
    assert_eq!(notes, BTreeSet::from(["mine\n\nn", "n"]));
}

#[tokio::test]
async fn a_read_only_token_neither_sees_nor_uses_the_tools_that_write() {
    let server = TestServer::start().await;
    let alice = server.admin("alice").await;
    let site = site().await;
    let (article, highlight) = repeatable_library(&server, &alice).await;
    let body = json!({"name": "reader", "read_only": true});
    let made = alice.post("/tokens", &body).await;
    let reader = Assistant::with_token(&server, text_of(&made.json, "secret"));
    let writer = Assistant::of(&server, &alice);

    let (hers, all) = (reader.tools().await, writer.tools().await);
    assert_eq!(names(&hers, true), BTreeSet::new());
    assert_eq!(names(&hers, false), names(&all, false));
    let before = revision(&alice).await;
    for (tool, arguments) in writes(&site, article, highlight) {
        let message = reader.refusal(tool, arguments).await;
        assert!(message.contains("can only read"), "{tool}: {message}");
    }
    assert_eq!(before, revision(&alice).await);
    let read = reader
        .call("read_article", json!({"article_id": article}))
        .await;
    assert_eq!(read["title"], "Grinders");
}
