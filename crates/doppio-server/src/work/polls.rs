//! Polling feeds.

use std::time::Duration;

use url::Url;

use super::{DAY_MS, Work};
use crate::api::types::Millis;
use crate::extract::NotAFeed;
use crate::fetch::{Conditional, FetchError, Kind, host_of, normalize_url};
use crate::store::{self, DueFeed, NewAddress, PollResult};

/// What a person can do about a fetch that failed, in words that hold no address.
pub fn describe(err: FetchError) -> &'static str {
    match err {
        FetchError::Blocked => {
            "This address is on a private network, and Doppio will not connect to it."
        }
        FetchError::Scheme | FetchError::BadUrl | FetchError::Credentials => {
            "This is not a usable web address. Remove the feed and add it again."
        }
        FetchError::NameNotFound => {
            "The site's name could not be found. Check the address for a typo."
        }
        FetchError::Connect => "Doppio could not connect to the site. It may be down.",
        FetchError::Timeout => "The site took too long to answer.",
        FetchError::Redirects => "The address keeps redirecting and never reaches a feed.",
        FetchError::BadRedirect => "The site redirected to somewhere it did not name.",
        FetchError::TooLarge => "The answer is larger than Doppio reads (5 MB).",
        FetchError::Interrupted => "The connection broke while the feed was being read.",
        FetchError::Undecodable => "The site sent something Doppio could not unpack.",
    }
}

pub fn describe_status(status: u16) -> String {
    match status {
        401 | 403 => format!(
            "The site refuses to share this feed (HTTP {status}). It may need a login, or it may block feed readers."
        ),
        404 => "The site says this feed does not exist (HTTP 404). Check the address or look for the feed's new address.".to_owned(),
        408 | 504 => format!("The site took too long to answer (HTTP {status})."),
        429 => "The site asked Doppio to slow down. It will try again later.".to_owned(),
        500..=599 => format!("The site is having problems (HTTP {status}). Doppio will keep trying."),
        _ => format!("The site answered with an unexpected status (HTTP {status})."),
    }
}

fn random_unit() -> f64 {
    let mut bytes = [0u8; 4];
    if getrandom::fill(&mut bytes).is_err() {
        return 1.0;
    }
    f64::from(u32::from_le_bytes(bytes)) / f64::from(u32::MAX)
}

impl Work {
    pub(super) fn ms(duration: Duration) -> Millis {
        Millis::try_from(duration.as_millis()).unwrap_or(Millis::MAX)
    }

    pub fn next_poll_after(&self, max_age: Option<Duration>, wait: Option<Duration>) -> Millis {
        self.next_after_success(self.clock().now(), max_age, wait)
    }

    /// The next poll after a good answer: the normal interval, or longer if the site said so.
    fn next_after_success(
        &self,
        now: Millis,
        max_age: Option<Duration>,
        wait: Option<Duration>,
    ) -> Millis {
        let tuning = self.tuning();
        let mut interval = Self::ms(tuning.poll_interval);
        for asked in [max_age, wait].into_iter().flatten() {
            interval = interval.max(Self::ms(asked));
        }
        now.saturating_add(interval.min(Self::ms(tuning.max_interval)).min(DAY_MS))
    }

    /// When to try again after a failure: backoff that doubles with each one, up to a day,
    /// shortened by up to a quarter at random so what failed together does not return together.
    pub(super) fn retry_at(&self, interval: Millis, failures: i64, now: Millis) -> Millis {
        let exponent = u32::try_from(failures.clamp(0, 20)).unwrap_or(20);
        let backoff = interval
            .saturating_mul(1_i64 << exponent)
            .min(Self::ms(self.tuning().max_interval));
        now.saturating_add((backoff as f64 * (0.75 + 0.25 * random_unit())) as Millis)
    }

    fn failed(
        &self,
        feed: &DueFeed,
        message: &str,
        wait: Option<Duration>,
        now: Millis,
    ) -> PollResult {
        let tuning = self.tuning();
        let retry_at = self.retry_at(Self::ms(tuning.poll_interval), feed.failures, now);
        let asked = wait.map_or(0, Self::ms).min(Self::ms(tuning.max_interval));
        PollResult::Failed {
            message: message.to_owned(),
            next_poll_at: retry_at.max(now.saturating_add(asked)),
        }
    }

