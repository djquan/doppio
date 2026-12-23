#![allow(clippy::unwrap_used)]

use std::io::Write;
use std::sync::{Arc, Mutex};

use doppio_server::api::types::Location;
use doppio_server::test_support::{TestServer, add_saved_document, with_query};
use reqwest::Method;
use serde_json::json;
use tracing_subscriber::fmt::MakeWriter;

#[derive(Clone, Default)]
struct Captured(Arc<Mutex<Vec<u8>>>);

impl Write for Captured {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl<'a> MakeWriter<'a> for Captured {
    type Writer = Captured;

    fn make_writer(&'a self) -> Captured {
        self.clone()
    }
}

#[tokio::test]
async fn request_logs_name_the_route_and_never_a_query_a_body_or_a_credential() {
    let captured = Captured::default();
    let _guard = tracing::subscriber::set_default(
        tracing_subscriber::fmt()
            .with_writer(captured.clone())
            .with_ansi(false)
            .finish(),
    );
    let server = TestServer::start().await;
    let alice = server.admin("alice").await;
    alice
        .get(&with_query("/search", &[("q", "hunter2-needle")]))
        .await;
    alice
        .post("/tokens", &json!({"name": "body-secret-name"}))
        .await;
    let made = alice.post("/tokens", &json!({"name": "second"})).await;
    let secret = made.json["secret"].as_str().unwrap().to_owned();
    server
        .raw(Method::POST, "/session")
        .json(&json!({"username": "alice", "password": "wrong-password-value"}))
        .send()
        .await
        .unwrap();

    let logs = String::from_utf8(captured.0.lock().unwrap().clone()).unwrap();
    assert!(logs.contains("route=\"/api/v1/search\""), "{logs}");
    assert!(logs.contains("status=200"), "{logs}");
    for secret in [
        "hunter2-needle",
        "body-secret-name",
        "wrong-password-value",
        secret.as_str(),
        alice.token.as_str(),
        doppio_server::test_support::PASSWORD,
    ] {
        assert!(!logs.contains(secret), "the log leaked {secret}");
    }
    assert!(!logs.contains("q="), "a query string reached the log");
}

#[tokio::test]
async fn tool_calls_are_logged_by_tool_and_outcome_and_never_with_what_they_were_about() {
    let captured = Captured::default();
    let _guard = tracing::subscriber::set_default(
        tracing_subscriber::fmt()
            .with_writer(captured.clone())
            .with_ansi(false)
            .finish(),
    );
    let server = TestServer::start().await;
    let alice = server.admin("alice").await;
    let store = server.store();
    add_saved_document(
        &store,
        alice.id,
        "title-needle",
        "text-needle",
        Location::Inbox,
    )
    .await;
    let call = async |tool: &str, arguments: serde_json::Value| {
        let response = server
            .client
            .post(format!("{}/mcp", server.base()))
            .bearer_auth(&alice.token)
            .header("mcp-protocol-version", "2025-11-25")
            .json(&json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
                "params": {"name": tool, "arguments": arguments}}))
            .send()
            .await
            .unwrap();
        response.text().await.unwrap()
    };
    let found = call("search_library", json!({"query": "text-needle"})).await;
    assert!(found.contains("title-needle"));
    call("read_article", json!({"article_id": "id-needle"})).await;
    call("tool-needle", json!({})).await;

    let logs = String::from_utf8(captured.0.lock().unwrap().clone()).unwrap();
    assert!(logs.contains("route=\"/mcp\""), "{logs}");
    assert!(
        logs.contains("tool=\"search_library\" failure=None"),
        "{logs}"
    );
    assert!(
        logs.contains("tool=\"read_article\" failure=Some(Invalid)"),
        "{logs}"
    );
    assert!(logs.contains("tool=\"unknown\""), "{logs}");
    assert!(!logs.contains("needle"), "{logs}");
    assert!(!logs.contains(&alice.token), "the log leaked a token");
}
