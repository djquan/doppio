//! Newsletters, from a mail server that speaks IMAP over TLS on a real port.

use std::collections::BTreeSet;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use doppio_server::app::Server;
use doppio_server::clock::Clock;
use doppio_server::config::Config;
use doppio_server::fetch::AddressPolicy;
use doppio_server::mail::{Password, Passwords};
use doppio_server::parser::Parser;
use doppio_server::test_support::imap::{self, Faults, ImapServer, MailFolder};
use doppio_server::test_support::{Account, Reply, TestServer, built_binary, with_query};
use doppio_server::work::Runtime;
use reqwest::{Method, StatusCode};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::fixtures::{Item, article_page, date, rss, words};
use crate::mcp::Assistant;
use crate::origin::{Origin, Route};

const USER: &str = "reader@example.org";
const APP_PASSWORD: &str = "abcd efgh ijkl mnop";
const MINUTE: i64 = 60 * 1000;
const DAY: i64 = 24 * 60 * MINUTE;

struct Mailroom {
    server: TestServer,
    alice: Account,
    imap: ImapServer,
}

impl Mailroom {
    async fn new() -> Self {
        Self::custom(|_, _| {}).await
    }

    async fn custom(tweak: impl FnOnce(&mut Config, &mut Runtime)) -> Self {
        let imap = ImapServer::start().await;
        imap.add_account(USER, APP_PASSWORD);
        let server = TestServer::start_custom(|config, runtime| {
            runtime.mail_tls = Some(imap::trust());
            tweak(config, runtime);
        })
        .await;
        let alice = server.admin("alice").await;
        Self {
            server,
            alice,
            imap,
        }
    }

    async fn restart(&mut self) {
        self.server.restart().await;
        self.alice = self.server.rejoin(&self.alice);
    }

    async fn connected() -> Self {
        let room = Self::new().await;
        room.connect().await;
        room
    }

    fn account(&self) -> Value {
        json!({
            "host": imap::HOST, "port": self.imap.addr.port(),
            "username": USER, "password": APP_PASSWORD,
        })
    }

    async fn connect(&self) {
        let reply = self.alice.put("/mailbox", &self.account()).await;
        assert_eq!(reply.status, StatusCode::OK, "{}", reply.json);
        self.server.settle().await;
    }

    async fn put_with(&self, changes: Value) -> Reply {
        let mut account = self.account();
        for (key, value) in changes.as_object().unwrap() {
            account[key] = value.clone();
        }
        self.alice.put("/mailbox", &account).await
    }

    fn now(&self) -> i64 {
        self.server.clock.now()
    }

    fn arrive(&self, raw: &str) -> u32 {
        let at = self.now();
        self.imap.deliver(USER, "INBOX", raw.as_bytes(), at)
    }

    /// Moves the clock to the next regular check and runs it.
    async fn next_check(&self) {
        self.server.advance(11 * MINUTE);
        self.server.settle().await;
    }

    async fn mailbox(&self) -> Value {
        self.alice.get("/mailbox").await.json
    }

    async fn documents(&self) -> Vec<Value> {
        let page = self.alice.get("/documents?limit=200").await.json;
        page["documents"].as_array().unwrap().clone()
    }

    async fn titles(&self) -> Vec<String> {
        let mut titles: Vec<String> = self
            .documents()
            .await
            .iter()
            .map(|doc| doc["title"].as_str().unwrap().to_owned())
            .collect();
        titles.sort();
        titles
    }

    async fn senders(&self) -> Vec<Value> {
        self.alice
            .get("/subscriptions")
            .await
            .json
            .as_array()
            .unwrap()
            .clone()
    }

    fn inbox(&self) -> MailFolder {
        self.imap.folder(USER, "INBOX")
    }

    fn password_files(&self) -> Vec<PathBuf> {
        files_in(&self.server.dir.join("mailboxes"))
    }
}

fn files_in(dir: &std::path::Path) -> Vec<PathBuf> {
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .map(|entry| entry.unwrap().path())
        .collect()
}

fn mail(from: &str, subject: &str, id: &str) -> String {
    mail_with(from, subject, id, &words("espresso", 40))
}

fn mail_with(from: &str, subject: &str, id: &str, text: &str) -> String {
    format!(
        "From: {from}\r\nTo: {USER}\r\nSubject: {subject}\r\nMessage-ID: <{id}>\r\n\
         Content-Type: text/html; charset=utf-8\r\n\r\n\
         <table><tr><td><p>{text}</p></td></tr></table>\r\n"
    )
}

const SPANS: &str = "Spans <Spans@Example.com>";
const KETTLE: &str = "Kettle <news@kettle.example>";

#[tokio::test]
async fn newsletters_without_images_keep_links_and_descriptions_but_no_tracking_requests() {
    let room = Mailroom::custom(|config, _| config.newsletter_images = false).await;
    let text = r#"Here is the forecast for the coming week in the valley.
        <a href="https://example.org/details"><img src="https://media.example/individual-id" alt="Forecast &amp; tide chart"></a>
        <img src="//media.example/individual-id-2" alt="&lt;img src='https://example.org/injected'&gt;">
        <img src="https://media.example/individual-id-3" width="1" height="1" alt="Beacon">"#;
    room.arrive(&mail_with(KETTLE, "Weather", "one@x", text));
    room.connect().await;
    room.arrive(&mail_with(
        KETTLE,
        "Photo",
        "two@x",
        r#"<img src="https://media.example/individual-id-4" width="640">"#,
    ));
    room.next_check().await;
    let docs = room.documents().await;
    assert_eq!(docs.len(), 2);
    for doc in docs {
        let id = doc["id"].as_str().unwrap();
        let content = room.alice.get(&format!("/documents/{id}/content")).await;
        let html = content.json["html"].as_str().unwrap();
        for forbidden in ["<img", "/api/v1/images/", "individual-id", "Beacon"] {
            assert!(!html.contains(forbidden), "{html}");
        }
        assert!(!doc.to_string().contains("individual-id"));
        if doc["title"] == "Weather" {
            assert!(html.contains("coming week"), "{html}");
            assert!(html.contains("https://example.org/details"), "{html}");
            assert!(html.contains("Forecast &amp; tide chart"), "{html}");
            assert!(html.contains("&lt;img"), "{html}");
        } else {
            assert_eq!(doc["title"], "Photo");
            assert!(html.contains("[Image omitted]"), "{html}");
        }
    }
    let saved = Uuid::now_v7();
    let page = json!({"url": "https://example.org/weather", "html": format!("<p>{text}</p>"), "at": room.now()});
    let reply = room.alice.put(&format!("/documents/{saved}"), &page).await;
    assert_eq!(reply.status, StatusCode::CREATED, "{}", reply.json);
    let content = room.alice.get(&format!("/documents/{saved}/content")).await;
    assert!(
        content.json["html"]
            .as_str()
            .unwrap()
            .contains("/api/v1/images/")
    );
}

#[tokio::test]
async fn a_mail_becomes_an_article_from_a_sender_that_is_followed_like_a_feed() {
    let room = Mailroom::new().await;
    let raw = include_bytes!("../../../doppio-ingest/tests/fixtures/mails/substack.eml");
    let arrived = room.now() - DAY;
    room.imap.deliver(USER, "INBOX", raw, arrived);
    room.connect().await;

    let senders = room.senders().await;
    assert_eq!(senders.len(), 1);
    assert_eq!(senders[0]["kind"], "newsletter");
    assert_eq!(senders[0]["title"], "Ines Marlow from Spans");
    let address = senders[0]["feed_url"].as_str().unwrap();
    assert!(address.starts_with("mail:"), "{address}");
    assert!(address.ends_with("/spans@substack.com"), "{address}");

    let documents = room.documents().await;
    let [article] = documents.as_slice() else {
        panic!("one article, not {documents:?}");
    };
    assert_eq!(article["title"], "The bridge that would not stand still");
    assert_eq!(article["source"], "newsletter");
    assert_eq!(article["site_name"], "Ines Marlow from Spans");
    assert_eq!(article["subscription_id"], senders[0]["id"]);
    assert_eq!(article["content_state"], "ready");
    assert_eq!(article["location"], "feed");
    let url = article["url"].as_str().unwrap();
    assert!(url.contains("/p/the-bridge-that-would-not"), "{url}");
    assert!(article["published_at"].as_i64().unwrap() <= arrived);

    let id = article["id"].as_str().unwrap();
    let content = room.alice.get(&format!("/documents/{id}/content")).await;
    let html = content.json["html"].as_str().unwrap();
    assert!(!html.contains("<table"), "{html}");
    assert!(html.contains("/api/v1/images/"), "{html}");
    let found = room.alice.get("/search?q=footbridge").await.json;
    assert_eq!(found["hits"].as_array().unwrap().len(), 1);
    let synced = room.alice.get("/sync").await.json.to_string();
    assert!(synced.contains("\"kind\":\"newsletter\""), "{synced}");
}

