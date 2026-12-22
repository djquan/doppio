use std::time::{Duration, Instant};

use doppio_server::fetch::{AddressPolicy, Conditional, FetchError, FetchLimits, Fetcher, Kind};
use url::Url;

use crate::origin::{Origin, Route};

fn fetcher(policy: AddressPolicy) -> Fetcher {
    Fetcher::new(policy, FetchLimits::default()).unwrap()
}

fn quick(policy: AddressPolicy, timeout_ms: u64) -> Fetcher {
    let limits = FetchLimits {
        timeout: Duration::from_millis(timeout_ms),
        ..FetchLimits::default()
    };
    Fetcher::new(policy, limits).unwrap()
}

async fn get(fetcher: &Fetcher, url: &str) -> Result<doppio_server::fetch::Fetched, FetchError> {
    fetcher
        .get(
            &Url::parse(url).unwrap(),
            Kind::Page,
            Conditional::default(),
        )
        .await
}

#[tokio::test]
async fn an_address_in_any_private_or_reserved_range_is_refused_before_a_connection_is_made() {
    let fetcher = fetcher(AddressPolicy::PublicOnly);
    for address in [
        "http://127.0.0.1:9/",
        "http://127.255.0.9/",
        "http://0.0.0.0/",
        "http://10.1.2.3/",
        "http://172.16.0.1/",
        "http://172.31.255.254/",
        "http://192.168.0.1/",
        "http://169.254.169.254/latest/meta-data",
        "http://100.64.0.1/",
        "http://100.100.100.100/",
        "http://192.0.2.1/",
        "http://198.51.100.1/",
        "http://203.0.113.1/",
        "http://198.18.0.1/",
        "http://224.0.0.1/",
        "http://240.0.0.1/",
        "http://255.255.255.255/",
        "http://2130706433/",
        "http://0x7f.1/",
        "http://[::1]:9/",
        "http://[::]/",
        "http://[fc00::1]/",
        "http://[fd00::1]/",
        "http://[fe80::1]/",
        "http://[ff02::1]/",
        "http://[2001:db8::1]/",
        "http://[::ffff:127.0.0.1]/",
        "http://[::ffff:7f00:1]/",
        "http://[::7f00:1]/",
        "http://[2002:7f00:1::]/",
        "http://[2001:0:4136:e378:8000:63bf:3fff:fdd2]/",
        "http://[64:ff9b::7f00:1]/",
    ] {
        assert_eq!(
            get(&fetcher, address).await.unwrap_err(),
            FetchError::Blocked,
            "{address}"
        );
    }
}

#[tokio::test]
async fn a_hostname_that_resolves_to_a_private_address_is_refused_and_never_contacted() {
    let origin = Origin::start().await;
    origin.set("/", Route::html("secret"));
    let fetcher = fetcher(AddressPolicy::PublicOnly);
    let outcome = get(&fetcher, &origin.localhost_url("/")).await;
    assert_eq!(outcome.unwrap_err(), FetchError::Blocked);
    assert_eq!(origin.all_hits(), 0, "the origin saw no request");
}

#[tokio::test]
async fn a_redirect_to_a_private_address_is_refused_even_when_the_first_hop_was_allowed() {
    let origin = Origin::start().await;
    let allowed = AddressPolicy::PublicOr(vec!["127.0.0.1".parse().unwrap()]);
    let fetcher = fetcher(allowed);
    origin.set("/ok", Route::html("fine"));
    assert_eq!(get(&fetcher, &origin.url("/ok")).await.unwrap().status, 200);
    for target in [
        "http://10.0.0.1/",
        "http://169.254.169.254/latest/meta-data/",
        "http://100.64.1.1/",
        "http://127.0.0.2:1/",
        "http://[::1]:1/",
        "http://[::ffff:10.0.0.1]/",
        "http://[fe80::1]/",
    ] {
        origin.set("/hop", Route::redirect(302, target));
        let outcome = get(&fetcher, &origin.url("/hop")).await;
        assert_eq!(outcome.unwrap_err(), FetchError::Blocked, "{target}");
    }
    assert_eq!(
        origin.hit_count("/ok"),
        1,
        "only the allowed fetch reached /ok"
    );
}

