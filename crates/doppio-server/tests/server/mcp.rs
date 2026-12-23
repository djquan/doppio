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

const MODERN: &str = "2026-07-28";
/// The most a result may be, so that no client cuts it.
const MAX_RESULT_BYTES: usize = 40_000;

/// An assistant of the current generation, which sends everything with every request.
struct Assistant {
    server: String,
    client: reqwest::Client,
    token: String,
}

impl Assistant {
    fn of(server: &TestServer, account: &Account) -> Self {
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

    async fn call(&self, tool: &str, arguments: Value) -> Value {
        let (text, failed) = self.outcome(tool, arguments).await;
        assert!(!failed, "{tool}: {text}");
        serde_json::from_str(&text).unwrap()
    }

    async fn refusal(&self, tool: &str, arguments: Value) -> String {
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
    feed: Uuid,
}

/// For each tool, arguments that name what is Alice's.
fn probes(alices: &Alices) -> Vec<(&'static str, Value)> {
    let Alices { article, feed } = alices;
    vec![
        ("search_library", json!({"query": "private"})),
        ("list_articles", json!({})),
        ("list_articles", json!({"feed_id": feed})),
        ("read_article", json!({"article_id": article})),
        ("list_highlights", json!({})),
        ("list_highlights", json!({"article_id": article})),
        ("list_feeds", json!({})),
        ("list_feeds", json!({"cursor": feed})),
    ]
}

#[tokio::test]
async fn no_tool_shows_or_changes_what_belongs_to_someone_else() {
    let server = TestServer::start().await;
    let alice = server.admin("alice").await;
    let bob = server.member(&alice, "bob").await;
    let feed = follow_feed(
        &server.store(),
        alice.id,
        "https://private.test/feed",
        "Private feed",
    )
    .await;
    arrived(&server, &alice, &feed, "A private arrival").await;
    let article = saved(&server, &alice, "Private title", "some private words").await;
    let highlight =
        add_kindle_highlight(&server.store(), alice.id, article, "a private quote", 1).await;
    let alices = Alices {
        article,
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
        assert!(
            !text.to_lowercase().contains("private"),
            "{tool} {arguments} showed {text}"
        );
        for id in [article, highlight, feed.subscription_id] {
            assert!(!text.contains(&id.to_string()), "{tool} showed {id}");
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
    let tagged = json!({"tags": ["coffee"], "seen": true, "at": now_ms() + 9});
    alice.patch(&format!("/documents/{kept}"), &tagged).await;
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
