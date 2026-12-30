//! A real server on a real port with a real database in a temporary directory, and rows that
//! only pollers and importers make, written through the same store functions they will use.
//! Tests and the benchmark share it.

pub mod imap;

use std::path::PathBuf;

use reqwest::{Method, StatusCode};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::api::types::{ContentState, DocumentKind, DocumentSource, Location};
use crate::app::Server;
use crate::clock::Clock;
use crate::config::Config;
use crate::now_ms;
use crate::parser::Parser;
use crate::store::{
    NewContent, NewDocument, NewFeedEntry, NewHighlight, NewSubscription, Store, insert_content,
    insert_document, insert_feed_entry, insert_subscription, put_highlight, upsert_feed,
};
use crate::work::Runtime;

pub const PASSWORD: &str = "correct horse battery";

/// Tests and examples are built somewhere below the directory that holds the program itself.
pub fn built_binary() -> PathBuf {
    let this = std::env::current_exe().expect("the path of this program");
    this.ancestors()
        .skip(1)
        .map(|dir| dir.join("doppio"))
        .find(|program| program.is_file())
        .expect("doppio is built")
}

pub struct TestServer {
    pub server: Option<Server>,
    pub client: reqwest::Client,
    pub dir: PathBuf,
    pub web_dir: Option<PathBuf>,
    /// Moves the time the background work goes by.
    pub clock: Clock,
    config: Config,
    runtime: Runtime,
}

impl TestServer {
    /// A server whose background loop is off and whose clock stands still. Tests move the
    /// clock and call `settle` to run what has come due.
    pub async fn start() -> Self {
        Self::start_custom(|_, _| {}).await
    }

    pub async fn start_with(web_dir: Option<PathBuf>) -> Self {
        Self::start_custom(|config, _| config.web_dir = web_dir).await
    }

    pub async fn start_custom(tweak: impl FnOnce(&mut Config, &mut Runtime)) -> Self {
        let dir = std::env::temp_dir().join(format!("doppio-test-{}", Uuid::now_v7()));
        let mut config = Config {
            backup_dir: dir.join("backups"),
            data_dir: dir.clone(),
            listen: "127.0.0.1:0".parse().expect("an address"),
            web_dir: None,
            feed_retention_days: 90,
            allow_private_network: true,
            newsletter_images: true,
            image_cache_bytes: 256 * 1024 * 1024,
        };
        let clock = Clock::manual(now_ms());
        let mut runtime = Runtime {
            clock: clock.clone(),
            background: false,
            parser: Parser::new(built_binary()),
            ..Runtime::production()
        };
        tweak(&mut config, &mut runtime);
        let server = Server::start_with(config.clone(), runtime.clone())
            .await
            .expect("the server starts");
        let client = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .expect("a client");
        Self {
            server: Some(server),
            client,
            dir,
            web_dir: config.web_dir.clone(),
            clock,
            config,
            runtime,
        }
    }

    /// Runs the background work that is due now, and what that makes due, until none is left.
    pub async fn settle(&self) {
        self.server().work.settle().await;
    }

    pub fn advance(&self, by: i64) {
        self.clock.advance(by);
    }

    pub fn server(&self) -> &Server {
        self.server.as_ref().expect("the server is running")
    }

    pub fn store(&self) -> Store {
        self.server().store.clone()
    }

    pub fn base(&self) -> String {
        format!("http://{}", self.server().addr)
    }

    pub fn api(&self, path: &str) -> String {
        format!("{}/api/v1{path}", self.base())
    }

    /// Makes the first account, which is the admin, and gives it an API token.
    pub async fn admin(&self, username: &str) -> Account {
        let token = self
            .server()
            .setup_token
            .clone()
            .expect("a fresh server wants setup");
        let reply = self
            .raw(Method::POST, "/setup")
            .json(&json!({"setup_token": token, "username": username, "password": PASSWORD}))
            .send()
            .await
            .expect("setup answers");
        let cookie = cookie_of(&reply);
        assert_eq!(reply.status(), StatusCode::CREATED, "setup");
        let user: Value = reply.json().await.expect("a user");
        self.account(&user, &cookie).await
    }