#[tokio::test]
async fn only_http_and_https_without_a_username_or_password_are_fetched() {
    let fetcher = fetcher(AddressPolicy::AllowPrivate);
    for (address, expected) in [
        ("ftp://example.test/x", FetchError::Scheme),
        ("file:///etc/passwd", FetchError::Scheme),
        ("gopher://example.test/", FetchError::Scheme),
        ("http://user:pw@127.0.0.1:9/", FetchError::Credentials),
        ("http://user@127.0.0.1:9/", FetchError::Credentials),
    ] {
        assert_eq!(
            get(&fetcher, address).await.unwrap_err(),
            expected,
            "{address}"
        );
    }
    let origin = Origin::start().await;
    origin.set("/to-ftp", Route::redirect(302, "ftp://example.test/x"));
    origin.set("/to-creds", Route::redirect(302, "http://a:b@127.0.0.1:9/"));
    assert_eq!(
        get(&fetcher, &origin.url("/to-ftp")).await.unwrap_err(),
        FetchError::Scheme
    );
    assert_eq!(
        get(&fetcher, &origin.url("/to-creds")).await.unwrap_err(),
        FetchError::Credentials
    );
}

#[tokio::test]
async fn the_private_network_switch_lifts_only_the_address_check() {
    let origin = Origin::start().await;
    origin.set("/page", Route::html("reachable"));
    origin.set("/big", Route::html(vec![b'x'; 6 * 1024 * 1024]));
    let open = fetcher(AddressPolicy::AllowPrivate);
    assert_eq!(
        get(&open, &origin.url("/page")).await.unwrap().body,
        b"reachable"
    );
    assert_eq!(
        get(&open, &origin.url("/big")).await.unwrap_err(),
        FetchError::TooLarge,
        "the size cap still applies"
    );
    assert_eq!(
        get(&open, "ftp://127.0.0.1/").await.unwrap_err(),
        FetchError::Scheme
    );
}

#[tokio::test]
async fn up_to_five_redirects_are_followed_and_a_sixth_or_a_loop_is_not() {
    let origin = Origin::start().await;
    let fetcher = fetcher(AddressPolicy::AllowPrivate);
    for n in 0..5 {
        origin.set(
            &format!("/r{n}"),
            Route::redirect(302, &format!("/r{}", n + 1)),
        );
    }
    origin.set("/r5", Route::html("arrived"));
    let reached = get(&fetcher, &origin.url("/r0")).await.unwrap();
    assert_eq!(reached.body, b"arrived");
    assert!(reached.url.path() == "/r5");

    origin.set("/r5", Route::redirect(302, "/r6"));
    origin.set("/r6", Route::html("too far"));
    assert_eq!(
        get(&fetcher, &origin.url("/r0")).await.unwrap_err(),
        FetchError::Redirects
    );

    origin.set("/a", Route::redirect(302, "/b"));
    origin.set("/b", Route::redirect(302, "/a"));
    assert_eq!(
        get(&fetcher, &origin.url("/a")).await.unwrap_err(),
        FetchError::Redirects
    );
    origin.set("/nowhere", Route::status(302));
    assert_eq!(
        get(&fetcher, &origin.url("/nowhere")).await.unwrap_err(),
        FetchError::BadRedirect
    );
}

