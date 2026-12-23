//! Finding the feed behind an address, and following a feed that is new to the server.

use std::collections::HashMap;

use url::Url;

use crate::api::types::{FeedCandidate, Millis};
use crate::error::{Error, Result};
use crate::extract::NotAFeed;
use crate::fetch::{Conditional, FetchError, Kind, host_of, normalize_url};
use crate::store::PreparedEntry;
use crate::work::{Work, describe, describe_status};
use doppio_ingest::charset::decode_text;

const COMMON_PATHS: &[&str] = &[
    "/feed",
    "/rss",
    "/atom.xml",
    "/index.xml",
    "/feed.xml",
    "/rss.xml",
];

pub fn fetch_error(err: FetchError) -> Error {
    match err {
        FetchError::Blocked | FetchError::Scheme | FetchError::BadUrl | FetchError::Credentials => {
            Error::invalid(describe(err))
        }
        _ => Error::upstream(describe(err)),
    }
}

/// What an address is: a feed, or something else.
enum Probe {
    /// Its address and title.
    Feed(Url, Option<String>),
    Page(Url, String),
}

async fn probe(work: &Work, url: &Url) -> Result<Probe> {
    let fetched = work
        .fetch(url, Kind::Page, Conditional::default())
        .await
        .map_err(fetch_error)?;
    if !(200..300).contains(&fetched.status) {
        return Err(Error::upstream(describe_status(fetched.status)));
    }
    let final_url = fetched.url.clone();
    let text = decode_text(&fetched.body, fetched.content_type.as_deref());
    match work
        .extractor()
        .feed_title(&fetched.body, final_url.clone())
        .await
    {
        Ok(title) => Ok(Probe::Feed(final_url, title)),
        Err(NotAFeed::WebPage | NotAFeed::Unreadable) => Ok(Probe::Page(final_url, text)),
    }
}

fn candidate(url: &Url, title: Option<&str>) -> FeedCandidate {
    FeedCandidate {
        feed_url: url.to_string(),
        title: title
            .filter(|title| !title.trim().is_empty())
            .map_or_else(|| host_of(url), str::to_owned),
    }
}

/// The feeds at an address: the address itself if it is a feed, else the ones its page
/// announces, else the ones at a few common paths.
pub async fn discover(work: &Work, url: Url) -> Result<Vec<FeedCandidate>> {
    let (page_url, html) = match probe(work, &url).await? {
        Probe::Feed(final_url, title) => {
            return Ok(vec![candidate(&final_url, title.as_deref())]);
        }
        Probe::Page(final_url, html) => (final_url, html),
    };
    let mut found: Vec<FeedCandidate> = Vec::new();
    let links = work.extractor().feed_links(&html, page_url.clone()).await;
    for link in links {
        let candidate = candidate(&link.url, link.title.as_deref());
        if !found
            .iter()
            .any(|known| known.feed_url == candidate.feed_url)
        {
            found.push(candidate);
        }
    }
    if !found.is_empty() {
        return Ok(found);
    }
    let mut origin = page_url.clone();
    origin.set_query(None);
    let guesses = COMMON_PATHS
        .iter()
        .filter_map(|path| origin.join(path).ok());
    let probes = futures_util::future::join_all(guesses.map(|guess| async move {
        match probe(work, &guess).await {
            Ok(Probe::Feed(url, title)) => Some(candidate(&url, title.as_deref())),
            _ => None,
        }
    }))
    .await;
    for candidate in probes.into_iter().flatten() {
        if !found
            .iter()
            .any(|known| known.feed_url == candidate.feed_url)
        {
            found.push(candidate);
        }
    }
    Ok(found)
}

pub struct NewFeed {
    pub url: String,
    pub title: Option<String>,
    pub site_url: Option<String>,
    pub etag: Option<String>,
    pub last_modified: Option<String>,
    pub entries: Vec<PreparedEntry>,
    pub next_poll_at: Millis,
}

/// Fetches a feed that the server does not know yet and returns it ready to store.
pub async fn fetch_new_feed(work: &Work, url: &Url) -> Result<NewFeed> {
    let fetched = work
        .fetch(url, Kind::Page, Conditional::default())
        .await
        .map_err(fetch_error)?;
    if !(200..300).contains(&fetched.status) {
        return Err(Error::upstream(describe_status(fetched.status)));
    }
    let final_url = fetched
        .moved_to
        .as_ref()
        .and_then(|moved| normalize_url(moved.as_str()))
        .unwrap_or_else(|| url.clone());
    let parsed = match work
        .extractor()
        .feed(&fetched.body, &fetched.url, HashMap::new())
        .await
    {
        Ok(parsed) => parsed,
        Err(NotAFeed::WebPage) => {
            return Err(Error::invalid(
                "That address is a web page, not a feed. Look up its feed first.",
            ));
        }
        Err(NotAFeed::Unreadable) => {
            return Err(Error::invalid(
                "That address answers, but what it sends is not a feed Doppio can read.",
            ));
        }
    };
    let (etag, last_modified) = if parsed.complete {
        (fetched.etag, fetched.last_modified)
    } else {
        (None, None)
    };
    Ok(NewFeed {
        url: final_url.to_string(),
        title: parsed.title,
        site_url: parsed.site_url,
        etag,
        last_modified,
        entries: parsed.entries,
        next_poll_at: work.next_poll_after(fetched.max_age, fetched.retry_after),
    })
}