    /// An invited member, made by `admin`.
    pub async fn member(&self, admin: &Account, username: &str) -> Account {
        let invite = admin.post("/invites", &json!({})).await;
        assert_eq!(invite.status, StatusCode::CREATED);
        let reply = self
            .raw(Method::POST, "/invites/accept")
            .json(&json!({
                "code": invite.json["code"], "username": username, "password": PASSWORD
            }))
            .send()
            .await
            .expect("accept answers");
        let cookie = cookie_of(&reply);
        assert_eq!(reply.status(), StatusCode::CREATED, "accept");
        let user: Value = reply.json().await.expect("a user");
        self.account(&user, &cookie).await
    }

    async fn account(&self, user: &Value, cookie: &str) -> Account {
        let mut account = Account {
            id: user["id"]
                .as_str()
                .and_then(|id| id.parse().ok())
                .expect("an id"),
            username: user["username"].as_str().expect("a name").to_owned(),
            token: String::new(),
            cookie: cookie.to_owned(),
            base: self.api(""),
            client: self.client.clone(),
        };
        let request = account
            .browser(Method::POST, "/tokens")
            .header("sec-fetch-site", "same-origin")
            .json(&json!({"name": "tests"}));
        let made = account.send(request).await;
        assert_eq!(made.status, StatusCode::CREATED);
        account.token = made.json["secret"].as_str().expect("a secret").to_owned();
        account
    }

    /// The same person after a restart, which gives the server another port.
    pub fn rejoin(&self, account: &Account) -> Account {
        Account {
            base: self.api(""),
            ..account.clone()
        }
    }

    /// Runs a statement on a connection of its own, to set up a state the API cannot reach.
    pub fn sql(&self, sql: &str) {
        let conn = rusqlite::Connection::open(self.dir.join("doppio.db")).expect("the database");
        conn.busy_timeout(std::time::Duration::from_secs(5))
            .expect("a timeout");
        conn.execute_batch(sql).expect("the statement runs");
    }

    /// A request with no credentials.
    pub fn raw(&self, method: Method, path: &str) -> reqwest::RequestBuilder {
        self.client.request(method, self.api(path))
    }

    /// Stops the server and returns the path of its database, for a test to copy or replace.
    pub async fn stop(&mut self) -> PathBuf {
        if let Some(server) = self.server.take() {
            server.stop().await.expect("the server stops");
        }
        self.config.database_path()
    }

    /// Restart on a fresh port so pooled requests cannot race the old connection closing.
    /// Use `rejoin` to keep an account's credentials at the new address.
    pub async fn restart(&mut self) {
        self.stop().await;
        self.server = Some(
            Server::start_with(self.config.clone(), self.runtime.clone())
                .await
                .expect("the server restarts"),
        );
    }
}

impl Drop for TestServer {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.dir).ok();
    }
}

fn cookie_of(reply: &reqwest::Response) -> String {
    reply
        .headers()
        .get_all("set-cookie")
        .iter()
        .filter_map(|value| value.to_str().ok())
        .find_map(|value| {
            let pair = value.split(';').next()?;
            pair.starts_with("doppio_session=").then(|| pair.to_owned())
        })
        .unwrap_or_default()
}

/// `path` with `pairs` as an encoded query string.
pub fn with_query(path: &str, pairs: &[(&str, &str)]) -> String {
    let query = url::form_urlencoded::Serializer::new(String::new())
        .extend_pairs(pairs)
        .finish();
    format!("{path}?{query}")
}

pub struct Reply {
    pub status: StatusCode,
    pub headers: reqwest::header::HeaderMap,
    pub json: Value,
}

impl Reply {
    pub fn parse<T: DeserializeOwned>(&self) -> T {
        serde_json::from_value(self.json.clone()).expect("the body has the documented shape")
    }

    pub fn error_code(&self) -> &str {
        self.json["error"]["code"].as_str().unwrap_or("")
    }
}

/// A person with a bearer token for the API and a cookie for the browser.
#[derive(Clone)]
pub struct Account {
    pub id: Uuid,
    pub username: String,
    pub token: String,
    pub cookie: String,
    base: String,
    client: reqwest::Client,
}

impl Account {
    pub fn request(&self, method: Method, path: &str) -> reqwest::RequestBuilder {
        self.client
            .request(method, format!("{}{path}", self.base))
            .bearer_auth(&self.token)
    }

