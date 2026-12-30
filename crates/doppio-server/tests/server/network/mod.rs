//! The reader against real origins: saving pages, following feeds, polling.

mod following;
mod hostile;
mod images;
mod late_highlights;
mod moving;
mod polling;
mod retention;
mod rules;
mod saving;

use doppio_server::test_support::{Account, TestServer};
use reqwest::StatusCode;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::fixtures::{Item, date, rss};

pub const HOUR: i64 = 3_600_000;

pub fn entries(count: u32, prefix: &str) -> Vec<(String, String, String)> {
    (0..count)
        .map(|n| {
            (
                format!("{prefix}-{n}"),
                format!("{prefix} title {n}"),
                format!("https://site.test/{prefix}/{n}"),
            )
        })
        .collect()
}

pub fn feed_xml(title: &str, prefix: &str, count: u32, body: &str) -> String {
    let list = entries(count, prefix);
    let dates: Vec<String> = (0..count).map(date).collect();
    let items: Vec<Item<'_>> = list
        .iter()
        .zip(&dates)
        .map(|((guid, title, link), date)| Item {
            guid,
            title,
            link,
            html: body,
            date,
        })
        .collect();
    rss(title, &items)
}

pub async fn subscribe(account: &Account, url: &str) -> (StatusCode, Value) {
    let reply = account
        .put(
            &format!("/subscriptions/{}", Uuid::now_v7()),
            &json!({"feed_url": url}),
        )
        .await;
    (reply.status, reply.json)
}

pub async fn documents(account: &Account, query: &str) -> Vec<Value> {
    account.get(&format!("/documents{query}")).await.json["documents"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

pub fn long_body() -> String {
    format!("<p>{}</p>", crate::fixtures::words("entry", 120))
}

/// About a megabyte that a parser turns into gigabytes.
pub fn markup_that_takes_all_memory() -> String {
    std::iter::once("<math><annotation-xml encoding=\"text/html\">".to_owned())
        .chain((0..30_000).map(|n| format!("<article><font id={n}></article>")))
        .collect()
}

pub async fn count(server: &TestServer, sql: &'static str) -> i64 {
    server
        .store()
        .read(move |conn| Ok(conn.query_row(sql, [], |row| row.get::<_, i64>(0))?))
        .await
        .expect("the query runs")
}

pub async fn highlight(account: &Account, document: &str, quote: &str) -> (StatusCode, Value) {
    let anchor = json!({"content_id": 0, "start": 0, "end": 1, "prefix": "", "suffix": ""});
    let reply = account
        .put(
            &format!("/highlights/{}", Uuid::now_v7()),
            &json!({"document_id": document, "quote": quote, "anchor": anchor,
                    "note": "made offline", "at": 1}),
        )
        .await;
    (reply.status, reply.json)
}

/// `feed` with one more item at the top.
pub fn with_news(feed: &str, prefix: &str) -> String {
    let news = feed_xml("", prefix, 1, &long_body());
    let start = news.find("<item>").unwrap();
    let end = news.find("</channel>").unwrap();
    feed.replacen("<item>", &format!("{}<item>", &news[start..end]), 1)
}

pub async fn body_of(account: &Account, id: &str) -> String {
    account.get(&format!("/documents/{id}/content")).await.json["html"]
        .as_str()
        .unwrap()
        .to_owned()
}
