//! Images, which come only through the signed proxy.

use std::time::Duration;

use doppio_server::test_support::{Account, TestServer};
use reqwest::StatusCode;
use serde_json::json;
use uuid::Uuid;

use crate::origin::{Origin, Route};

fn image_urls(html: &str) -> Vec<String> {
    html.split("src=\"")
        .skip(1)
        .filter_map(|rest| rest.split('"').next())
        .map(|src| src.replace("&amp;", "&"))
        .collect()
}

/// Saves a page with these images and returns the paths they are read by.
async fn images_of_a_page(account: &Account, tags: &str) -> Vec<String> {
    let page = format!(
        "<html><head><title>Many</title></head><body><article><p>{}</p>{tags}</article></body></html>",
        crate::fixtures::words("many", 200)
    );
    let path = format!("/documents/{}", Uuid::now_v7());
    let save = json!({"url": "https://many.test/a", "html": page, "at": 1});
    account.put(&path, &save).await;
    let content = account.get(&format!("{path}/content")).await.json;
    image_urls(content["html"].as_str().unwrap())
        .iter()
        .map(|url| url.trim_start_matches("/api/v1").to_owned())
        .collect()
}

async fn ask_and_give_up(server: &TestServer, account: &Account, paths: &[String]) {
    let impatient = reqwest::Client::builder()
        .timeout(Duration::from_millis(50))
        .build()
        .unwrap();
    for path in paths {
        let outcome = impatient
            .get(format!("{}/api/v1{path}", server.base()))
            .bearer_auth(&account.token)
            .send()
            .await;
        assert!(outcome.is_err(), "the client gave up");
    }
}