    /// A request made the way a browser would, with the cookie and without the token.
    pub fn browser(&self, method: Method, path: &str) -> reqwest::RequestBuilder {
        self.client
            .request(method, format!("{}{path}", self.base))
            .header("cookie", &self.cookie)
    }

    pub async fn send(&self, request: reqwest::RequestBuilder) -> Reply {
        let response = request.send().await.expect("the server answers");
        let (status, headers) = (response.status(), response.headers().clone());
        let bytes = response.bytes().await.expect("a body");
        let json = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
        Reply {
            status,
            headers,
            json,
        }
    }

    pub async fn get(&self, path: &str) -> Reply {
        self.send(self.request(Method::GET, path)).await
    }

    pub async fn post(&self, path: &str, body: &impl Serialize) -> Reply {
        self.send(self.request(Method::POST, path).json(body)).await
    }

    pub async fn put(&self, path: &str, body: &impl Serialize) -> Reply {
        self.send(self.request(Method::PUT, path).json(body)).await
    }

    pub async fn patch(&self, path: &str, body: &impl Serialize) -> Reply {
        self.send(self.request(Method::PATCH, path).json(body))
            .await
    }

    pub async fn delete(&self, path: &str) -> Reply {
        self.send(self.request(Method::DELETE, path)).await
    }
}

// Rows made by pollers and importers

pub struct SeededFeed {
    pub feed_id: i64,
    pub subscription_id: Uuid,
}

/// A feed that `user` follows.
pub async fn follow_feed(store: &Store, user: Uuid, url: &str, title: &str) -> SeededFeed {
    let (url, title) = (url.to_owned(), title.to_owned());
    store
        .write(move |tx| {
            let now = now_ms();
            let feed_id = upsert_feed(tx, &url, &title, Some("https://example.test/"), now)?;
            let subscription_id = Uuid::now_v7();
            insert_subscription(
                tx,
                &NewSubscription {
                    id: subscription_id,
                    user_id: user,
                    feed_id,
                    title: None,
                    folder: None,
                },
                now,
            )?;
            Ok(SeededFeed {
                feed_id,
                subscription_id,
            })
        })
        .await
        .expect("seeding a feed")
}

pub struct FeedDocument<'a> {
    pub user: Uuid,
    pub feed: &'a SeededFeed,
    pub guid: &'a str,
    pub title: &'a str,
    pub text: &'a str,
    pub sort_at: i64,
}

/// A document the poller would make from a feed entry. Returns its id and content id.
pub async fn add_feed_document(store: &Store, doc: FeedDocument<'_>) -> (Uuid, i64) {
    let (user, feed_id, subscription_id) = (doc.user, doc.feed.feed_id, doc.feed.subscription_id);
    let (guid, title, text, sort_at) = (
        doc.guid.to_owned(),
        doc.title.to_owned(),
        doc.text.to_owned(),
        doc.sort_at,
    );
    store
        .write(move |tx| {
            let now = now_ms();
            let html = format!("<p>{text}</p>");
            let content_id = insert_content(
                tx,
                &NewContent {
                    title: &title,
                    html: &html,
                    text: &text,
                    word_count: i64::try_from(text.split_whitespace().count()).unwrap_or(0),
                },
                now,
            )?;
            let entry_id = insert_feed_entry(
                tx,
                &NewFeedEntry {
                    feed_id,
                    guid: &guid,
                    url: None,
                    title: &title,
                    excerpt: &text,
                    published_at: Some(sort_at),
                    content_id,
                },
                now,
            )?;
            let id = Uuid::now_v7();
            insert_document(
                tx,
                &NewDocument {
                    id,
                    user_id: user,
                    kind: DocumentKind::Article,
                    source: DocumentSource::Feed,
                    external_id: None,
                    subscription_id: Some(subscription_id),
                    feed_entry_id: Some(entry_id),
                    url: Some("https://example.test/post"),
                    title: &title,
                    author: None,
                    site_name: None,
                    image_url: None,
                    excerpt: &text,
                    word_count: 3,
                    published_at: Some(sort_at),
                    content_id,
                    content_state: ContentState::Ready,
                    own_body: false,
                    location: Location::Feed,
                    seen: false,
                    tags: &[],
                    sort_at,
                    clock: 0,
                },
                now,
            )?;
            Ok((id, content_id))
        })
        .await
        .expect("seeding a feed document")
}

