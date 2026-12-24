use std::path::PathBuf;

use doppio_server::test_support::TestServer;
use reqwest::{Method, StatusCode};
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use uuid::Uuid;

fn web_dir() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("doppio-web-{}", Uuid::now_v7()));
    std::fs::create_dir_all(dir.join("assets")).unwrap();
    std::fs::write(
        dir.join("index.html"),
        format!(
            "<!doctype html><title>Doppio</title>{}",
            "<p>app</p>".repeat(200)
        ),
    )
    .unwrap();
    std::fs::write(
        dir.join("assets/app-3f9a1c.js"),
        "console.log('app');".repeat(100),
    )
    .unwrap();
    std::fs::write(dir.join("sw.js"), "self.addEventListener('fetch',()=>{});").unwrap();
    std::fs::write(dir.join("manifest.webmanifest"), r#"{"name":"Doppio"}"#).unwrap();
    std::fs::write(dir.join("icon.png"), [0x89, b'P', b'N', b'G']).unwrap();
    dir
}

struct Site {
    server: TestServer,
    web: PathBuf,
}

impl Drop for Site {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.web).ok();
    }
}

async fn site() -> Site {
    let web = web_dir();
    Site {
        server: TestServer::start_with(Some(web.clone())).await,
        web,
    }
}

async fn get(site: &Site, path: &str) -> reqwest::Response {
    site.server
        .client
        .get(format!("{}{path}", site.server.base()))
        .send()
        .await
        .unwrap()
}

fn header(response: &reqwest::Response, name: &str) -> String {
    response
        .headers()
        .get(name)
        .map(|value| value.to_str().unwrap().to_owned())
        .unwrap_or_default()
}

#[tokio::test]
async fn hashed_assets_are_immutable_and_the_shell_files_are_always_revalidated() {
    let site = site().await;
    let asset = get(&site, "/assets/app-3f9a1c.js").await;
    assert_eq!(asset.status(), StatusCode::OK);
    assert_eq!(
        header(&asset, "cache-control"),
        "public, max-age=31536000, immutable"
    );

    for path in [
        "/",
        "/index.html",
        "/sw.js",
        "/manifest.webmanifest",
        "/icon.png",
    ] {
        let response = get(&site, path).await;
        assert_eq!(response.status(), StatusCode::OK, "{path}");
        assert_eq!(header(&response, "cache-control"), "no-cache", "{path}");
    }
}

#[tokio::test]
async fn an_unknown_path_gets_the_app_so_client_side_routes_survive_a_reload() {
    let site = site().await;
    let response = get(&site, "/read/0192-abc").await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(header(&response, "cache-control"), "no-cache");
    assert!(
        response
            .text()
            .await
            .unwrap()
            .contains("<title>Doppio</title>")
    );
}

#[tokio::test]
async fn a_missing_file_is_a_404_not_the_app_and_a_missing_asset_is_never_cached_as_immutable() {
    let site = site().await;
    for path in ["/assets/app-000000.js", "/nope.css", "/missing.png"] {
        let response = get(&site, path).await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND, "{path}");
        assert!(
            !header(&response, "cache-control").contains("immutable"),
            "{path}"
        );
        assert!(
            !response.text().await.unwrap().contains("Doppio"),
            "{path} came back as html"
        );
    }
}

#[tokio::test]
async fn a_path_for_programs_is_a_json_404_and_never_the_app() {
    let site = site().await;
    for path in [
        "/api/v1/nothing",
        "/api/other",
        "/api",
        "/.well-known/oauth-protected-resource",
        "/.well-known/oauth-protected-resource/mcp",
    ] {
        let response = get(&site, path).await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND, "{path}");
        let body: serde_json::Value = response.json().await.unwrap();
        assert_eq!(body["error"]["code"], "not_found", "{path}");
    }
}

#[tokio::test]
async fn without_a_web_dir_the_root_is_a_json_404() {
    let server = TestServer::start().await;
    let response = server.client.get(server.base()).send().await.unwrap();
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    let body: serde_json::Value = response.json().await.unwrap();
    assert_eq!(body["error"]["code"], "not_found");
}

#[tokio::test]
async fn every_response_has_a_strict_csp_and_nosniff() {
    let site = site().await;
    for path in [
        "/",
        "/assets/app-3f9a1c.js",
        "/read/x",
        "/api/v1/status",
        "/api/v1/nothing",
        "/nope.css",
    ] {
        let response = get(&site, path).await;
        let csp = header(&response, "content-security-policy");
        assert!(csp.contains("script-src 'self'"), "{path}: {csp}");
        assert!(csp.contains("default-src 'none'"), "{path}: {csp}");
        assert!(csp.contains("frame-ancestors 'none'"), "{path}: {csp}");
        assert!(csp.contains("object-src 'none'"), "{path}: {csp}");
        let script = csp
            .split(';')
            .find(|d| d.trim().starts_with("script-src"))
            .unwrap();
        assert!(
            !script.contains("unsafe-inline") && !script.contains("unsafe-eval"),
            "{path}: {script}"
        );
        assert_eq!(
            header(&response, "x-content-type-options"),
            "nosniff",
            "{path}"
        );
    }
}