#[tokio::test]
async fn only_a_chain_of_permanent_redirects_says_where_the_page_moved() {
    let origin = Origin::start().await;
    let fetcher = fetcher(AddressPolicy::AllowPrivate);
    origin.set("/old", Route::redirect(301, "/mid"));
    origin.set("/mid", Route::redirect(308, "/new"));
    origin.set("/new", Route::html("here"));
    let moved = get(&fetcher, &origin.url("/old")).await.unwrap();
    assert_eq!(moved.moved_to.unwrap().path(), "/new");

    origin.set("/temp", Route::redirect(302, "/new"));
    assert!(
        get(&fetcher, &origin.url("/temp"))
            .await
            .unwrap()
            .moved_to
            .is_none()
    );
    origin.set("/mixed", Route::redirect(301, "/temp"));
    assert!(
        get(&fetcher, &origin.url("/mixed"))
            .await
            .unwrap()
            .moved_to
            .is_none()
    );
    assert!(
        get(&fetcher, &origin.url("/new"))
            .await
            .unwrap()
            .moved_to
            .is_none()
    );
}

#[tokio::test]
async fn conditional_headers_are_sent_to_the_first_host_and_not_forwarded_to_another() {
    let origin = Origin::start().await;
    let fetcher = fetcher(AddressPolicy::AllowPrivate);
    origin.set(
        "/start",
        Route::redirect(302, &origin.localhost_url("/other")),
    );
    origin.set("/other", Route::html("elsewhere"));
    let url = Url::parse(&origin.url("/start")).unwrap();
    let conditional = Conditional {
        etag: Some("\"abc\""),
        last_modified: Some("Wed, 21 Oct 2015 07:28:00 GMT"),
    };
    fetcher.get(&url, Kind::Page, conditional).await.unwrap();
    let first = &origin.hits("/start")[0].headers;
    assert_eq!(first.get("if-none-match").unwrap(), "\"abc\"");
    assert!(first.contains_key("if-modified-since"));
    let second = &origin.hits("/other")[0].headers;
    assert!(!second.contains_key("if-none-match"), "{second:?}");
    assert!(!second.contains_key("if-modified-since"));
}

#[tokio::test]
async fn a_body_over_the_cap_is_refused_whether_it_is_plain_or_a_compressed_bomb() {
    let origin = Origin::start().await;
    let fetcher = fetcher(AddressPolicy::AllowPrivate);
    origin.set("/ok", Route::html(vec![b'a'; 4 * 1024 * 1024]));
    assert_eq!(
        get(&fetcher, &origin.url("/ok")).await.unwrap().body.len(),
        4 * 1024 * 1024
    );
    origin.set("/huge", Route::html(vec![b'a'; 6 * 1024 * 1024]));
    assert_eq!(
        get(&fetcher, &origin.url("/huge")).await.unwrap_err(),
        FetchError::TooLarge
    );
    origin.set("/bomb", Route::html(vec![0u8; 200 * 1024 * 1024]).gzip());
    let started = Instant::now();
    assert_eq!(
        get(&fetcher, &origin.url("/bomb")).await.unwrap_err(),
        FetchError::TooLarge
    );
    assert!(started.elapsed() < Duration::from_secs(10));
    origin.set("/gzip", Route::html("small and compressed").gzip());
    assert_eq!(
        get(&fetcher, &origin.url("/gzip")).await.unwrap().body,
        b"small and compressed"
    );
}

#[tokio::test]
async fn an_image_may_be_larger_than_a_page_but_not_over_ten_megabytes() {
    let origin = Origin::start().await;
    let fetcher = fetcher(AddressPolicy::AllowPrivate);
    let image = |bytes: usize| Route::image(vec![0u8; bytes]);
    origin.set("/nine", image(9 * 1024 * 1024));
    origin.set("/eleven", image(11 * 1024 * 1024));
    let fetch = |path: &str| {
        let fetcher = fetcher.clone();
        let url = Url::parse(&origin.url(path)).unwrap();
        async move { fetcher.get(&url, Kind::Image, Conditional::default()).await }
    };
    assert_eq!(fetch("/nine").await.unwrap().body.len(), 9 * 1024 * 1024);
    assert_eq!(fetch("/eleven").await.unwrap_err(), FetchError::TooLarge);
}