#[tokio::test]
async fn the_mailbox_is_never_changed() {
    let room = Mailroom::new().await;
    for n in 0..3 {
        room.arrive(&mail(SPANS, &format!("Issue {n}"), &format!("{n}@x")));
    }
    let before = room.inbox();
    room.connect().await;
    room.arrive(&mail(SPANS, "Issue 3", "3@x"));
    room.next_check().await;
    assert_eq!(room.documents().await.len(), 4);
    assert_eq!(room.inbox().mails[..3], before.mails[..]);
    assert!(room.inbox().mails.iter().all(|mail| mail.flags.is_empty()));

    let commands = room.imap.take_commands();
    assert!(commands.iter().any(|c| c.contains("BODY.PEEK[]")));
    for command in &commands {
        let verb = command.to_uppercase();
        assert!(
            ["LOGIN", "EXAMINE ", "UID SEARCH ", "UID FETCH ", "LOGOUT"]
                .iter()
                .any(|allowed| verb.starts_with(allowed)),
            "{command}"
        );
        assert!(!verb.contains("BODY["), "{command}");
    }
}

#[tokio::test]
async fn each_check_brings_what_is_new_and_nothing_twice() {
    let room = Mailroom::connected().await;
    assert!(room.documents().await.is_empty());
    assert_eq!(room.mailbox().await["state"], "connected");

    room.arrive(&mail(SPANS, "One", "1@x"));
    room.server.settle().await;
    assert!(room.documents().await.is_empty(), "it is not due yet");
    room.next_check().await;
    assert_eq!(room.titles().await, ["One"]);

    room.arrive(&mail(SPANS, "One again", "1@x"));
    room.arrive(&mail(SPANS, "Two", "2@x"));
    room.arrive(&mail(KETTLE, "Two of another", "2@x"));
    room.next_check().await;
    room.next_check().await;
    assert_eq!(room.titles().await, ["One", "Two", "Two of another"]);
    assert_eq!(room.senders().await.len(), 2);

    room.imap.take_commands();
    room.next_check().await;
    let asked = room.imap.take_commands();
    assert!(asked.iter().any(|c| c.starts_with("UID SEARCH")));
    assert!(!asked.iter().any(|c| c.starts_with("UID FETCH")));
}

#[tokio::test]
async fn the_first_check_takes_the_newest_fifty_of_the_last_thirty_days() {
    let room = Mailroom::new().await;
    let now = room.now();
    let old = mail(SPANS, "Old", "old@x");
    room.imap
        .deliver(USER, "INBOX", old.as_bytes(), now - 40 * DAY);
    for n in 0..60 {
        let raw = mail(SPANS, &format!("Issue {n:02}"), &format!("{n}@x"));
        room.imap
            .deliver(USER, "INBOX", raw.as_bytes(), now - DAY + n * MINUTE);
    }
    room.connect().await;
    let titles = room.titles().await;
    assert_eq!(titles.len(), 50);
    assert_eq!(titles[0], "Issue 10");
    room.next_check().await;
    assert_eq!(room.documents().await.len(), 50, "the older ones stay away");
}

#[tokio::test]
async fn a_folder_with_only_old_mail_starts_with_what_comes_next() {
    let room = Mailroom::new().await;
    let old = mail(SPANS, "Old", "old@x");
    let long_ago = room.now() - 40 * DAY;
    room.imap.deliver(USER, "INBOX", old.as_bytes(), long_ago);
    room.connect().await;
    room.arrive(&mail(SPANS, "New", "new@x"));
    room.next_check().await;
    assert_eq!(room.titles().await, ["New"]);
}

#[tokio::test]
async fn more_mail_than_one_check_takes_is_read_in_several() {
    let room = Mailroom::connected().await;
    for n in 0..230 {
        room.arrive(&mail_with(SPANS, "Issue", &format!("{n}@x"), "short"));
    }
    let before = room.imap.connections();
    room.next_check().await;
    let count = |filter: &'static str| {
        let alice = &room.alice;
        async move {
            alice.get(filter).await.json["documents"]
                .as_array()
                .unwrap()
                .len()
        }
    };
    let first = count("/documents?limit=200").await;
    assert_eq!(first, 200);
    let page = room.alice.get("/documents?limit=200").await.json;
    let next = page["next"].as_str().unwrap();
    let rest = room
        .alice
        .get(&with_query(
            "/documents",
            &[("limit", "200"), ("before", next)],
        ))
        .await;
    assert_eq!(rest.json["documents"].as_array().unwrap().len(), 30);
    assert_eq!(room.imap.connections() - before, 2);
}

#[tokio::test]
async fn a_folder_that_was_numbered_anew_is_read_again_without_doubles() {
    let room = Mailroom::connected().await;
    for n in 0..3 {
        room.arrive(&mail(SPANS, &format!("Issue {n}"), &format!("{n}@x")));
    }
    room.next_check().await;
    assert_eq!(room.documents().await.len(), 3);
    room.imap.with_folder(USER, "INBOX", |folder| {
        folder.validity = 2;
        folder.next_uid = 3;
        folder.mails.remove(0);
        for (mail, uid) in folder.mails.iter_mut().zip(1..) {
            mail.uid = uid;
        }
    });
    room.arrive(&mail(SPANS, "Issue 3", "3@x"));
    room.next_check().await;
    assert_eq!(
        room.titles().await,
        ["Issue 0", "Issue 1", "Issue 2", "Issue 3"]
    );
}

#[tokio::test]
async fn a_mail_without_an_id_is_known_by_its_content() {
    let room = Mailroom::connected().await;
    let raw = mail(SPANS, "No id", "x").replace("Message-ID: <x>\r\n", "");
    room.arrive(&raw);
    room.arrive(&raw);
    room.arrive(&raw.replace("No id", "No id either"));
    room.next_check().await;
    assert_eq!(room.titles().await, ["No id", "No id either"]);
}

#[tokio::test]
async fn a_mail_that_cannot_be_read_is_left_out_and_the_ones_after_it_arrive() {
    let room = Mailroom::custom(|_, runtime| runtime.mail_limits.mail_bytes = 20_000).await;
    room.connect().await;
    room.arrive(&mail_with(SPANS, "Too large", "1@x", &words("big", 5_000)));
    room.arrive("\u{0}\u{1}\u{2}");
    room.arrive(&format!(
        "From: {SPANS}\r\nSubject: Only a file\r\nContent-Type: application/pdf\r\n\r\n%PDF-1.7"
    ));
    room.arrive(&mail(SPANS, "Fine", "2@x"));
    room.next_check().await;
    assert_eq!(room.titles().await, ["Fine"]);
    let mailbox = room.mailbox().await;
    assert_eq!(mailbox["state"], "connected");
    assert_eq!(mailbox["problem"], Value::Null);
    let asked = room.imap.take_commands();
    assert!(
        !asked.iter().any(|c| c.starts_with("UID FETCH 1 (UID BODY")),
        "a mail that is too large is not even asked for"
    );
}