#[tokio::test]
async fn images_in_bodies_go_through_signed_urls_and_come_back_as_what_they_really_are() {
    let server = TestServer::start().await;
    let origin = Origin::start().await;
    let alice = server.admin("alice").await;
    origin.set(
        "/pic.png",
        Route::new(200, "text/html", crate::fixtures::PNG),
    );
    origin.set(
        "/evil.svg",
        Route::new(200, "image/svg+xml", "<svg onload=alert(1)/>"),
    );
    origin.set(
        "/page.png",
        Route::image("<html><script>alert(1)</script></html>"),
    );
    let page = format!(
        "<html><head><title>Pics</title><meta property=\"og:image\" content=\"{}\"></head><body><article><h1>Pics</h1><p>{}</p><img src=\"{}\"><img src=\"{}\"><img src=\"{}\"></article></body></html>",
        origin.url("/pic.png"),
        crate::fixtures::words("pic", 200),
        origin.url("/pic.png"),
        origin.url("/evil.svg"),
        origin.url("/page.png"),
    );
    let id = Uuid::now_v7();
    alice
        .put(
            &format!("/documents/{id}"),
            &json!({"url": "https://pics.test/a", "html": page, "at": 1}),
        )
        .await;
    let doc = alice.get(&format!("/documents/{id}")).await.json;
    let body = alice.get(&format!("/documents/{id}/content")).await.json;
    let html = body["html"].as_str().unwrap();
    assert!(
        !html.contains(&origin.addr.to_string()),
        "no raw origin address in the body"
    );
    let urls = image_urls(html);
    assert_eq!(urls.len(), 3);
    assert!(
        urls.iter().all(|url| url.starts_with("/api/v1/images/")),
        "{urls:?}"
    );
    if let Some(cover) = doc["image_url"].as_str() {
        assert!(cover.starts_with("/api/v1/images/"));
    }

    let fetch = |path: String| {
        let alice = alice.clone();
        async move {
            alice
                .send(alice.request(reqwest::Method::GET, path.trim_start_matches("/api/v1")))
                .await
        }
    };
    let ok = alice
        .request(reqwest::Method::GET, urls[0].trim_start_matches("/api/v1"))
        .send()
        .await
        .unwrap();
    assert_eq!(ok.status(), StatusCode::OK);
    assert_eq!(
        ok.headers()["content-type"],
        "image/png",
        "the magic bytes decide, not the origin"
    );
    assert_eq!(ok.headers()["x-content-type-options"], "nosniff");
    assert!(
        ok.headers()["content-security-policy"]
            .to_str()
            .unwrap()
            .contains("default-src 'none'")
    );
    assert!(
        ok.headers()["cache-control"]
            .to_str()
            .unwrap()
            .contains("immutable")
    );
    assert_eq!(ok.bytes().await.unwrap().as_ref(), crate::fixtures::PNG);

    assert_eq!(
        fetch(urls[1].clone()).await.status,
        StatusCode::NOT_FOUND,
        "svg is never served"
    );
    assert_eq!(
        fetch(urls[2].clone()).await.status,
        StatusCode::NOT_FOUND,
        "html named png is never served"
    );

    let forged = urls[0].replacen("/images/", "/images/AAAA", 1);
    assert_eq!(fetch(forged).await.status, StatusCode::NOT_FOUND);
    let unsigned = format!(
        "/api/v1/images/x/{}",
        origin
            .url("/pic.png")
            .replace(':', "%3A")
            .replace('/', "%2F")
    );
    assert_eq!(fetch(unsigned).await.status, StatusCode::NOT_FOUND);
    let stranger = reqwest::Client::new()
        .get(format!("{}{}", server.base(), urls[0]))
        .send()
        .await
        .unwrap();
    assert_eq!(stranger.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn an_image_is_fetched_once_for_many_concurrent_requests_and_then_comes_from_disk() {
    let server = TestServer::start().await;
    let origin = Origin::start().await;
    let alice = server.admin("alice").await;
    origin.set(
        "/slow.png",
        Route::image(crate::fixtures::PNG).delay(Duration::from_millis(300)),
    );
    let page = format!(
        "<html><head><title>One</title></head><body><article><p>{}</p><img src=\"{}\"></article></body></html>",
        crate::fixtures::words("one", 200),
        origin.url("/slow.png")
    );
    let id = Uuid::now_v7();
    alice
        .put(
            &format!("/documents/{id}"),
            &json!({"url": "https://one.test/a", "html": page, "at": 1}),
        )
        .await;
    let html = alice.get(&format!("/documents/{id}/content")).await.json["html"]
        .as_str()
        .unwrap()
        .to_owned();
    let path = image_urls(&html)[0]
        .trim_start_matches("/api/v1")
        .to_owned();
    let replies = futures_util::future::join_all((0..12).map(|_| alice.get(&path))).await;
    assert!(replies.iter().all(|reply| reply.status == StatusCode::OK));
    assert_eq!(origin.hit_count("/slow.png"), 1);
    alice.get(&path).await;
    assert_eq!(
        origin.hit_count("/slow.png"),
        1,
        "the second look is a disk hit"
    );
}

#[tokio::test]
async fn an_image_larger_than_the_cache_does_not_push_out_one_that_fits() {
    let png = crate::fixtures::PNG;
    let server =
        TestServer::start_custom(|config, _| config.image_cache_bytes = png.len() as u64).await;
    let origin = Origin::start().await;
    let alice = server.admin("alice").await;
    origin.set("/small", Route::image(png));
    origin.set("/large", Route::image([png, png].concat()));
    let paths = images_of_a_page(
        &alice,
        &format!(
            r#"<img src="{}"><img src="{}">"#,
            origin.url("/small"),
            origin.url("/large")
        ),
    )
    .await;
    assert_eq!(paths.len(), 2);
    for path in paths.iter().cycle().take(4) {
        assert_eq!(alice.get(path).await.status, StatusCode::OK);
    }
    assert_eq!(origin.hit_count("/small"), 1);
    assert_eq!(origin.hit_count("/large"), 2);
}

#[tokio::test]
async fn when_only_one_image_fits_the_cache_keeps_the_last_one() {
    let png = crate::fixtures::PNG;
    let server =
        TestServer::start_custom(|config, _| config.image_cache_bytes = png.len() as u64).await;
    let origin = Origin::start().await;
    let alice = server.admin("alice").await;
    origin.set("/first", Route::image(png));
    origin.set("/second", Route::image(png));
    let paths = images_of_a_page(
        &alice,
        &format!(
            r#"<img src="{}"><img src="{}">"#,
            origin.url("/first"),
            origin.url("/second")
        ),
    )
    .await;
    for i in [0, 1, 1, 0, 0] {
        assert_eq!(alice.get(&paths[i]).await.status, StatusCode::OK);
    }
    assert_eq!(origin.hit_count("/second"), 1);
    assert_eq!(origin.hit_count("/first"), 2);
}

#[tokio::test]
async fn shrinking_the_cache_removes_an_oversized_image_before_older_ones_that_fit() {
    let png = crate::fixtures::PNG;
    let small = ["a".repeat(64), format!("aa{}", "b".repeat(62))];
    let large = format!("aa{}", "c".repeat(62));
    let server = TestServer::start_custom(|config, _| {
        let dir = config.data_dir.join("images/aa");
        std::fs::create_dir_all(&dir).unwrap();
        for name in &small {
            std::fs::write(dir.join(name), png).unwrap();
            std::fs::File::open(dir.join(name))
                .unwrap()
                .set_modified(std::time::UNIX_EPOCH)
                .unwrap();
        }
        std::fs::write(dir.join(&large), png.repeat(3)).unwrap();
        config.image_cache_bytes = 2 * png.len() as u64;
    })
    .await;
    let dir = server.dir.join("images/aa");
    for name in small {
        assert_eq!(std::fs::read(dir.join(name)).unwrap(), png);
    }
    assert!(!dir.join(large).exists());
}

#[tokio::test]
async fn an_existing_image_cache_respects_a_smaller_limit_on_startup() {
    let server = TestServer::start_custom(|config, _| {
        let dir = config.data_dir.join("images/aa");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a".repeat(64)), crate::fixtures::PNG).unwrap();
        std::fs::write(dir.join("notes"), b"unrelated").unwrap();
        config.image_cache_bytes = 0;
    })
    .await;
    let dir = server.dir.join("images/aa");
    assert!(!dir.join("a".repeat(64)).exists());
    assert_eq!(std::fs::read(dir.join("notes")).unwrap(), b"unrelated");
}

#[tokio::test]
async fn images_asked_for_and_abandoned_do_not_use_up_the_places_for_the_next_image() {
    let server = TestServer::start().await;
    let origin = Origin::start().await;
    let alice = server.admin("alice").await;
    let mut tags = String::new();
    for n in 0..12 {
        origin.set(
            &format!("/slow{n}.png"),
            Route::image(crate::fixtures::PNG).delay(Duration::from_millis(300)),
        );
        tags += &format!("<img src=\"{}\">", origin.url(&format!("/slow{n}.png")));
    }
    origin.set("/fast.png", Route::image(crate::fixtures::PNG));
    tags += &format!("<img src=\"{}\">", origin.url("/fast.png"));
    let paths = images_of_a_page(&alice, &tags).await;
    assert_eq!(paths.len(), 13);
    ask_and_give_up(&server, &alice, &paths[..12]).await;
    let patient = tokio::time::timeout(Duration::from_secs(5), alice.get(&paths[12]))
        .await
        .expect("the next image is not stuck behind abandoned ones");
    assert_eq!(patient.status, StatusCode::OK);
}

#[tokio::test]
async fn images_on_two_sites_that_never_answer_leave_places_for_other_images() {
    let server = TestServer::start().await;
    let (slow, good) = (Origin::start().await, Origin::start_elsewhere().await);
    let alice = server.admin("alice").await;
    slow.set("/x.png", Route::image(crate::fixtures::PNG).hang());
    good.set("/ok.png", Route::image(crate::fixtures::PNG));
    let images: String = (0..12)
        .flat_map(|n| {
            let path = format!("/x.png?{n}");
            [slow.url(&path), slow.localhost_url(&path)]
        })
        .chain([good.url("/ok.png")])
        .map(|url| format!("<img src=\"{url}\">"))
        .collect();
    let paths = images_of_a_page(&alice, &images).await;
    assert_eq!(paths.len(), 25);
    ask_and_give_up(&server, &alice, &paths[..24]).await;
    let other = tokio::time::timeout(Duration::from_secs(5), alice.get(&paths[24]))
        .await
        .expect("a place is free");
    assert_eq!(other.status, StatusCode::OK);
}
