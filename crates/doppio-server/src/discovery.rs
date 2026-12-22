//! Finding the feed behind an address, and following a feed that is new to the server.

use doppio_ingest::feed::{self, FeedError};
use url::Url;

use crate::api::types::{FeedCandidate, Millis};
use crate::error::{Error, Result};
use crate::fetch::{Conditional, FetchError, Kind, decode_text, host_of, normalize_url};
use crate::store::PreparedEntry;
use crate::work::{Work, describe, describe_status};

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
    Feed(Url, feed::Feed),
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
        .parse_feed(fetched.body, final_url.clone())
        .await
    {
        Ok(parsed) => Ok(Probe::Feed(final_url, parsed)),
        Err(FeedError::IsHtml | FeedError::Malformed(_)) => Ok(Probe::Page(final_url, text)),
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
        Probe::Feed(final_url, parsed) => {
            return Ok(vec![candidate(&final_url, parsed.title.as_deref())]);
        }
        Probe::Page(final_url, html) => (final_url, html),
    };
    let mut found: Vec<FeedCandidate> = Vec::new();
    for link in feed::discover(&html, &page_url) {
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
            Ok(Probe::Feed(url, parsed)) => Some(candidate(&url, parsed.title.as_deref())),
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
        .parse_feed(fetched.body, fetched.url.clone())
        .await
    {
        Ok(parsed) => parsed,
        Err(FeedError::IsHtml) => {
            return Err(Error::invalid(
                "That address is a web page, not a feed. Look up its feed first.",
            ));
        }
        Err(FeedError::Malformed(_)) => {
            return Err(Error::invalid(
                "That address answers, but what it sends is not a feed Doppio can read.",
            ));
        }
    };
    let (title, site_url, entries) = work
        .extractor()
        .prepare_entries(parsed, std::collections::HashMap::new())
        .await
        .ok_or_else(|| Error::internal("the feed could not be processed"))?;
    Ok(NewFeed {
        url: final_url.to_string(),
        title,
        site_url,
        etag: fetched.etag,
        last_modified: fetched.last_modified,
        entries,
        next_poll_at: work.next_poll_after(fetched.max_age, fetched.retry_after),
    })
}