#[tokio::test]
async fn api_responses_are_not_cached() {
    let site = site().await;
    let response = get(&site, "/api/v1/status").await;
    assert_eq!(header(&response, "cache-control"), "no-store");
}

#[tokio::test]
async fn responses_are_compressed_with_brotli_or_gzip_when_the_client_accepts_it() {
    let site = site().await;
    let plain = reqwest::Client::builder()
        .no_gzip()
        .no_brotli()
        .build()
        .unwrap();
    for encoding in ["br", "gzip"] {
        let response = plain
            .get(format!("{}/", site.server.base()))
            .header("accept-encoding", encoding)
            .send()
            .await
            .unwrap();
        assert_eq!(header(&response, "content-encoding"), encoding);
        let compressed = response.bytes().await.unwrap().len();
        assert!(compressed < 2000, "{encoding}: {compressed} bytes");
    }
    let none = plain
        .get(format!("{}/", site.server.base()))
        .send()
        .await
        .unwrap();
    assert_eq!(header(&none, "content-encoding"), "");
}

#[tokio::test]
async fn bodies_over_1_mb_are_refused_with_a_json_413_except_when_saving_a_document() {
    let server = TestServer::start().await;
    let alice = server.admin("alice").await;
    let big = "x".repeat(2 * 1024 * 1024);
    let refused = alice.post("/tokens", &json!({"name": big})).await;
    assert_eq!(refused.status, StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(refused.error_code(), "too_large");

    let id = Uuid::now_v7();
    let accepted = alice
        .put(
            &format!("/documents/{id}"),
            &json!({"url": "https://example.test/", "html": big, "at": 1}),
        )
        .await;
    assert_ne!(
        accepted.status,
        StatusCode::PAYLOAD_TOO_LARGE,
        "a saved page may be up to 20 MB"
    );

    let huge = "x".repeat(21 * 1024 * 1024);
    let refused = alice
        .request(Method::PUT, &format!("/documents/{id}"))
        .json(&json!({"url": "https://example.test/", "html": huge, "at": 1}))
        .send()
        .await;
    match refused {
        Ok(reply) => assert_eq!(reply.status(), StatusCode::PAYLOAD_TOO_LARGE),
        Err(err) => assert!(
            err.is_request() || err.is_body() || err.is_connect(),
            "the server may hang up while the body is still being sent: {err}"
        ),
    }
}

#[tokio::test]
async fn a_client_that_is_still_sending_a_body_that_is_too_large_gets_the_answer() {
    let server = TestServer::start().await;
    let alice = server.admin("alice").await;
    let mut line = tokio::net::TcpStream::connect(server.base().trim_start_matches("http://"))
        .await
        .unwrap();
    let head = format!(
        "POST /api/v1/opml HTTP/1.1\r\nhost: doppio\r\nauthorization: Bearer {}\r\ncontent-length: {}\r\n\r\n",
        alice.token,
        6 * 1024 * 1024
    );
    line.write_all(head.as_bytes()).await.unwrap();
    for _ in 0..6 * 16 {
        line.write_all(&[b'x'; 64 * 1024])
            .await
            .expect("the server listens to the end");
        tokio::time::sleep(std::time::Duration::from_millis(2)).await;
    }
    let mut answer = [0; 12];
    line.read_exact(&mut answer).await.expect("an answer");
    assert_eq!(&answer, b"HTTP/1.1 413");
}

#[tokio::test]
async fn a_malformed_body_is_a_json_400() {
    let server = TestServer::start().await;
    let alice = server.admin("alice").await;
    let reply = alice
        .send(
            alice
                .request(Method::POST, "/tokens")
                .header("content-type", "application/json")
                .body("{nope"),
        )
        .await;
    assert_eq!(reply.status, StatusCode::BAD_REQUEST);
    assert_eq!(reply.error_code(), "invalid");
    let wrong_type = alice.post("/tokens", &json!({"name": 5})).await;
    assert_eq!(wrong_type.status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn stopping_the_server_finishes_cleanly_and_frees_the_port() {
    let mut server = TestServer::start().await;
    let alice = server.admin("alice").await;
    assert_eq!(alice.get("/tokens").await.status, StatusCode::OK);
    server.server.take().unwrap().stop().await.unwrap();
    // Another program may have the port already, but it does not know alice.
    let answer = alice.request(Method::GET, "/tokens").send().await;
    assert!(answer.is_err() || answer.unwrap().status() != StatusCode::OK);
}

#[tokio::test]
async fn a_share_that_no_service_worker_took_opens_the_app() {
    let site = site().await;
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .unwrap();
    let shared = client
        .post(format!("{}/share", site.server.base()))
        .header("content-type", "multipart/form-data; boundary=x")
        .body("--x\r\ncontent-disposition: form-data; name=\"text\"\r\n\r\nhttps://a.test\r\n--x--\r\n")
        .send()
        .await
        .unwrap();
    assert_eq!(shared.status(), StatusCode::SEE_OTHER);
    assert_eq!(header(&shared, "location"), "/?files");
}