/// A document a person saved, with a body of their own, as `PUT /documents/{id}` will make.
pub async fn add_saved_document(
    store: &Store,
    user: Uuid,
    title: &str,
    text: &str,
    location: Location,
) -> (Uuid, i64) {
    let (title, text) = (title.to_owned(), text.to_owned());
    store
        .write(move |tx| {
            let now = now_ms();
            let html = format!("<p>{text}</p>");
            let content_id = insert_content(
                tx,
                &NewContent {
                    title: &title,
                    html: &html,
                    text: &text,
                    word_count: i64::try_from(text.split_whitespace().count()).unwrap_or(0),
                },
                now,
            )?;
            let id = Uuid::now_v7();
            insert_document(
                tx,
                &NewDocument {
                    id,
                    user_id: user,
                    kind: DocumentKind::Article,
                    source: DocumentSource::Saved,
                    external_id: None,
                    subscription_id: None,
                    feed_entry_id: None,
                    url: Some("https://example.test/saved"),
                    title: &title,
                    author: None,
                    site_name: None,
                    image_url: None,
                    excerpt: &text,
                    word_count: 3,
                    published_at: None,
                    content_id,
                    content_state: ContentState::Ready,
                    own_body: false,
                    location,
                    seen: false,
                    tags: &[],
                    sort_at: now,
                    clock: now,
                },
                now,
            )?;
            Ok((id, content_id))
        })
        .await
        .expect("seeding a saved document")
}

/// A Kindle highlight, which only a Kindle sync will make.
pub async fn add_kindle_highlight(
    store: &Store,
    user: Uuid,
    document_id: Uuid,
    quote: &str,
    position: i64,
) -> Uuid {
    let quote = quote.to_owned();
    store
        .write(move |tx| {
            let id = Uuid::now_v7();
            put_highlight(
                tx,
                user,
                NewHighlight {
                    id,
                    document_id,
                    source: crate::api::types::HighlightSource::Kindle,
                    external_id: Some(format!("kindle-{id}")),
                    quote,
                    anchor: None,
                    position: Some(position),
                    note: String::new(),
                    color: crate::api::types::HighlightColor::Yellow,
                    tags: Vec::new(),
                    at: now_ms(),
                },
                now_ms(),
            )?;
            Ok(id)
        })
        .await
        .expect("seeding a highlight")
}

/// A small deterministic generator, so a benchmark is the same data every time.
struct Xorshift(u64);

impl Xorshift {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    /// A value in `0..n`, skewed toward 0 so a few words are common and most are rare.
    fn skewed(&mut self, n: usize) -> usize {
        let unit = (self.next() % 1_000_000) as f64 / 1_000_000.0;
        ((unit * unit * unit) * n as f64) as usize % n
    }
}

/// The word at `index` of the benchmark vocabulary. Low indexes are common in the corpus.
pub fn corpus_word(index: usize) -> String {
    const SYLLABLES: [&str; 16] = [
        "ba", "do", "ki", "lu", "me", "no", "pa", "ri", "su", "ta", "ve", "wo", "xa", "yi", "ze",
        "qua",
    ];
    let mut index = index;
    let mut word = String::new();
    for _ in 0..3 {
        word.push_str(SYLLABLES[index % 16]);
        index /= 16;
    }
    word
}

pub struct Corpus {
    pub documents: Vec<Uuid>,
    pub highlights: Vec<Uuid>,
}