#[tokio::test]
async fn a_check_does_not_blame_a_mail_for_a_parser_that_does_not_start() {
    let room = Mailroom::custom(|_, runtime| {
        runtime.parser = Parser::new(PathBuf::from("/nonexistent/doppio"));
    })
    .await;
    room.arrive(&mail(SPANS, "One", "1@x"));
    room.connect().await;
    for _ in 0..5 {
        room.server.advance(DAY);
        room.server.settle().await;
    }
    assert!(room.documents().await.is_empty());
    let mailbox = room.mailbox().await;
    assert_eq!(mailbox["state"], "retrying");
    assert!(mailbox["problem"].as_str().unwrap().contains("own data"));
}

#[tokio::test]
async fn a_connection_that_breaks_goes_on_where_it_was() {
    let room = Mailroom::connected().await;
    for n in 1..=3 {
        room.arrive(&mail(SPANS, &format!("Issue {n}"), &format!("{n}@x")));
    }
    room.imap.break_with(Faults {
        break_at: BTreeSet::from([2]),
        ..Faults::default()
    });
    room.next_check().await;
    assert_eq!(room.titles().await, ["Issue 1"]);
    let mailbox = room.mailbox().await;
    assert_eq!(mailbox["state"], "retrying");
    assert_eq!(
        mailbox["problem"],
        "The connection to the mail server broke."
    );
    assert_eq!(
        room.senders().await[0]["problem"],
        Value::Null,
        "one failure is a blip"
    );
    room.imap.break_with(Faults::default());
    room.imap.take_commands();
    room.next_check().await;
    assert_eq!(room.titles().await, ["Issue 1", "Issue 2", "Issue 3"]);
    assert!(
        room.imap
            .take_commands()
            .iter()
            .all(|c| !c.starts_with("UID FETCH 1 ")),
        "what was stored is not asked for again"
    );
    assert_eq!(room.mailbox().await["problem"], Value::Null);
}

#[tokio::test]
async fn a_mail_the_server_never_hands_over_does_not_block_the_rest_for_good() {
    let faults = [
        Faults {
            break_at: BTreeSet::from([1]),
            ..Faults::default()
        },
        Faults {
            refuse: BTreeSet::from([1]),
            ..Faults::default()
        },
    ];
    for fault in faults {
        let room = Mailroom::connected().await;
        room.arrive(&mail(SPANS, "Stuck", "1@x"));
        room.arrive(&mail(SPANS, "Fine", "2@x"));
        room.imap.break_with(fault);
        for _ in 0..3 {
            assert!(room.documents().await.is_empty());
            room.server.advance(DAY);
            room.server.settle().await;
        }
        room.server.advance(DAY);
        room.server.settle().await;
        assert_eq!(room.titles().await, ["Fine"]);
    }
}

#[tokio::test]
async fn an_outage_loses_no_mail_however_often_the_person_checks() {
    let room = Mailroom::connected().await;
    for n in 1..=3 {
        room.arrive(&mail(SPANS, &format!("Issue {n}"), &format!("{n}@x")));
    }
    // The provider signs people in and hands out no mail.
    room.imap.break_with(Faults {
        refuse: BTreeSet::from([1, 2, 3]),
        ..Faults::default()
    });
    for _ in 0..6 {
        let reply = room.alice.post("/mailbox/check", &json!({})).await;
        assert_eq!(reply.status, StatusCode::ACCEPTED);
        room.server.settle().await;
    }
    for _ in 0..3 {
        room.server.advance(DAY);
        room.server.settle().await;
    }
    assert!(room.documents().await.is_empty());
    assert_eq!(room.mailbox().await["state"], "retrying");
    room.imap.break_with(Faults::default());
    room.server.advance(DAY);
    room.server.settle().await;
    assert_eq!(room.titles().await, ["Issue 1", "Issue 2", "Issue 3"]);
}

#[tokio::test]
async fn a_mail_that_is_handed_over_late_still_arrives() {
    let room = Mailroom::connected().await;
    room.arrive(&mail(SPANS, "Late", "1@x"));
    room.imap.break_with(Faults {
        refuse: BTreeSet::from([1]),
        ..Faults::default()
    });
    for _ in 0..5 {
        room.server.advance(DAY);
        room.server.settle().await;
    }
    room.arrive(&mail(SPANS, "Next", "2@x"));
    room.imap.break_with(Faults::default());
    room.server.advance(DAY);
    room.server.settle().await;
    assert_eq!(room.titles().await, ["Late", "Next"]);
}

#[tokio::test]
async fn a_mail_is_not_blamed_for_the_one_that_had_its_number_before() {
    let room = Mailroom::connected().await;
    room.arrive(&mail(SPANS, "Stuck", "1@x"));
    let broken = || Faults {
        break_at: BTreeSet::from([1]),
        ..Faults::default()
    };
    room.imap.break_with(broken());
    for _ in 0..3 {
        room.server.advance(DAY);
        room.server.settle().await;
    }
    let now = room.now();
    let stored = |uid: u32, title: &str| imap::StoredMail {
        uid,
        raw: mail(SPANS, title, &format!("{title}@x")).into_bytes(),
        received_at: now,
        flags: BTreeSet::new(),
    };
    room.imap.with_folder(USER, "INBOX", |folder| {
        folder.validity += 1;
        folder.mails = vec![stored(1, "Another"), stored(2, "Later")];
    });
    room.server.advance(DAY);
    room.server.settle().await;
    room.imap.break_with(Faults::default());
    room.server.advance(DAY);
    room.server.settle().await;
    assert_eq!(room.titles().await, ["Another", "Later"]);
}

#[tokio::test]
async fn a_check_that_stored_mails_before_it_broke_is_not_one_more_failure() {
    let room = Mailroom::connected().await;
    for n in 1..=12 {
        room.arrive(&mail(SPANS, &format!("Issue {n}"), &format!("{n}@x")));
    }
    for at in [3, 5, 7, 9, 11] {
        room.imap.break_with(Faults {
            break_at: BTreeSet::from([at]),
            ..Faults::default()
        });
        // The pause does not grow either.
        room.server.advance(25 * MINUTE);
        room.server.settle().await;
        assert_eq!(room.documents().await.len(), at as usize - 1);
        assert_eq!(room.senders().await[0]["problem"], Value::Null, "{at}");
    }
}

#[tokio::test]
async fn a_server_that_announces_too_much_is_left_before_it_costs_memory() {
    let room = Mailroom::new().await;
    room.imap.break_with(Faults {
        greeting: Some("* LIST () \"/\" {500000000}"),
        ..Faults::default()
    });
    let started = Instant::now();
    let reply = room.alice.put("/mailbox", &room.account()).await;
    assert!(started.elapsed() < Duration::from_secs(5));
    assert_eq!(reply.status, StatusCode::BAD_REQUEST);
    let message = reply.json.to_string();
    assert!(message.contains("not the way a mail server"), "{message}");
}

#[tokio::test]
async fn a_port_without_tls_is_named_as_the_trouble() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let room = Mailroom::new().await;
    let plain = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = plain.local_addr().unwrap().port();
    let received = tokio::spawn(async move {
        let (mut stream, _) = plain.accept().await.unwrap();
        stream.write_all(b"* OK ready\r\n").await.unwrap();
        let mut received = Vec::new();
        let _ = stream.read_to_end(&mut received).await;
        received
    });
    let reply = room.put_with(json!({"port": port})).await;
    assert_eq!(reply.status, StatusCode::BAD_REQUEST);
    let message = reply.json.to_string();
    assert!(message.contains("usual port is 993"), "{message}");
    let received = String::from_utf8_lossy(&received.await.unwrap()).into_owned();
    assert!(!received.contains("LOGIN"), "{received}");
}