#[tokio::test]
async fn a_slow_answer_a_dripping_body_and_a_hung_connection_all_end_at_the_time_cap() {
    let origin = Origin::start().await;
    let fetcher = quick(AddressPolicy::AllowPrivate, 400);
    origin.set("/slow", Route::html("late").delay(Duration::from_secs(5)));
    origin.set("/hang", Route::html("never").hang());
    origin.set(
        "/drip",
        Route::html(vec![b'x'; 64 * 40]).drip(Duration::from_millis(100)),
    );
    for path in ["/slow", "/hang", "/drip"] {
        let started = Instant::now();
        assert_eq!(
            get(&fetcher, &origin.url(path)).await.unwrap_err(),
            FetchError::Timeout,
            "{path}"
        );
        assert!(started.elapsed() < Duration::from_secs(3), "{path}");
    }
}

#[tokio::test]
async fn a_body_cut_short_is_an_error_not_a_short_page() {
    let origin = Origin::start().await;
    let fetcher = fetcher(AddressPolicy::AllowPrivate);
    origin.set("/cut", Route::html(vec![b'x'; 10_000]).truncated_after(100));
    assert_eq!(
        get(&fetcher, &origin.url("/cut")).await.unwrap_err(),
        FetchError::Interrupted
    );
}

#[tokio::test]
async fn a_refused_connection_and_an_unknown_name_are_told_apart_and_both_may_be_retried() {
    let fetcher = fetcher(AddressPolicy::AllowPrivate);
    let closed = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = closed.local_addr().unwrap().port();
    drop(closed);
    let refused = get(&fetcher, &format!("http://127.0.0.1:{port}/"))
        .await
        .unwrap_err();
    assert_eq!(refused, FetchError::Connect);
    assert!(refused.is_transient());
    let unknown = get(&fetcher, "http://no-such-host.invalid/")
        .await
        .unwrap_err();
    assert_eq!(unknown, FetchError::NameNotFound);
    assert!(unknown.is_transient());
    assert!(!FetchError::Blocked.is_transient());
}

#[tokio::test]
async fn requests_look_like_a_browser_and_carry_no_cookies_between_them() {
    let origin = Origin::start().await;
    let fetcher = fetcher(AddressPolicy::AllowPrivate);
    origin.set(
        "/",
        Route::html("hi").header("set-cookie", "session=abc; Path=/"),
    );
    get(&fetcher, &origin.url("/")).await.unwrap();
    get(&fetcher, &origin.url("/")).await.unwrap();
    let hits = origin.hits("/");
    let headers = &hits[1].headers;
    assert!(
        headers["user-agent"].starts_with("Mozilla/5.0"),
        "{headers:?}"
    );
    assert!(headers["accept"].contains("text/html"));
    assert!(headers.contains_key("accept-language"));
    assert!(headers["accept-encoding"].contains("gzip"));
    assert!(
        !headers.contains_key("cookie"),
        "no cookie jar: {headers:?}"
    );
}

#[tokio::test]
async fn a_status_other_than_success_comes_back_with_the_headers_that_say_when_to_return() {
    let origin = Origin::start().await;
    let fetcher = fetcher(AddressPolicy::AllowPrivate);
    origin.set("/busy", Route::status(429).header("retry-after", "120"));
    let busy = get(&fetcher, &origin.url("/busy")).await.unwrap();
    assert_eq!(busy.status, 429);
    assert_eq!(busy.retry_after, Some(Duration::from_secs(120)));
    origin.set(
        "/cached",
        Route::html("x").header("cache-control", "public, max-age=7200"),
    );
    let cached = get(&fetcher, &origin.url("/cached")).await.unwrap();
    assert_eq!(cached.max_age, Some(Duration::from_secs(7200)));
    origin.set("/gone", Route::status(410));
    assert_eq!(
        get(&fetcher, &origin.url("/gone")).await.unwrap().status,
        410
    );
}