    /// Polls one feed and records the result. False if it could not be recorded, so the caller
    /// leaves the feed alone for a while instead of asking again at once.
    pub(super) async fn poll_feed(&self, feed: DueFeed) -> bool {
        let Ok(url) = Url::parse(&feed.url) else {
            return false;
        };
        let host = host_of(&url);
        let now = self.clock().now();
        let result = match self.0.limiter.acquire(&host).await {
            None => return false,
            Some(_places) => {
                match tokio::time::timeout(
                    self.tuning().poll_timeout,
                    self.fetch_feed(&feed, &url, now),
                )
                .await
                {
                    Ok(result) => result,
                    Err(_) => self.failed(&feed, describe(FetchError::Timeout), None, now),
                }
            }
        };
        match &result {
            PollResult::Failed { message, .. } | PollResult::Gone { message } => {
                tracing::warn!(host, error = message.as_str(), "feed poll failed");
            }
            _ => {}
        }
        let id = feed.id;
        if let Err(err) = self
            .0
            .store
            .write(move |tx| store::apply_poll(tx, id, result, now))
            .await
        {
            tracing::error!(host, %err, "saving a feed poll failed");
            return false;
        }
        true
    }

    async fn fetch_feed(&self, feed: &DueFeed, url: &Url, now: Millis) -> PollResult {
        let conditional = Conditional {
            etag: feed.etag.as_deref(),
            last_modified: feed.last_modified.as_deref(),
        };
        let ask = |conditional| self.fetcher().get(url, Kind::Page, conditional);
        let answer = match ask(conditional).await {
            // The old address's validators mean nothing at the new one.
            Ok(answer) if answer.status == 304 && answer.moved_to.is_some() => {
                ask(Conditional::default()).await
            }
            answer => answer,
        };
        let fetched = match answer {
            Ok(fetched) => fetched,
            Err(err) => return self.failed(feed, describe(err), None, now),
        };
        let moved_to = fetched
            .moved_to
            .as_ref()
            .and_then(|moved| normalize_url(moved.as_str()))
            .map(String::from);
        match fetched.status {
            304 => PollResult::NotModified {
                etag: fetched.etag,
                last_modified: fetched.last_modified,
                next_poll_at: self.next_after_success(now, fetched.max_age, fetched.retry_after),
            },
            200..=299 => {
                let id = feed.id;
                let stored = match self
                    .0
                    .store
                    .read(move |conn| store::poll_basis(conn, id))
                    .await
                {
                    Ok(stored) => stored,
                    Err(_) => return self.failed(feed, "Doppio could not read its own database.", None, now),
                };
                let parsed = match self
                    .extractor()
                    .feed(&fetched.body, &fetched.url, stored.fingerprints)
                    .await
                {
                    Ok(parsed) => parsed,
                    Err(NotAFeed::WebPage) => {
                        return self.failed(
                            feed,
                            "This address is a web page, not a feed. Remove it and add the feed's own address.",
                            None,
                            now,
                        );
                    }
                    Err(NotAFeed::Unreadable) => {
                        return self.failed(
                            feed,
                            "The address answers, but what it sends is not a feed Doppio can read.",
                            None,
                            now,
                        );
                    }
                };
                let mut next_poll_at =
                    self.next_after_success(now, fetched.max_age, fetched.retry_after);
                let (etag, last_modified) = if parsed.complete {
                    (fetched.etag, fetched.last_modified)
                } else {
                    tracing::warn!(host = host_of(url), "a feed was read without its bodies");
                    let rest = self.tuning().poll_interval * 4;
                    next_poll_at = next_poll_at.max(self.next_after_success(now, None, Some(rest)));
                    (None, None)
                };
                PollResult::Fetched {
                    title: parsed.title,
                    site_url: parsed.site_url,
                    etag,
                    last_modified,
                    entries: parsed.entries,
                    // Until its articles can be read, the feed stays where it was.
                    moved_to: moved_to
                        .filter(|_| parsed.complete)
                        .map(|url| NewAddress { url, guids: parsed.guids }),
                    new_followers: stored.new_followers,
                    next_poll_at,
                }
            }
            410 => PollResult::Gone {
                message: "The site says this feed is gone for good (HTTP 410). Remove it, or follow its new address.".to_owned(),
            },
            status => self.failed(feed, &describe_status(status), fetched.retry_after, now),
        }
    }
}