#[tokio::test]
async fn saving_the_page_a_mail_links_to_saves_the_page_and_leaves_the_mail() {
    let origin = Origin::start().await;
    let page = article_page("On the web", "wholearticle");
    origin.set("/post", Route::html(page));
    let url = origin.url("/post");
    let room = Mailroom::connected().await;
    let teaser = format!("<a href=\"{url}\">View in browser</a></p><p>Two lines from a stranger.");
    room.arrive(&mail_with(SPANS, "A teaser", "1@x", &teaser));
    room.next_check().await;
    let sent = room.documents().await[0].clone();
    assert_eq!(sent["url"], url);

    let id = Uuid::now_v7();
    let save = json!({"url": url, "at": 5});
    let saved = room.alice.put(&format!("/documents/{id}"), &save).await;
    assert_eq!(saved.status, StatusCode::CREATED, "{}", saved.json);
    assert_eq!(saved.json["id"], id.to_string());
    room.server.settle().await;
    let content = room.alice.get(&format!("/documents/{id}/content")).await;
    assert!(content.json.to_string().contains("wholearticle"));
    let again = room
        .alice
        .put(&format!("/documents/{}", Uuid::now_v7()), &save)
        .await;
    assert_eq!(again.json["id"], id.to_string(), "the page is saved once");
    let documents = room.documents().await;
    assert_eq!(documents.len(), 2);
    assert!(documents.contains(&sent), "the mail is as it was");
}

#[tokio::test]
async fn a_page_the_extension_sends_does_not_replace_the_mail_it_was_announced_in() {
    let room = Mailroom::connected().await;
    let url = "https://spans.example/p/paid";
    let issue = format!(
        "<a href=\"{url}\">View in browser</a></p><p>{}",
        words("fulltext", 400)
    );
    room.arrive(&mail_with(SPANS, "Paid issue", "1@x", &issue));
    room.next_check().await;
    let sent = room.documents().await[0]["id"].as_str().unwrap().to_owned();
    let page = json!({"url": url, "html": article_page("Paid issue", "preview"), "at": 5});
    let saved = room
        .alice
        .put(&format!("/documents/{}", Uuid::now_v7()), &page)
        .await;
    assert_eq!(saved.status, StatusCode::CREATED, "{}", saved.json);
    let onto_the_mail = room.alice.put(&format!("/documents/{sent}"), &page).await;
    assert_eq!(onto_the_mail.status, StatusCode::OK);
    let content = room.alice.get(&format!("/documents/{sent}/content")).await;
    let html = content.json["html"].as_str().unwrap();
    assert!(html.contains("fulltext") && !html.contains("preview"));
}

#[tokio::test]
async fn following_a_feed_brings_the_article_a_mail_links_to() {
    let origin = Origin::start().await;
    let post = origin.url("/post");
    let item = Item {
        guid: "post",
        link: &post,
        title: "From the feed",
        date: &date(1),
        html: &words("grinder", 200),
    };
    origin.set("/feed", Route::feed(rss("Spans", &[item])));
    let room = Mailroom::connected().await;
    let teaser = format!("<a href=\"{post}\">View in browser</a></p><p>Read the post.");
    room.arrive(&mail_with(SPANS, "From the mail", "1@x", &teaser));
    room.next_check().await;
    let bob = room.server.member(&room.alice, "bob").await;
    let follow = json!({"feed_url": origin.url("/feed")});
    // The second one gets what is stored, and that is where the mail could be in the way.
    for person in [&bob, &room.alice] {
        let path = format!("/subscriptions/{}", Uuid::now_v7());
        let reply = person.put(&path, &follow).await;
        assert!(reply.status.is_success(), "{}", reply.json);
        room.server.settle().await;
    }
    assert_eq!(room.titles().await, ["From the feed", "From the mail"]);
}

#[tokio::test]
async fn a_late_highlight_goes_to_its_own_mail_and_not_to_one_with_the_same_link() {
    let room = Mailroom::connected().await;
    for n in 1..=2 {
        let text = format!(
            "<a href=\"https://spans.example/newsletter\">Read online</a></p>\
             <p>Sentence of issue number {n}, which is long enough to read."
        );
        room.arrive(&mail_with(
            SPANS,
            &format!("Issue {n}"),
            &format!("{n}@x"),
            &text,
        ));
    }
    room.next_check().await;
    let documents = room.documents().await;
    let first = documents.iter().find(|d| d["title"] == "Issue 1").unwrap();
    assert_eq!(first["url"], "https://spans.example/newsletter");
    let path = format!("/documents/{}", first["id"].as_str().unwrap());
    room.alice.delete(&path).await;
    let made = room
        .alice
        .put(
            &format!("/highlights/{}", Uuid::now_v7()),
            &json!({"document_id": first["id"], "quote": "Sentence of issue number 1", "at": 5}),
        )
        .await;
    assert_eq!(made.json["document_id"], first["id"], "{}", made.json);
    assert_eq!(room.titles().await, ["Issue 1", "Issue 2"]);
}

#[tokio::test]
async fn a_server_that_is_slow_is_given_up_on_and_what_arrived_stays() {
    let room = Mailroom::custom(|_, runtime| {
        runtime.mail_limits.command = Duration::from_millis(500);
        runtime.tuning.mail_timeout = Duration::from_millis(1500);
    })
    .await;
    room.connect().await;
    room.arrive(&mail(SPANS, "One", "1@x"));
    room.imap.break_with(Faults {
        delay: Duration::from_secs(5),
        ..Faults::default()
    });
    let started = Instant::now();
    room.next_check().await;
    assert!(started.elapsed() < Duration::from_secs(4));
    let mailbox = room.mailbox().await;
    assert_eq!(mailbox["state"], "retrying");
    assert_eq!(
        mailbox["problem"],
        "The mail server took too long to answer."
    );

    // Each command is in time, and all of them together are not.
    for n in 2..=12 {
        room.arrive(&mail(SPANS, &format!("{n}"), &format!("{n}@x")));
    }
    room.imap.break_with(Faults {
        delay: Duration::from_millis(120),
        ..Faults::default()
    });
    let before = room.imap.connections();
    room.next_check().await;
    assert_eq!(room.documents().await.len(), 12);
    assert!(room.imap.connections() - before >= 2, "in several checks");
    assert_eq!(room.mailbox().await["problem"], Value::Null);
}

#[tokio::test]
async fn failures_come_further_apart_and_show_on_the_senders_after_three() {
    let room = Mailroom::connected().await;
    room.arrive(&mail(SPANS, "One", "1@x"));
    room.next_check().await;
    let cursor = room.alice.get("/sync").await.json["cursor"].clone();
    room.imap.break_with(Faults {
        greeting: Some("* BYE go away"),
        ..Faults::default()
    });
    let start = room.imap.connections();
    for _ in 0..12 {
        room.next_check().await;
    }
    let tries = room.imap.connections() - start;
    assert!((3..=5).contains(&tries), "{tries} tries in two hours");
    let sender = &room.senders().await[0];
    assert_eq!(
        sender["problem"],
        "The mail provider does not take a sign-in right now. Try again later."
    );
    let changes = room.alice.get(&format!("/sync?cursor={cursor}")).await.json;
    assert_eq!(changes["changes"].as_array().unwrap().len(), 1);

    room.imap.break_with(Faults::default());
    room.server.advance(DAY);
    room.server.settle().await;
    assert_eq!(room.senders().await[0]["problem"], Value::Null);
}

#[tokio::test]
async fn a_refused_password_is_tried_three_times_and_then_not_until_the_person_acts() {
    let room = Mailroom::connected().await;
    room.arrive(&mail(SPANS, "One", "1@x"));
    room.imap.set_password(USER, "changed-elsewhere");
    let start = room.imap.connections();
    for _ in 0..10 {
        room.server.advance(DAY);
        room.server.settle().await;
    }
    assert_eq!(room.imap.connections() - start, 3);
    let mailbox = room.mailbox().await;
    assert_eq!(mailbox["state"], "stopped");
    assert!(mailbox["problem"].as_str().unwrap().contains("stopped"));

    let again = room.alice.post("/mailbox/check", &json!({})).await;
    assert_eq!(again.status, StatusCode::CONFLICT);
    room.server.settle().await;
    assert_eq!(room.imap.connections() - start, 3);

    let reply = room
        .put_with(json!({"password": "changed-elsewhere"}))
        .await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.json);
    room.server.settle().await;
    assert_eq!(room.titles().await, ["One"]);
    assert_eq!(room.mailbox().await["state"], "connected");
}

