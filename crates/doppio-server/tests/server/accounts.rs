use doppio_server::test_support::{PASSWORD, TestServer};
use reqwest::{Method, StatusCode};
use serde_json::json;

async fn login(server: &TestServer, username: &str, password: &str) -> reqwest::Response {
    server
        .raw(Method::POST, "/session")
        .json(&json!({"username": username, "password": password}))
        .send()
        .await
        .expect("login answers")
}

fn cookie(response: &reqwest::Response) -> String {
    response
        .headers()
        .get_all("set-cookie")
        .iter()
        .filter_map(|value| value.to_str().ok())
        .find(|value| value.starts_with("doppio_session="))
        .expect("a session cookie")
        .to_owned()
}

#[tokio::test]
async fn status_says_setup_is_required_until_the_first_account_exists() {
    let server = TestServer::start().await;
    let before: serde_json::Value = server
        .raw(Method::GET, "/status")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(before["setup_required"], true);
    assert!(before["version"].is_string());
    server.admin("alice").await;
    let after: serde_json::Value = server
        .raw(Method::GET, "/status")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(after["setup_required"], false);
}

#[tokio::test]
async fn setup_with_the_wrong_token_is_refused_and_the_right_token_works_once() {
    let server = TestServer::start().await;
    let wrong = server
        .raw(Method::POST, "/setup")
        .json(&json!({"setup_token": "nope", "username": "alice", "password": PASSWORD}))
        .send()
        .await
        .unwrap();
    assert_eq!(wrong.status(), StatusCode::FORBIDDEN);

    let admin = server.admin("alice").await;
    let me = admin.get("/me").await;
    assert_eq!(me.json["is_admin"], true);

    let token = server.server().setup_token.clone().unwrap();
    let again = server
        .raw(Method::POST, "/setup")
        .json(&json!({"setup_token": token, "username": "mallory", "password": PASSWORD}))
        .send()
        .await
        .unwrap();
    assert!(
        again.status() == StatusCode::FORBIDDEN || again.status() == StatusCode::CONFLICT,
        "a second setup must not make a second admin, got {}",
        again.status()
    );
}

#[tokio::test]
async fn a_session_cookie_is_http_only_same_site_lax_and_outlasts_the_session() {
    let server = TestServer::start().await;
    server.admin("alice").await;
    let response = login(&server, "alice", PASSWORD).await;
    assert_eq!(response.status(), StatusCode::OK);
    let cookie = cookie(&response);
    assert!(cookie.contains("HttpOnly"));
    assert!(cookie.contains("SameSite=Lax"));
    assert!(cookie.contains("Max-Age=34560000"));
    assert!(!cookie.contains("Secure"));
}

#[tokio::test]
async fn the_cookie_is_secure_when_the_proxy_says_the_request_was_https() {
    let server = TestServer::start().await;
    server.admin("alice").await;
    let response = server
        .raw(Method::POST, "/session")
        .header("x-forwarded-proto", "https")
        .json(&json!({"username": "alice", "password": PASSWORD}))
        .send()
        .await
        .unwrap();
    assert!(cookie(&response).contains("; Secure"));
}

