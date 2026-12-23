//! Fetching the page behind a saved address or a teaser.

use std::time::Duration;

use url::Url;

use super::Work;
use crate::api::types::Millis;
use crate::extract::PageAnswer;
use crate::fetch::{Conditional, Kind, host_of};
use crate::store::{self, PageJob, PageOutcome};
use doppio_ingest::charset::decode_text;

fn is_readable_type(content_type: Option<&str>) -> bool {
    content_type.is_none_or(|kind| {
        let kind = kind.to_ascii_lowercase();
        kind.starts_with("text/") || kind.contains("html") || kind.contains("xml")
    })
}

const DAY: Duration = Duration::from_secs(24 * 60 * 60);

impl Work {
    /// Fetches one page and records the result. False if it could not be recorded.
    pub(super) async fn fetch_page(&self, job: PageJob) -> bool {
        let now = self.clock().now();
        let host = Url::parse(&job.url)
            .map(|url| host_of(&url))
            .unwrap_or_default();
        let outcome = match Url::parse(&job.url) {
            Ok(url) => match self.0.limiter.acquire(&host).await {
                None => return false,
                Some(_places) => {
                    match tokio::time::timeout(
                        self.tuning().poll_timeout,
                        self.page_outcome(&job, &url, now),
                    )
                    .await
                    {
                        Ok(outcome) => outcome,
                        Err(_) => self.retry_or_fail(&job, None, true, now),
                    }
                }
            },
            Err(_) => self.retry_or_fail(&job, None, false, now),
        };
        if let PageOutcome::Failed = outcome {
            tracing::warn!(host, "a page could not be fetched for good");
        }
        let queued = job.clone();
        if let Err(err) = self
            .0
            .store
            .write(move |tx| store::apply_page(tx, &queued, outcome, now))
            .await
        {
            tracing::error!(host, %err, "saving a fetched page failed");
            return false;
        }
        true
    }

    async fn page_outcome(&self, job: &PageJob, url: &Url, now: Millis) -> PageOutcome {
        let fetched = match self
            .fetcher()
            .get(url, Kind::Page, Conditional::default())
            .await
        {
            Ok(fetched) => fetched,
            Err(err) => return self.retry_or_fail(job, None, err.is_transient(), now),
        };
        match fetched.status {
            200..=299 => {}
            408 | 425 | 429 | 500..=599 => {
                return self.retry_or_fail(job, fetched.retry_after, true, now);
            }
            _ => return self.retry_or_fail(job, None, false, now),
        }
        if !is_readable_type(fetched.content_type.as_deref()) {
            return self.retry_or_fail(job, None, false, now);
        }
        let html = decode_text(&fetched.body, fetched.content_type.as_deref());
        match self.extractor().page(&html, fetched.url.clone()).await {
            PageAnswer::Article(body) => PageOutcome::Fetched(body),
            PageAnswer::NoArticle => self.retry_or_fail(job, None, false, now),
            PageAnswer::NoAnswer => self.retry_or_fail(job, None, true, now),
        }
    }

    /// A transient failure is tried again after a delay, three times. Anything else, and the
    /// fourth failure, ends the job as failed.
    fn retry_or_fail(
        &self,
        job: &PageJob,
        wait: Option<Duration>,
        transient: bool,
        now: Millis,
    ) -> PageOutcome {
        let attempts = job.attempts + 1;
        let delays = &self.tuning().page_retries;
        if transient
            && let Some(delay) = usize::try_from(attempts - 1)
                .ok()
                .and_then(|i| delays.get(i))
        {
            let delay = wait.map_or(*delay, |wait| wait.max(*delay));
            return PageOutcome::Retry {
                attempts,
                next_attempt_at: now.saturating_add(Self::ms(delay.min(DAY))),
            };
        }
        PageOutcome::Failed
    }
}