#[tokio::test]
async fn a_provider_that_is_out_of_order_does_not_count_as_a_wrong_password() {
    let room = Mailroom::connected().await;
    room.imap.break_with(Faults {
        sign_in: Some("NO [UNAVAILABLE] Temporary failure"),
        ..Faults::default()
    });
    for _ in 0..5 {
        room.server.advance(DAY);
        room.server.settle().await;
    }
    assert_eq!(room.mailbox().await["state"], "retrying");
    room.imap.break_with(Faults::default());
    room.arrive(&mail(SPANS, "One", "1@x"));
    room.server.advance(DAY);
    room.server.settle().await;
    assert_eq!(room.titles().await, ["One"]);
}

#[tokio::test]
async fn nothing_is_stored_before_the_sign_in_worked_and_the_reason_is_in_plain_words() {
    let room = Mailroom::new().await;
    let refused = room.put_with(json!({"password": "wrong-one"})).await;
    assert_eq!(refused.status, StatusCode::BAD_REQUEST);
    let message = refused.json["error"]["message"].as_str().unwrap();
    assert!(message.contains("app password"), "{message}");
    assert!(!message.contains("wrong-one") && !message.contains(USER));

    let port = free_address().port();
    for (change, status, says) in [
        (
            json!({"username": "nobody@example.org"}),
            400,
            "app password",
        ),
        (json!({"folder": "Nowhere"}), 400, "no folder"),
        (json!({"host": "nowhere.invalid"}), 400, "no mail server"),
        // The certificate is for the name, not for the address.
        (json!({"host": "127.0.0.1"}), 400, "certificate"),
        (json!({"port": port}), 502, "could not connect"),
        (json!({"password": ""}), 400, "missing"),
        (json!({"password": null}), 400, "missing"),
        (json!({"password": "two\r\nlines"}), 400, "cannot be in it"),
        (json!({"username": "a\r\nLOGOUT"}), 400, "cannot be in it"),
        (json!({"folder": "a\nb"}), 400, "cannot be in it"),
        (json!({"host": "imaps://localhost"}), 400, "must be a name"),
        (json!({"host": " "}), 400, "missing"),
        (json!({"port": 0}), 400, "port"),
    ] {
        let reply = room.put_with(change.clone()).await;
        assert_eq!(reply.status.as_u16(), status, "{change}: {}", reply.json);
        let message = reply.json["error"]["message"].as_str().unwrap();
        assert!(message.contains(says), "{change}: {message}");
    }
    assert_eq!(room.mailbox().await["state"], "disconnected");
    assert!(room.password_files().is_empty());
}

#[tokio::test]
async fn a_mail_server_whose_certificate_is_not_trusted_never_sees_the_password() {
    let room = Mailroom::custom(|_, runtime| runtime.mail_tls = None).await;
    let reply = room.put_with(json!({})).await;
    assert_eq!(reply.status, StatusCode::BAD_REQUEST);
    let message = reply.json["error"]["message"].as_str().unwrap();
    assert!(message.contains("certificate"), "{message}");
    assert!(room.imap.take_commands().is_empty());
}

#[tokio::test]
async fn a_mail_server_on_a_private_network_is_not_connected_to() {
    let room = Mailroom::custom(|config, runtime| {
        config.allow_private_network = false;
        runtime.policy = Some(AddressPolicy::PublicOnly);
    })
    .await;
    for host in ["localhost", "127.0.0.1", "10.0.0.1", "::1"] {
        let reply = room.put_with(json!({"host": host})).await;
        assert_eq!(reply.status, StatusCode::BAD_REQUEST, "{host}");
        let message = reply.json["error"]["message"].as_str().unwrap();
        assert!(message.contains("private network"), "{host}: {message}");
    }
    assert_eq!(room.imap.connections(), 0);
}

#[tokio::test]
async fn wrong_passwords_are_limited_for_each_person() {
    let room = Mailroom::new().await;
    for _ in 0..10 {
        let reply = room.put_with(json!({"password": "guess"})).await;
        assert_eq!(reply.status, StatusCode::BAD_REQUEST);
    }
    let reply = room.put_with(json!({"password": "guess"})).await;
    assert_eq!(reply.status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(room.imap.connections(), 10);
}

#[tokio::test]
async fn spaces_around_a_password_go_and_the_ones_in_it_stay() {
    let room = Mailroom::new().await;
    let reply = room
        .put_with(json!({"password": format!("  {APP_PASSWORD}\n")}))
        .await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.json);
}

#[tokio::test]
async fn the_password_is_one_private_file_and_nowhere_else() {
    let mut room = Mailroom::connected().await;
    let secret = "a-secret-of-its-own";
    room.imap.set_password(USER, secret);
    let reply = room.put_with(json!({"password": secret})).await;
    assert_eq!(reply.status, StatusCode::OK);
    assert!(!reply.json.to_string().contains(secret));
    assert!(!room.mailbox().await.to_string().contains(secret));

    let files = room.password_files();
    let [file] = files.as_slice() else {
        panic!("one file, not {files:?}");
    };
    let mode = |path: &std::path::Path| path.metadata().unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(file), 0o600);
    assert_eq!(mode(file.parent().unwrap()), 0o700);
    assert_eq!(std::fs::read_to_string(file).unwrap(), secret);

    room.server.advance(DAY);
    room.server.settle().await;
    let backups = files_in(&room.server.dir.join("backups"));
    assert!(!backups.is_empty());
    let database = room.server.stop().await;
    for path in backups.iter().chain([&database]) {
        let bytes = std::fs::read(path).unwrap();
        let found = bytes
            .windows(secret.len())
            .any(|part| part == secret.as_bytes());
        assert!(!found, "{}", path.display());
    }
}

#[tokio::test]
async fn mailbox_cleanup_only_removes_obsolete_password_files() {
    let room = Mailroom::connected().await;
    let dir = room.server.dir.join("mailboxes");
    let active = room.password_files().pop().unwrap();
    let old = dir.join(Uuid::now_v7().to_string());
    let interrupted = dir.join(format!("{}.part", Uuid::now_v7()));
    let unrelated = dir.join("notes.part");
    for path in [&old, &interrupted, &unrelated] {
        std::fs::write(path, "data").unwrap();
    }
    let folder = dir.join("other");
    std::fs::create_dir(&folder).unwrap();

    let gone = room.alice.delete("/mailbox").await;
    assert_eq!(gone.status, StatusCode::NO_CONTENT);
    assert!(!active.exists());
    assert!(!old.exists());
    assert!(!interrupted.exists());
    assert_eq!(std::fs::read_to_string(unrelated).unwrap(), "data");
    assert!(folder.is_dir());
}

#[tokio::test]
async fn a_failed_mailbox_password_write_leaves_no_partial_secret() {
    let room = Mailroom::new().await;
    let dir = room.server.dir.join("mailboxes");
    let id = Uuid::now_v7();
    // Let the write succeed and the final rename fail.
    let destination = dir.join(id.to_string());
    std::fs::create_dir_all(&destination).unwrap();
    let passwords = Passwords::new(dir.clone());
    let password = Password::new(APP_PASSWORD.to_owned());
    assert!(passwords.put(id, password).await.is_err());
    assert!(destination.is_dir());
    assert!(!dir.join(format!("{id}.part")).exists());
}