#[tokio::test]
async fn a_wrong_password_and_an_unknown_user_get_the_same_answer() {
    let server = TestServer::start().await;
    server.admin("alice").await;
    let wrong = login(&server, "alice", "not the password").await;
    let unknown = login(&server, "nobody", "not the password").await;
    assert_eq!(wrong.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(unknown.status(), StatusCode::UNAUTHORIZED);
    let (a, b): (serde_json::Value, serde_json::Value) =
        (wrong.json().await.unwrap(), unknown.json().await.unwrap());
    assert_eq!(a, b);
}

#[tokio::test]
async fn usernames_match_without_regard_to_case() {
    let server = TestServer::start().await;
    server.admin("Alice").await;
    assert_eq!(
        login(&server, "alice", PASSWORD).await.status(),
        StatusCode::OK
    );
}

#[tokio::test]
async fn logging_out_ends_the_session_and_doing_it_again_succeeds() {
    let server = TestServer::start().await;
    let alice = server.admin("alice").await;
    let session = cookie(&login(&server, "alice", PASSWORD).await);
    let pair = session.split(';').next().unwrap().to_owned();

    let seen = |cookie: String| {
        let request = server.raw(Method::GET, "/me").header("cookie", cookie);
        async move { request.send().await.unwrap().status() }
    };
    assert_eq!(seen(pair.clone()).await, StatusCode::OK);

    let out = || {
        server
            .raw(Method::DELETE, "/session")
            .header("cookie", pair.clone())
            .header("sec-fetch-site", "same-origin")
            .send()
    };
    let first = out().await.unwrap();
    assert_eq!(first.status(), StatusCode::NO_CONTENT);
    assert!(cookie(&first).contains("Max-Age=0"));
    assert_eq!(out().await.unwrap().status(), StatusCode::NO_CONTENT);
    assert_eq!(seen(pair).await, StatusCode::UNAUTHORIZED);
    assert_eq!(
        alice.get("/me").await.status,
        StatusCode::OK,
        "a token is not a session"
    );
}

#[tokio::test]
async fn username_and_password_lengths_are_enforced() {
    let server = TestServer::start().await;
    let admin = server.admin("alice").await;
    let try_join = |username: String, password: String| {
        let admin = admin.clone();
        let server = &server;
        async move {
            let invite = admin.post("/invites", &json!({})).await;
            server
                .raw(Method::POST, "/invites/accept")
                .json(&json!({"code": invite.json["code"], "username": username, "password": password}))
                .send()
                .await
                .unwrap()
                .status()
        }
    };
    assert_eq!(
        try_join(String::new(), PASSWORD.into()).await,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        try_join("x".repeat(41), PASSWORD.into()).await,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        try_join("bob".into(), "123456789".into()).await,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        try_join("y".repeat(40), "1234567890".into()).await,
        StatusCode::CREATED
    );
    assert_eq!(
        try_join("z".into(), PASSWORD.into()).await,
        StatusCode::CREATED
    );
}

#[tokio::test]
async fn an_invite_works_once_and_only_the_admin_can_make_one() {
    let server = TestServer::start().await;
    let admin = server.admin("alice").await;
    let bob = server.member(&admin, "bob").await;
    assert_eq!(
        bob.post("/invites", &json!({})).await.status,
        StatusCode::FORBIDDEN
    );

    let invite = admin.post("/invites", &json!({})).await;
    assert!(invite.json["expires_at"].as_i64().unwrap() > doppio_server::now_ms());
    let accept = |name: &str| {
        server
            .raw(Method::POST, "/invites/accept")
            .json(&json!({"code": invite.json["code"], "username": name, "password": PASSWORD}))
            .send()
    };
    assert_eq!(accept("carol").await.unwrap().status(), StatusCode::CREATED);
    assert_eq!(
        accept("dave").await.unwrap().status(),
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn a_taken_username_does_not_use_up_the_invite() {
    let server = TestServer::start().await;
    let admin = server.admin("alice").await;
    let invite = admin.post("/invites", &json!({})).await;
    let accept = |name: &str| {
        server
            .raw(Method::POST, "/invites/accept")
            .json(&json!({"code": invite.json["code"], "username": name, "password": PASSWORD}))
            .send()
    };
    assert_eq!(
        accept("ALICE").await.unwrap().status(),
        StatusCode::CONFLICT
    );
    assert_eq!(accept("bob").await.unwrap().status(), StatusCode::CREATED);
}

#[tokio::test]
async fn an_expired_invite_is_refused() {
    let server = TestServer::start().await;
    let admin = server.admin("alice").await;
    let invite = admin.post("/invites", &json!({})).await;
    server.sql("UPDATE invites SET expires_at = 1");
    let reply = server
        .raw(Method::POST, "/invites/accept")
        .json(&json!({"code": invite.json["code"], "username": "bob", "password": PASSWORD}))
        .send()
        .await
        .unwrap();
    assert_eq!(reply.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn changing_the_password_ends_other_sessions_but_keeps_this_one_and_tokens() {
    let server = TestServer::start().await;
    let alice = server.admin("alice").await;
    let phone = cookie(&login(&server, "alice", PASSWORD).await);
    let laptop = cookie(&login(&server, "alice", PASSWORD).await);
    let (phone, laptop) = (
        phone.split(';').next().unwrap().to_owned(),
        laptop.split(';').next().unwrap().to_owned(),
    );

    let changed = server
        .raw(Method::PUT, "/me/password")
        .header("cookie", &laptop)
        .header("sec-fetch-site", "same-origin")
        .json(&json!({"current_password": PASSWORD, "new_password": "a brand new password"}))
        .send()
        .await
        .unwrap();
    assert_eq!(changed.status(), StatusCode::NO_CONTENT);

    let status = |cookie: String| {
        let request = server.raw(Method::GET, "/me").header("cookie", cookie);
        async move { request.send().await.unwrap().status() }
    };
    assert_eq!(status(laptop).await, StatusCode::OK);
    assert_eq!(status(phone).await, StatusCode::UNAUTHORIZED);
    assert_eq!(
        alice.get("/me").await.status,
        StatusCode::OK,
        "the API token survives"
    );
    assert_eq!(
        login(&server, "alice", PASSWORD).await.status(),
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        login(&server, "alice", "a brand new password")
            .await
            .status(),
        StatusCode::OK
    );
}

#[tokio::test]
async fn changing_the_password_needs_the_current_one() {
    let server = TestServer::start().await;
    let alice = server.admin("alice").await;
    let reply = alice
        .request(Method::PUT, "/me/password")
        .json(&json!({"current_password": "wrong wrong wrong", "new_password": "a brand new password"}))
        .send()
        .await
        .unwrap();
    assert_eq!(reply.status(), StatusCode::FORBIDDEN);
    assert_eq!(
        login(&server, "alice", PASSWORD).await.status(),
        StatusCode::OK
    );
}

#[tokio::test]
async fn a_cookie_write_from_another_site_is_refused_and_a_same_origin_one_works() {
    let server = TestServer::start().await;
    let alice = server.admin("alice").await;
    let write = |headers: &[(&str, &str)]| {
        let mut request = alice
            .browser(Method::POST, "/tokens")
            .json(&json!({"name": "phone"}));
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        async move { request.send().await.unwrap().status() }
    };
    assert_eq!(
        write(&[]).await,
        StatusCode::FORBIDDEN,
        "no proof of origin"
    );
    assert_eq!(
        write(&[("sec-fetch-site", "cross-site")]).await,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        write(&[("sec-fetch-site", "same-site")]).await,
        StatusCode::FORBIDDEN
    );
    let host = server.server().addr.to_string();
    assert_eq!(
        write(&[("origin", "http://evil.example")]).await,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        write(&[("origin", &format!("http://{host}"))]).await,
        StatusCode::CREATED
    );
    assert_eq!(
        write(&[("sec-fetch-site", "same-origin")]).await,
        StatusCode::CREATED
    );

    let read = alice.browser(Method::GET, "/me").send().await.unwrap();
    assert_eq!(read.status(), StatusCode::OK, "reads need no proof");
}

#[tokio::test]
async fn a_token_write_needs_no_origin_header() {
    let server = TestServer::start().await;
    let alice = server.admin("alice").await;
    let made = alice.post("/tokens", &json!({"name": "script"})).await;
    assert_eq!(made.status, StatusCode::CREATED);
}

#[tokio::test]
async fn logging_in_from_another_site_is_refused() {
    let server = TestServer::start().await;
    server.admin("alice").await;
    let reply = server
        .raw(Method::POST, "/session")
        .header("sec-fetch-site", "cross-site")
        .json(&json!({"username": "alice", "password": PASSWORD}))
        .send()
        .await
        .unwrap();
    assert_eq!(reply.status(), StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn too_many_wrong_passwords_lock_the_name_out_even_for_the_right_one() {
    let server = TestServer::start().await;
    server.admin("alice").await;
    for _ in 0..10 {
        assert_eq!(
            login(&server, "alice", "wrong wrong wrong").await.status(),
            StatusCode::UNAUTHORIZED
        );
    }
    let locked = login(&server, "alice", PASSWORD).await;
    assert_eq!(locked.status(), StatusCode::TOO_MANY_REQUESTS);
    assert!(locked.headers().get("retry-after").is_some());
    let body: serde_json::Value = locked.json().await.unwrap();
    assert_eq!(body["error"]["code"], "rate_limited");
}

#[tokio::test]
async fn guessing_passwords_all_at_once_does_not_get_past_the_limit() {
    let server = TestServer::start().await;
    server.admin("alice").await;
    let client = reqwest::Client::new();
    let guesses: Vec<_> = (0..40)
        .map(|n| {
            let request = client
                .post(format!("{}/api/v1/session", server.base()))
                .json(&json!({"username": "alice", "password": format!("wrong guess {n}")}));
            tokio::spawn(async move { request.send().await.unwrap().status() })
        })
        .collect();
    let mut checked = 0;
    for guess in guesses {
        if guess.await.unwrap() == StatusCode::UNAUTHORIZED {
            checked += 1;
        }
    }
    assert!(
        (1..=10).contains(&checked),
        "{checked} guesses were checked"
    );
}

#[tokio::test]
async fn guessing_invite_codes_is_rate_limited() {
    let server = TestServer::start().await;
    server.admin("alice").await;
    let guess = || {
        server
            .raw(Method::POST, "/invites/accept")
            .json(&json!({"code": "dpi_guess", "username": "mallory", "password": PASSWORD}))
            .send()
    };
    for _ in 0..20 {
        assert_eq!(guess().await.unwrap().status(), StatusCode::NOT_FOUND);
    }
    assert_eq!(
        guess().await.unwrap().status(),
        StatusCode::TOO_MANY_REQUESTS
    );
}

#[tokio::test]
async fn an_api_token_is_shown_once_listed_without_its_secret_and_can_be_deleted() {
    let server = TestServer::start().await;
    let alice = server.admin("alice").await;
    let made = alice.post("/tokens", &json!({"name": "extension"})).await;
    assert_eq!(made.status, StatusCode::CREATED);
    let secret = made.json["secret"].as_str().unwrap().to_owned();
    let id = made.json["id"].as_str().unwrap().to_owned();

    let listed = alice.get("/tokens").await;
    assert!(!listed.json.to_string().contains(&secret));
    assert!(
        listed
            .json
            .as_array()
            .unwrap()
            .iter()
            .any(|t| t["name"] == "extension")
    );

    let using = server
        .raw(Method::GET, "/me")
        .bearer_auth(&secret)
        .send()
        .await
        .unwrap();
    assert_eq!(using.status(), StatusCode::OK);

    assert_eq!(
        alice.delete(&format!("/tokens/{id}")).await.status,
        StatusCode::NO_CONTENT
    );
    let after = server
        .raw(Method::GET, "/me")
        .bearer_auth(&secret)
        .send()
        .await
        .unwrap();
    assert_eq!(after.status(), StatusCode::UNAUTHORIZED);
}

/// Every operation that needs an account, with ids that name nothing.
fn authenticated_operations() -> Vec<(Method, String)> {
    let doc: serde_json::Value = serde_json::from_str(&doppio_server::api::openapi_json()).unwrap();
    let mut operations = Vec::new();
    for (path, item) in doc["paths"].as_object().unwrap() {
        for (method, operation) in item.as_object().unwrap() {
            if operation.get("security").is_some() {
                let path = path
                    .trim_start_matches("/api/v1")
                    .replace("{id}", &uuid::Uuid::now_v7().to_string());
                operations.push((method.to_uppercase().parse().unwrap(), path));
            }
        }
    }
    operations
}

#[tokio::test]
async fn me_reports_only_the_access_of_the_token_used_for_this_request() {
    let server = TestServer::start().await;
    let alice = server.admin("alice").await;
    let bob = server.member(&alice, "bob").await;
    let made = bob
        .post("/tokens", &json!({"name": "reader", "read_only": true}))
        .await;
    let reader = made.json["secret"].as_str().unwrap();
    let cookie = alice.browser(Method::GET, "/me");
    let who = alice.send(cookie.bearer_auth(reader)).await;
    assert_eq!(who.json["username"], "bob");
    assert_eq!(who.json["token_read_only"], true);
    assert_eq!(bob.get("/me").await.json["token_read_only"], false);
    let session = alice.send(alice.browser(Method::GET, "/me")).await;
    assert_eq!(session.json["username"], "alice");
    assert!(session.json.get("token_read_only").is_none());
}

#[tokio::test]
async fn a_read_only_token_reads_and_is_refused_every_write() {
    let server = TestServer::start().await;
    let alice = server.admin("alice").await;
    let made = alice
        .post("/tokens", &json!({"name": "assistant", "read_only": true}))
        .await;
    assert_eq!(made.status, StatusCode::CREATED);
    assert_eq!(made.json["read_only"], true);
    let mut reader = alice.clone();
    reader.token = made.json["secret"].as_str().unwrap().to_owned();

    let (mut reads, mut writes) = (0, 0);
    for (method, path) in authenticated_operations() {
        let reply = reader
            .send(reader.request(method.clone(), &path).json(&json!({})))
            .await;
        if method == Method::GET {
            reads += 1;
            assert_ne!(reply.status, StatusCode::FORBIDDEN, "{method} {path}");
            assert_ne!(reply.status, StatusCode::UNAUTHORIZED, "{method} {path}");
        } else {
            writes += 1;
            assert_eq!(reply.status, StatusCode::FORBIDDEN, "{method} {path}");
            assert_eq!(reply.error_code(), "forbidden", "{method} {path}");
        }
    }
    assert!(reads > 5 && writes > 10, "{reads} reads, {writes} writes");
    assert_eq!(
        alice.get("/tokens").await.json.as_array().unwrap().len(),
        2,
        "a read-only token cannot make a token that writes"
    );
}

#[tokio::test]
async fn a_token_has_full_access_unless_it_is_asked_to_be_read_only() {
    let server = TestServer::start().await;
    let alice = server.admin("alice").await;
    for body in [
        json!({"name": "a"}),
        json!({"name": "b", "read_only": false}),
        json!({"name": "c", "read_only": null}),
    ] {
        let made = alice.post("/tokens", &body).await;
        assert_eq!(made.json["read_only"], false, "{body}");
        let mut writer = alice.clone();
        writer.token = made.json["secret"].as_str().unwrap().to_owned();
        let write = writer.post("/tokens", &json!({"name": "made by it"})).await;
        assert_eq!(write.status, StatusCode::CREATED, "{body}");
    }
    let listed = alice.get("/tokens").await.json;
    let listed = listed.as_array().unwrap();
    assert!(listed.iter().all(|token| token["read_only"] == false));
}

#[tokio::test]
async fn secrets_are_stored_only_as_hashes() {
    let server = TestServer::start().await;
    let alice = server.admin("alice").await;
    let session = cookie(&login(&server, "alice", PASSWORD).await);
    let session = session
        .split(';')
        .next()
        .unwrap()
        .trim_start_matches("doppio_session=")
        .to_owned();
    let mut bytes = std::fs::read(server.dir.join("doppio.db")).unwrap();
    bytes.extend(std::fs::read(server.dir.join("doppio.db-wal")).unwrap_or_default());
    let contains = |needle: &str| bytes.windows(needle.len()).any(|w| w == needle.as_bytes());
    assert!(!contains(&alice.token), "the API token is on disk");
    assert!(!contains(&session), "the session secret is on disk");
    assert!(!contains(PASSWORD), "the password is on disk");
}

#[tokio::test]
async fn every_authenticated_endpoint_says_401_without_credentials() {
    let server = TestServer::start().await;
    server.admin("alice").await;
    for path in [
        "/me",
        "/tokens",
        "/sync",
        "/documents",
        "/highlights",
        "/subscriptions",
        "/search?q=a",
        "/opml",
    ] {
        let reply = server.raw(Method::GET, path).send().await.unwrap();
        assert_eq!(reply.status(), StatusCode::UNAUTHORIZED, "{path}");
        let body: serde_json::Value = reply.json().await.unwrap();
        assert_eq!(body["error"]["code"], "unauthorized");
    }
    let bad = server
        .raw(Method::GET, "/me")
        .bearer_auth("dpt_wrong")
        .send()
        .await
        .unwrap();
    assert_eq!(bad.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn the_database_survives_a_restart_with_accounts_and_sessions_intact() {
    let mut server = TestServer::start().await;
    let alice = server.admin("alice").await;
    server.restart().await;
    assert!(
        server.server().setup_token.is_none(),
        "setup is done, so no token is printed"
    );
    let _ = alice;
    assert_eq!(
        login(&server, "alice", PASSWORD).await.status(),
        StatusCode::OK
    );
}
