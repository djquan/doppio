//! The real binary, killed with SIGKILL in the middle of work, then started again.

use std::path::Path;
use std::time::{Duration, Instant};

use doppio_server::test_support::TestServer;
use reqwest::StatusCode;
use serde_json::{Value, json};
use tokio::process::{Child, Command};
use uuid::Uuid;

use crate::fixtures::{Item, article_page, date, rss, words};
use crate::origin::{Origin, Route};

struct Running {
    child: Child,
    base: String,
    token: String,
    client: reqwest::Client,
}

impl Running {
    async fn start(dir: &Path, token: &str) -> Self {
        let port = std::net::TcpListener::bind("127.0.0.1:0")
            .and_then(|listener| listener.local_addr())
            .expect("a free port")
            .port();
        let child = Command::new(env!("CARGO_BIN_EXE_doppio"))
            .arg("serve")
            .env("DOPPIO_DATA_DIR", dir)
            .env("DOPPIO_LISTEN", format!("127.0.0.1:{port}"))
            .env("DOPPIO_ALLOW_PRIVATE_NETWORK", "1")
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .expect("the binary starts");
        let running = Self {
            child,
            base: format!("http://127.0.0.1:{port}/api/v1"),
            token: token.to_owned(),
            client: reqwest::Client::new(),
        };
        running
            .until(Duration::from_secs(20), || async {
                running
                    .client
                    .get(format!("{}/status", running.base))
                    .send()
                    .await
                    .is_ok()
            })
            .await;
        running
    }

    async fn until<F, Fut>(&self, limit: Duration, mut check: F)
    where
        F: FnMut() -> Fut,
        Fut: std::future::Future<Output = bool>,
    {
        let started = Instant::now();
        while !check().await {
            assert!(
                started.elapsed() < limit,
                "the condition did not come true in {limit:?}"
            );
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }

    async fn call(
        &self,
        method: reqwest::Method,
        path: &str,
        body: Option<Value>,
    ) -> (StatusCode, Value) {
        let mut request = self
            .client
            .request(method, format!("{}{path}", self.base))
            .bearer_auth(&self.token);
        if let Some(body) = body {
            request = request.json(&body);
        }
        let reply = request.send().await.expect("an answer");
        let status = reply.status();
        (status, reply.json().await.unwrap_or(Value::Null))
    }

    async fn kill_9(&mut self) {
        self.child.start_kill().expect("a signal");
        self.child.wait().await.expect("the process ends");
    }
}

/// A data directory with one account and its API token, written by the server itself.
async fn prepared() -> (TestServer, String) {
    let mut server = TestServer::start().await;
    let alice = server.admin("alice").await;
    let token = alice.token.clone();
    if let Some(running) = server.server.take() {
        running.stop().await.expect("the server stops");
    }
    (server, token)
}

fn feed(title: &str, n: usize) -> String {
    let guid = format!("{title}-{n}");
    let link = format!("https://site.test/{guid}");
    let body = format!("<p>{}</p>", words("crash", 120));
    rss(
        title,
        &[Item {
            guid: &guid,
            title,
            link: &link,
            html: &body,
            date: &date(1),
        }],
    )
}

#[tokio::test]
async fn killed_in_the_middle_of_an_import_the_binary_restarts_and_every_feed_is_still_polled_once()
{
    let origin = Origin::start().await;
    let (server, token) = prepared().await;
    let mut outlines = String::new();
    for n in 0..120 {
        origin.set(
            &format!("/f{n}"),
            Route::feed(feed("Crash", n)).delay(Duration::from_millis(150)),
        );
        outlines += &format!(
            "<outline type=\"rss\" text=\"F{n}\" xmlUrl=\"{}\"/>",
            origin.url(&format!("/f{n}"))
        );
    }
    let opml =
        format!("<?xml version=\"1.0\"?><opml version=\"2.0\"><body>{outlines}</body></opml>");

    let mut first = Running::start(&server.dir, &token).await;
    let reply = first
        .client
        .post(format!("{}/opml", first.base))
        .bearer_auth(&token)
        .header("content-type", "text/x-opml")
        .body(opml)
        .send()
        .await
        .expect("an answer");
    assert_eq!(reply.status(), StatusCode::OK);
    first
        .until(Duration::from_secs(20), || async {
            origin.all_hits() >= 10
        })
        .await;
    first.kill_9().await;
    assert!(
        origin.all_hits() < 120,
        "the kill came before the work was done"
    );

    let second = Running::start(&server.dir, &token).await;
    second
        .until(Duration::from_secs(90), || async {
            let (_, subs) = second
                .call(reqwest::Method::GET, "/subscriptions", None)
                .await;
            let with_docs = second
                .call(
                    reqwest::Method::GET,
                    "/documents?location=feed&limit=200",
                    None,
                )
                .await
                .1;
            subs.as_array().map_or(0, Vec::len) == 120
                && with_docs["documents"].as_array().map_or(0, Vec::len) == 120
        })
        .await;
    let (_, subs) = second
        .call(reqwest::Method::GET, "/subscriptions", None)
        .await;
    assert_eq!(
        subs.as_array().unwrap().len(),
        120,
        "none lost, none doubled"
    );
    let (_, docs) = second
        .call(
            reqwest::Method::GET,
            "/documents?location=feed&limit=200",
            None,
        )
        .await;
    assert_eq!(docs["documents"].as_array().unwrap().len(), 120);
}

#[tokio::test]
async fn killed_in_the_middle_of_a_page_fetch_the_binary_restarts_and_finishes_the_fetch() {
    let origin = Origin::start().await;
    let (server, token) = prepared().await;
    origin.set(
        "/slow",
        Route::html(article_page("Interrupted", "midair")).hang(),
    );
    let mut first = Running::start(&server.dir, &token).await;
    let id = Uuid::now_v7();
    let (status, body) = first
        .call(
            reqwest::Method::PUT,
            &format!("/documents/{id}"),
            Some(json!({"url": origin.url("/slow"), "at": 1})),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(body["content_state"], "pending");
    first
        .until(Duration::from_secs(20), || async {
            origin.hit_count("/slow") >= 1
        })
        .await;
    first.kill_9().await;

    origin.set("/slow", Route::html(article_page("Interrupted", "midair")));
    let second = Running::start(&server.dir, &token).await;
    second
        .until(Duration::from_secs(30), || async {
            let (_, doc) = second
                .call(reqwest::Method::GET, &format!("/documents/{id}"), None)
                .await;
            doc["content_state"] == "ready"
        })
        .await;
    let (_, doc) = second
        .call(reqwest::Method::GET, &format!("/documents/{id}"), None)
        .await;
    assert_eq!(doc["title"], "Interrupted");
    let (_, listed) = second
        .call(reqwest::Method::GET, "/documents?limit=200", None)
        .await;
    assert_eq!(
        listed["documents"].as_array().unwrap().len(),
        1,
        "saved once"
    );
}