/// One person's library: `documents` articles spread over 40 feeds and the four locations, and
/// `highlights` on them, made through the store functions the poller and the API use.
pub async fn seed_corpus(store: &Store, user: Uuid, documents: usize, highlights: usize) -> Corpus {
    const VOCABULARY: usize = 3000;
    const WORDS_PER_ARTICLE: usize = 120;
    const BATCH: usize = 500;

    let mut rng = Xorshift(0x9E37_79B9_7F4A_7C15);
    let mut feeds = Vec::new();
    for n in 0..40 {
        feeds.push(
            follow_feed(
                store,
                user,
                &format!("https://feed{n}.test/rss"),
                &format!("Feed {n}"),
            )
            .await,
        );
    }
    let feeds = std::sync::Arc::new(feeds);

    let mut made = Corpus {
        documents: Vec::new(),
        highlights: Vec::new(),
    };
    let mut texts: Vec<(Uuid, String)> = Vec::new();
    let mut next = 0;
    while next < documents {
        let count = BATCH.min(documents - next);
        let mut batch = Vec::with_capacity(count);
        for n in next..next + count {
            let words: Vec<String> = (0..WORDS_PER_ARTICLE)
                .map(|_| corpus_word(rng.skewed(VOCABULARY)))
                .collect();
            let title = words[..5].join(" ");
            batch.push((n, Uuid::now_v7(), title, words.join(" ")));
        }
        let feeds = std::sync::Arc::clone(&feeds);
        let rows = batch.clone();
        store
            .write(move |tx| {
                let now = now_ms();
                for (n, id, title, text) in &rows {
                    let html = format!("<p>{text}</p>");
                    let content_id = insert_content(
                        tx,
                        &NewContent {
                            title,
                            html: &html,
                            text,
                            word_count: 120,
                        },
                        now,
                    )?;
                    let feed = &feeds[n % feeds.len()];
                    let entry_id = insert_feed_entry(
                        tx,
                        &NewFeedEntry {
                            feed_id: feed.feed_id,
                            guid: &format!("guid-{n}"),
                            url: None,
                            title,
                            excerpt: &text[..text.len().min(200)],
                            published_at: None,
                            content_id,
                        },
                        now,
                    )?;
                    let location = match n % 20 {
                        0..=15 => Location::Feed,
                        16 | 17 => Location::Inbox,
                        18 => Location::Later,
                        _ => Location::Archive,
                    };
                    insert_document(
                        tx,
                        &NewDocument {
                            id: *id,
                            user_id: user,
                            kind: DocumentKind::Article,
                            source: DocumentSource::Feed,
                            external_id: None,
                            subscription_id: Some(feed.subscription_id),
                            feed_entry_id: Some(entry_id),
                            url: Some("https://example.test/post"),
                            title,
                            author: Some("Someone"),
                            site_name: Some("Example"),
                            image_url: None,
                            excerpt: &text[..text.len().min(200)],
                            word_count: 120,
                            published_at: None,
                            content_id,
                            content_state: ContentState::Ready,
                            own_body: false,
                            location,
                            seen: false,
                            tags: &[],
                            sort_at: 1_700_000_000_000 + i64::try_from(*n).unwrap_or(0) * 60_000,
                            clock: 0,
                        },
                        now,
                    )?;
                }
                Ok(())
            })
            .await
            .expect("seeding documents");
        for (_, id, _, text) in batch {
            made.documents.push(id);
            if texts.len() < highlights {
                texts.push((id, text));
            }
        }
        next += count;
    }

    let mut next = 0;
    while next < highlights {
        let count = BATCH.min(highlights - next);
        let mut rows = Vec::with_capacity(count);
        for n in next..next + count {
            let (document, text) = &texts[n % texts.len()];
            let words: Vec<&str> = text
                .split(' ')
                .skip(rng.next() as usize % 100)
                .take(8)
                .collect();
            rows.push((n, Uuid::now_v7(), *document, words.join(" ")));
        }
        let ids: Vec<Uuid> = rows.iter().map(|row| row.1).collect();
        store
            .write(move |tx| {
                for (n, id, document, quote) in rows {
                    put_highlight(
                        tx,
                        user,
                        NewHighlight {
                            id,
                            document_id: document,
                            source: crate::api::types::HighlightSource::Doppio,
                            external_id: None,
                            quote,
                            anchor: None,
                            position: None,
                            note: if n % 4 == 0 {
                                "a thought about this".to_owned()
                            } else {
                                String::new()
                            },
                            color: crate::api::types::HighlightColor::Yellow,
                            tags: Vec::new(),
                            at: 1_700_000_000_000 + i64::try_from(n).unwrap_or(0) * 30_000,
                        },
                        now_ms(),
                    )?;
                }
                Ok(())
            })
            .await
            .expect("seeding highlights");
        made.highlights.extend(ids);
        next += count;
    }
    made
}