#[tokio::test]
async fn a_restored_backup_asks_for_the_password_again_and_then_goes_on() {
    let mut room = Mailroom::connected().await;
    room.arrive(&mail(SPANS, "One", "1@x"));
    room.next_check().await;
    for file in room.password_files() {
        std::fs::remove_file(file).unwrap();
    }
    room.restart().await;
    room.arrive(&mail(SPANS, "Two", "2@x"));
    let start = room.imap.connections();
    room.next_check().await;
    room.next_check().await;
    let mailbox = room.mailbox().await;
    assert_eq!(mailbox["state"], "stopped");
    let problem = mailbox["problem"].as_str().unwrap();
    assert!(problem.contains("Enter it again"), "{problem}");
    assert_eq!(room.senders().await[0]["problem"], problem);
    assert_eq!(room.imap.connections(), start);
    let without = room.put_with(json!({"password": null})).await;
    assert_eq!(without.status, StatusCode::BAD_REQUEST);

    room.connect().await;
    assert_eq!(room.titles().await, ["One", "Two"]);
    assert_eq!(room.senders().await[0]["problem"], Value::Null);
}

#[tokio::test]
async fn the_folder_can_be_changed_without_the_password_and_the_server_cannot() {
    let room = Mailroom::connected().await;
    room.arrive(&mail(SPANS, "In the inbox", "1@x"));
    let at = room.now();
    let raw = mail(KETTLE, "In the folder", "2@x");
    // How IMAP writes "Bücher & mehr".
    let folder = "B&APw-cher &- mehr";
    room.imap.deliver(USER, folder, raw.as_bytes(), at);
    let reply = room
        .put_with(json!({"password": null, "folder": "B\u{fc}cher & mehr"}))
        .await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.json);
    assert_eq!(reply.json["folder"], "B\u{fc}cher & mehr");
    room.server.settle().await;
    assert_eq!(room.titles().await, ["In the folder"]);
    assert_eq!(room.password_files().len(), 1);

    let other = ImapServer::start().await;
    other.add_account(USER, APP_PASSWORD);
    let reply = room
        .put_with(json!({"password": null, "port": other.addr.port()}))
        .await;
    assert_eq!(reply.status, StatusCode::BAD_REQUEST);
    assert_eq!(
        other.connections(),
        0,
        "the stored password goes to no other server"
    );
}

#[tokio::test]
async fn disconnecting_forgets_the_account_and_keeps_what_was_read() {
    let room = Mailroom::connected().await;
    room.arrive(&mail(SPANS, "One", "1@x"));
    room.next_check().await;
    for _ in 0..2 {
        let gone = room.alice.delete("/mailbox").await;
        assert_eq!(gone.status, StatusCode::NO_CONTENT);
    }
    assert!(room.password_files().is_empty());
    let mailbox = room.mailbox().await;
    assert_eq!(mailbox["state"], "disconnected");
    assert_eq!(mailbox["username"], Value::Null);
    let check = room.alice.post("/mailbox/check", &json!({})).await;
    assert_eq!(check.status, StatusCode::CONFLICT);
    room.arrive(&mail(SPANS, "Two", "2@x"));
    let start = room.imap.connections();
    room.next_check().await;
    assert_eq!(room.imap.connections(), start);
    assert_eq!(room.titles().await, ["One"]);
    assert_eq!(room.senders().await.len(), 1);

    room.connect().await;
    assert_eq!(room.titles().await, ["One", "Two"]);
    assert_eq!(room.senders().await.len(), 1, "it is the same sender");
}

#[tokio::test]
async fn a_check_that_is_running_stores_nothing_after_the_person_disconnected() {
    let room = Mailroom::connected().await;
    for n in 0..5 {
        room.arrive(&mail(SPANS, &format!("{n}"), &format!("{n}@x")));
    }
    room.imap.break_with(Faults {
        delay: Duration::from_millis(200),
        ..Faults::default()
    });
    room.server.advance(11 * MINUTE);
    let (_, stored) = tokio::join!(room.server.settle(), async {
        while room.documents().await.is_empty() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        room.alice.delete("/mailbox").await;
        room.documents().await.len()
    });
    assert!(stored < 5);
    assert_eq!(room.documents().await.len(), stored);
    assert_eq!(room.mailbox().await["state"], "disconnected");
}

