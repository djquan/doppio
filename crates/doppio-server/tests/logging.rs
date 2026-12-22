#![allow(clippy::unwrap_used)]

use std::io::Write;
use std::sync::{Arc, Mutex};

use doppio_server::test_support::{TestServer, with_query};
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