#[tokio::test]
async fn unfollowing_a_sender_mutes_it_until_the_person_shows_it_again() {
    let room = Mailroom::connected().await;
    room.arrive(&mail(SPANS, "One", "1@x"));
    room.arrive(&mail(KETTLE, "Kettle one", "k1@x"));
    room.next_check().await;
    let senders = room.senders().await;
    let spans = senders.iter().find(|s| s["title"] == "Spans").unwrap();
    let path = format!("/subscriptions/{}", spans["id"].as_str().unwrap());
    let renamed = room
        .alice
        .patch(&path, &json!({"title": "Bridges", "folder": "Letters"}))
        .await;
    assert_eq!(renamed.status, StatusCode::OK);
    room.alice.delete(&path).await;
    assert_eq!(room.titles().await, ["Kettle one"]);
    assert_eq!(
        room.mailbox().await["muted"],
        json!([{"address": "spans@example.com", "name": "Spans"}])
    );

    room.arrive(&mail(SPANS, "Two", "2@x"));
    room.arrive(&mail(KETTLE, "Kettle two", "k2@x"));
    room.next_check().await;
    assert_eq!(room.titles().await, ["Kettle one", "Kettle two"]);
    assert_eq!(room.senders().await.len(), 1, "it did not come back");

    let unmute = json!({"address": "spans@example.com"});
    let shown = room.alice.post("/mailbox/unmute", &unmute).await;
    assert_eq!(shown.status, StatusCode::OK);
    assert_eq!(shown.json["title"], "Bridges");
    assert_eq!(shown.json["folder"], "Letters");
    let twice = room.alice.post("/mailbox/unmute", &unmute).await;
    assert_eq!(twice.json, shown.json);
    assert_eq!(room.mailbox().await["muted"], json!([]));
    assert_eq!(room.titles().await, ["Kettle one", "Kettle two", "One"]);

    room.arrive(&mail(SPANS, "Three", "3@x"));
    room.next_check().await;
    assert_eq!(
        room.titles().await,
        ["Kettle one", "Kettle two", "One", "Three"],
        "what came while it was muted stays away"
    );
    let unknown = room
        .alice
        .post("/mailbox/unmute", &json!({"address": "who@example.com"}))
        .await;
    assert_eq!(unknown.status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn showing_a_sender_again_brings_back_every_mail_until_they_are_old() {
    let room = Mailroom::connected().await;
    for n in 0..80 {
        room.arrive(&mail(SPANS, &format!("Issue {n}"), &format!("{n}@x")));
    }
    room.next_check().await;
    let unmute = json!({"address": "spans@example.com"});
    for (weeks, back) in [(0, 80), (6, 80), (13, 0)] {
        let sender = room.senders().await[0]["id"].as_str().unwrap().to_owned();
        room.alice.delete(&format!("/subscriptions/{sender}")).await;
        assert!(room.documents().await.is_empty());
        for _ in 0..weeks {
            room.server.advance(7 * DAY + MINUTE);
            room.server.settle().await;
        }
        let shown = room.alice.post("/mailbox/unmute", &unmute).await;
        assert_eq!(shown.status, StatusCode::OK);
        assert_eq!(room.documents().await.len(), back, "after {weeks} weeks");
    }
}

#[tokio::test]
async fn a_sender_carries_the_name_of_its_latest_mail_and_an_unknown_one_has_a_name_too() {
    let room = Mailroom::connected().await;
    room.arrive(&mail("spans@example.com", "One", "1@x"));
    room.next_check().await;
    assert_eq!(room.senders().await[0]["title"], "spans@example.com");
    room.arrive(&mail(SPANS, "Two", "2@x"));
    room.arrive(&mail("spans@example.com", "Three", "3@x"));
    room.arrive(&mail("SPANS@EXAMPLE.COM", "Four", "4@x"));
    room.next_check().await;
    let senders = room.senders().await;
    assert_eq!(senders.len(), 1);
    assert_eq!(senders[0]["title"], "Spans");
    room.arrive(&mail("x", "Five", "5@x").replace("From: x\r\n", ""));
    room.next_check().await;
    let senders = room.senders().await;
    let nameless = senders.iter().find(|s| s["title"] == "Unknown sender");
    assert!(nameless.is_some(), "{senders:?}");
}

#[tokio::test]
async fn the_date_is_when_it_was_sent_but_never_after_it_arrived() {
    let room = Mailroom::connected().await;
    let arrived = room.now();
    let dated = |subject: &str, date: &str| {
        mail(SPANS, subject, subject).replace("To:", &format!("Date: {date}\r\nTo:"))
    };
    room.arrive(&dated("a", "Fri, 4 Dec 2020 07:01:58 +0000"));
    room.arrive(&dated("b", "Fri, 4 Dec 2099 07:01:58 +0000"));
    room.arrive(&dated("c", "tomorrow"));
    room.next_check().await;
    let mut dates: Vec<(String, i64)> = room
        .documents()
        .await
        .iter()
        .map(|doc| {
            let title = doc["title"].as_str().unwrap().to_owned();
            (title, doc["published_at"].as_i64().unwrap())
        })
        .collect();
    dates.sort();
    let second = arrived / 1000 * 1000;
    assert_eq!(
        dates,
        [
            ("a".to_owned(), 1_607_065_318_000),
            ("b".to_owned(), second),
            ("c".to_owned(), second)
        ]
    );
}

#[tokio::test]
async fn nothing_is_fetched_from_the_address_of_a_mail() {
    let origin = crate::origin::Origin::start().await;
    let page = crate::fixtures::article_page("On the web", "article");
    origin.set("/web", crate::origin::Route::html(page));
    let room = Mailroom::connected().await;
    let link = format!(
        "<p><a href=\"{}\">View in browser</a></p><p>Short teaser. Read more</p>",
        origin.url("/web")
    );
    room.arrive(&mail_with(SPANS, "One", "1@x", &link));
    room.next_check().await;
    let doc = room.documents().await[0].clone();
    assert_eq!(doc["url"], origin.url("/web"));
    assert_eq!(doc["content_state"], "ready");
    let path = format!("/documents/{}", doc["id"].as_str().unwrap());

    let refetch = room
        .alice
        .post(&format!("{path}/refetch"), &json!({}))
        .await;
    assert_eq!(refetch.status, StatusCode::BAD_REQUEST);

    // A highlight made offline brings back a mail that was deleted, also after its body is gone.
    room.alice.delete(&path).await;
    room.server.advance(100 * DAY);
    room.server.settle().await;
    let highlight = json!({"document_id": doc["id"], "quote": "Short teaser", "at": 5});
    let made = room
        .alice
        .put(&format!("/highlights/{}", Uuid::now_v7()), &highlight)
        .await;
    assert_eq!(made.status, StatusCode::CREATED, "{}", made.json);
    room.server.settle().await;
    assert_eq!(room.alice.get(&path).await.json["content_state"], "none");
    assert_eq!(origin.hit_count("/web"), 0);
}

#[tokio::test]
async fn old_newsletters_expire_like_any_feed_and_do_not_come_back() {
    let room = Mailroom::connected().await;
    room.arrive(&mail(SPANS, "Plain", "1@x"));
    room.arrive(&mail(SPANS, "Kept", "2@x"));
    room.next_check().await;
    let documents = room.documents().await;
    let kept = documents.iter().find(|d| d["title"] == "Kept").unwrap();
    let at = doppio_server::now_ms();
    room.alice
        .patch(
            &format!("/documents/{}", kept["id"].as_str().unwrap()),
            &json!({"location": "later", "at": at}),
        )
        .await;
    room.server.advance(91 * DAY);
    room.server.settle().await;
    assert_eq!(room.titles().await, ["Kept"]);
    room.imap.with_folder(USER, "INBOX", |folder| {
        folder.validity += 1;
        for mail in &mut folder.mails {
            mail.received_at += 91 * DAY;
        }
    });
    room.server.advance(DAY);
    room.server.settle().await;
    assert_eq!(room.titles().await, ["Kept"]);
}

#[tokio::test]
async fn a_second_person_can_neither_see_nor_reach_a_mailbox_or_its_senders() {
    let room = Mailroom::connected().await;
    room.arrive(&mail(SPANS, "Private", "1@x"));
    room.arrive(&mail(KETTLE, "Muted", "2@x"));
    room.next_check().await;
    let senders = room.senders().await;
    let muted = senders.iter().find(|s| s["title"] == "Kettle").unwrap();
    room.alice
        .delete(&format!("/subscriptions/{}", muted["id"].as_str().unwrap()))
        .await;
    let spans = senders.iter().find(|s| s["title"] == "Spans").unwrap();
    let address = spans["feed_url"].as_str().unwrap().to_owned();
    let mailbox = room.mailbox().await;
    let bob = room.server.member(&room.alice, "bob").await;

    let his = bob.get("/mailbox").await.json;
    assert_eq!(his["state"], "disconnected");
    assert_eq!(his["muted"], json!([]));
    let check = bob.post("/mailbox/check", &json!({})).await;
    assert_eq!(check.status, StatusCode::CONFLICT);
    for sender in ["news@kettle.example", "spans@example.com"] {
        let unmute = bob
            .post("/mailbox/unmute", &json!({"address": sender}))
            .await;
        assert_eq!(unmute.status, StatusCode::NOT_FOUND);
    }
    assert_eq!(bob.delete("/mailbox").await.status, StatusCode::NO_CONTENT);

    let follow = bob
        .put(
            &format!("/subscriptions/{}", Uuid::now_v7()),
            &json!({"feed_url": address}),
        )
        .await;
    assert_eq!(follow.status, StatusCode::BAD_REQUEST);
    let discover = bob
        .post("/subscriptions/discover", &json!({"url": address}))
        .await;
    assert_eq!(discover.status, StatusCode::BAD_REQUEST);
    let opml = format!(
        "<opml version=\"2.0\"><body><outline type=\"rss\" xmlUrl=\"{address}\"/></body></opml>"
    );
    let import = bob
        .send(bob.request(Method::POST, "/opml").body(opml))
        .await;
    assert_eq!(import.json["added"], 0, "{}", import.json);
    assert_eq!(import.json["rejected"], json!([address]));
    let tool = Assistant::of(&room.server, &bob)
        .refusal("follow_feed", json!({"url": address}))
        .await;
    assert!(tool.contains("web address"), "{tool}");

    assert_eq!(bob.get("/subscriptions").await.json, json!([]));
    assert_eq!(bob.get("/sync").await.json["changes"], json!([]));
    assert_eq!(bob.get("/search?q=espresso").await.json["hits"], json!([]));
    assert_eq!(room.mailbox().await, mailbox, "nothing of hers changed");
    assert_eq!(room.senders().await.len(), 1);

    // Both can use the same mailbox. Each has senders of their own.
    let reply = bob.put("/mailbox", &room.account()).await;
    assert_eq!(reply.status, StatusCode::OK);
    room.server.settle().await;
    let theirs = bob.get("/subscriptions").await.json;
    assert_eq!(theirs.as_array().unwrap().len(), 2);
    assert!(!theirs.to_string().contains(&address));
    assert_eq!(room.password_files().len(), 2);
}

#[tokio::test]
async fn senders_are_not_in_opml_and_an_assistant_sees_their_address() {
    let room = Mailroom::connected().await;
    room.arrive(&mail(SPANS, "One", "1@x"));
    room.next_check().await;
    let export = room.alice.request(Method::GET, "/opml").send().await;
    let export = export.unwrap().text().await.unwrap();
    assert!(!export.contains("<outline"), "{export}");

    let feeds = Assistant::of(&room.server, &room.alice)
        .call("list_feeds", json!({}))
        .await;
    let feed = &feeds["feeds"][0];
    assert_eq!(feed["title"], "Spans");
    assert_eq!(feed["newsletter_from"], "spans@example.com");
    assert_eq!(feed["url"], Value::Null);
}

#[tokio::test]
async fn refreshing_a_sender_checks_the_mailbox() {
    let room = Mailroom::connected().await;
    room.arrive(&mail(SPANS, "One", "1@x"));
    room.next_check().await;
    room.arrive(&mail(SPANS, "Two", "2@x"));
    let id = room.senders().await[0]["id"].clone();
    let path = format!("/subscriptions/{}/refresh", id.as_str().unwrap());
    let reply = room.alice.post(&path, &json!({})).await;
    assert_eq!(reply.status, StatusCode::ACCEPTED);
    assert_eq!(room.mailbox().await["state"], "checking");
    room.server.settle().await;
    assert_eq!(room.titles().await, ["One", "Two"]);

    room.arrive(&mail(SPANS, "Three", "3@x"));
    let queued = room.alice.post("/mailbox/check", &json!({})).await;
    assert_eq!(queued.status, StatusCode::ACCEPTED);
    room.server.settle().await;
    assert_eq!(room.documents().await.len(), 3);
}

#[tokio::test]
async fn a_folder_that_went_away_is_named_as_the_problem_and_found_again() {
    let room = Mailroom::connected().await;
    let saved = room.inbox();
    room.imap.remove_folder(USER, "INBOX");
    room.next_check().await;
    let problem = room.mailbox().await["problem"].clone();
    assert_eq!(problem, "The mailbox has no folder with this name.");
    room.imap
        .with_folder(USER, "INBOX", |folder| *folder = saved);
    room.arrive(&mail(SPANS, "One", "1@x"));
    room.server.advance(DAY);
    room.server.settle().await;
    assert_eq!(room.titles().await, ["One"]);
}

#[tokio::test]
async fn shutdown_in_the_middle_of_a_check_keeps_what_is_stored_and_the_rest_follows() {
    let mut room = Mailroom::connected().await;
    for n in 0..10 {
        room.arrive(&mail(SPANS, &format!("{n}"), &format!("{n}@x")));
    }
    room.imap.break_with(Faults {
        delay: Duration::from_millis(150),
        ..Faults::default()
    });
    room.server.advance(11 * MINUTE);
    room.server.server().work.start_due().await.unwrap();
    while room.documents().await.is_empty() {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let started = Instant::now();
    room.server.stop().await;
    assert!(
        started.elapsed() < Duration::from_secs(2),
        "it does not wait for all of them"
    );
    room.restart().await;
    let stored = room.documents().await.len();
    assert!(stored < 10, "{stored}");
    room.imap.break_with(Faults::default());
    room.server.settle().await;
    assert_eq!(room.documents().await.len(), 10);
}

const CHILD_DIR: &str = "DOPPIO_TEST_MAIL_DIR";
const CHILD_PORT: &str = "DOPPIO_TEST_MAIL_LISTEN";

/// Not a test: the server of the next two tests, in a process of its own. It is this program again, because the
/// `doppio` binary cannot be made to trust the test mail server.
#[tokio::test]
#[ignore = "started by the next tests"]
async fn serve_until_killed() {
    let Ok(dir) = std::env::var(CHILD_DIR) else {
        return;
    };
    doppio_server::logging::start();
    let config = Config::from_lookup(|key| match key {
        "DOPPIO_DATA_DIR" => Some(dir.clone()),
        "DOPPIO_LISTEN" => std::env::var(CHILD_PORT).ok(),
        "DOPPIO_ALLOW_PRIVATE_NETWORK" => Some("1".to_owned()),
        _ => None,
    })
    .unwrap();
    let runtime = Runtime {
        clock: Clock::system(),
        parser: Parser::new(built_binary()),
        mail_tls: Some(imap::trust()),
        ..Runtime::production()
    };
    let _server = Server::start_with(config, runtime).await.unwrap();
    std::future::pending::<()>().await;
}

fn child(dir: &std::path::Path, listen: std::net::SocketAddr) -> tokio::process::Command {
    let mut command = tokio::process::Command::new(std::env::current_exe().unwrap());
    command
        .args(["--exact", "mailbox::serve_until_killed", "--ignored"])
        .arg("--nocapture")
        .env(CHILD_DIR, dir)
        .env(CHILD_PORT, listen.to_string())
        .kill_on_drop(true);
    command
}

fn free_address() -> std::net::SocketAddr {
    let free = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    free.local_addr().unwrap()
}

#[tokio::test]
async fn the_log_holds_no_password_and_no_mail_even_when_it_is_asked_for_everything() {
    let mut room = Mailroom::new().await;
    room.arrive(&mail(SPANS, "Subject-of-one", "1@x"));
    room.arrive(&mail(SPANS, "Subject-of-two", "2@x"));
    room.imap.break_with(Faults {
        refuse: BTreeSet::from([2]),
        ..Faults::default()
    });
    room.server.stop().await;
    let listen = free_address();
    let log = room.server.dir.join("log");
    let mut child = child(&room.server.dir, listen)
        .env("RUST_LOG", "trace")
        .env("NO_COLOR", "1")
        .stdout(std::fs::File::create(&log).unwrap())
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let client = reqwest::Client::new();
    let url = format!("http://{listen}/api/v1/mailbox");
    let deadline = Instant::now() + Duration::from_secs(20);
    let mut connected = false;
    loop {
        assert!(Instant::now() < deadline);
        tokio::time::sleep(Duration::from_millis(50)).await;
        if !connected {
            let put = client.put(&url).json(&room.account());
            let reply = put.bearer_auth(&room.alice.token).send().await;
            connected = reply.is_ok_and(|reply| reply.status() == StatusCode::OK);
            continue;
        }
        let reply = client.get(&url).bearer_auth(&room.alice.token).send().await;
        let mailbox: Value = reply.unwrap().json().await.unwrap();
        if mailbox["state"] == "retrying" {
            break;
        }
    }
    child.start_kill().unwrap();
    child.wait().await.unwrap();
    let log = std::fs::read_to_string(log).unwrap();
    assert!(log.contains("TRACE"), "it was asked for everything");
    assert!(log.contains("a mailbox check failed"), "{log}");
    for private in [
        APP_PASSWORD,
        "mnop",
        USER,
        "Subject-of",
        "spans@example.com",
        "Spans@Example.com",
        "espresso",
    ] {
        assert!(!log.contains(private), "the log has {private}");
    }
}

#[tokio::test]
async fn killed_in_the_middle_of_a_check_it_restarts_and_every_mail_arrives_once() {
    let mut room = Mailroom::new().await;
    for n in 0..40 {
        room.arrive(&mail(SPANS, &format!("Issue {n}"), &format!("{n}@x")));
    }
    let reply = room.alice.put("/mailbox", &room.account()).await;
    assert_eq!(reply.status, StatusCode::OK);
    room.server.stop().await;
    room.imap.break_with(Faults {
        delay: Duration::from_millis(30),
        ..Faults::default()
    });

    let client = reqwest::Client::new();
    let mut counts = Vec::new();
    for _ in 0..6 {
        let listen = free_address();
        let mut child = child(&room.server.dir, listen)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let before = counts.last().copied().unwrap_or(0);
        let deadline = Instant::now() + Duration::from_secs(20);
        let count = loop {
            assert!(Instant::now() < deadline, "no progress after {counts:?}");
            tokio::time::sleep(Duration::from_millis(20)).await;
            let Ok(page) = client
                .get(format!("http://{listen}/api/v1/documents?limit=200"))
                .bearer_auth(&room.alice.token)
                .send()
                .await
            else {
                continue;
            };
            let page: Value = page.json().await.unwrap();
            let count = page["documents"].as_array().unwrap().len();
            if count == 40 || count >= before + 5 {
                break count;
            }
        };
        child.start_kill().unwrap();
        child.wait().await.unwrap();
        counts.push(count);
        if count == 40 {
            break;
        }
    }
    assert!(counts[0] < 40, "it was killed in the middle: {counts:?}");
    room.imap.break_with(Faults::default());
    room.restart().await;
    room.server.settle().await;
    let titles = room.titles().await;
    assert_eq!(titles.len(), 40, "{titles:?}");
    assert_eq!(titles.iter().collect::<BTreeSet<_>>().len(), 40);
    assert_eq!(room.senders().await.len(), 1);
}
