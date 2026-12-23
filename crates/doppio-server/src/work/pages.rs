//! Fetching the page behind a saved address or a teaser.

use std::path::PathBuf;
use std::time::Duration;

use percent_encoding::percent_decode_str;
use url::Url;

use super::{FileFailure, Work};
use crate::api::types::Millis;
use crate::error::Error;
use crate::extract::PageAnswer;
use crate::fetch::{Conditional, Fetched, Kind, host_of};
use crate::files::{FileKind, KeptFile, original_at};
use crate::store::{self, PageJob, PageOutcome};
use doppio_ingest::charset::decode_text;

fn is_readable_type(content_type: Option<&str>) -> bool {
    content_type.is_none_or(|kind| {
        let kind = kind.to_ascii_lowercase();
        kind.starts_with("text/") || kind.contains("html") || kind.contains("xml")
    })
}

/// Whether an answer is a PDF or an EPUB. What calls itself text and only has the mark of a PDF
/// somewhere in it is about such a file.
fn is_file(fetched: &Fetched) -> bool {
    let says_text =
        fetched.content_type.is_some() && is_readable_type(fetched.content_type.as_deref());
    let marked = fetched.body.starts_with(b"%PDF-") || fetched.body.starts_with(b"PK\x03\x04");
    FileKind::of(&fetched.body).is_some() && (marked || !says_text)
}

/// What the last part of an address calls a file.
fn name_in(url: &Url) -> Option<String> {
    let last = url.path_segments()?.next_back()?;
    let name = percent_decode_str(last).decode_utf8().ok()?;
    (!name.is_empty()).then(|| name.into_owned())
}

const DAY: Duration = Duration::from_secs(24 * 60 * 60);

impl Work {
    /// Fetches one page and records the result. False if it could not be recorded.
    pub(super) async fn fetch_page(&self, mut job: PageJob) -> bool {
        let now = self.clock().now();
        if let Some(address) = self.address_of_lost_file(&job).await {
            job.url = address;
        }
        let host = Url::parse(&job.url)
            .map(|url| host_of(&url))
            .unwrap_or_default();
        let outcome = match Url::parse(&job.url) {
            Ok(url) => match self.0.limiter.acquire(&host).await {
                None => return false,
                Some(_places) => {
                    match tokio::time::timeout(
                        self.tuning().page_timeout,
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
        if let Some(hash) = original_at(url.as_str()) {
            return self.stored_outcome(job, hash, now).await;
        }
        let kind = match job.document_id {
            Some(_) => Kind::Saved,
            None => Kind::Page,
        };
        let fetched = match self.fetcher().get(url, kind, Conditional::default()).await {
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
        if kind == Kind::Saved && is_file(&fetched) {
            return self.fetched_file(job, &fetched, now).await;
        }
        if !is_readable_type(fetched.content_type.as_deref()) {
            return self.retry_or_fail(job, None, false, now);
        }
        let html = decode_text(&fetched.body, fetched.content_type.as_deref());
        match self.extractor().page(&html, fetched.url.clone()).await {
            PageAnswer::Article(_) if self.has_file(job).await => {
                self.retry_or_fail(job, None, false, now)
            }
            PageAnswer::Article(body) => PageOutcome::Fetched(body),
            PageAnswer::NoArticle => self.retry_or_fail(job, None, false, now),
            PageAnswer::NoAnswer => self.retry_or_fail(job, None, true, now),
        }
    }

    /// Where to get a file again that was removed while its document was deleted.
    async fn address_of_lost_file(&self, job: &PageJob) -> Option<String> {
        let hash = original_at(&job.url)?;
        if self.files().has(hash) {
            return None;
        }
        let document = job.document_id?;
        self.0
            .store
            .read(move |conn| store::document_address(conn, document))
            .await
            .ok()?
    }

    /// Whether the document of this job has its file. A sign in page that the address leads to by
    /// now must not take the place of it.
    async fn has_file(&self, job: &PageJob) -> bool {
        let Some(document) = job.document_id else {
            return false;
        };
        let found = self
            .0
            .store
            .read(move |conn| store::file_of(conn, document))
            .await;
        found.map_or(true, |found| {
            found.is_some_and(|(file, _)| self.files().has(&file.sha256))
        })
    }

    /// The address leads to a PDF or an EPUB.
    async fn fetched_file(&self, job: &PageJob, fetched: &Fetched, now: Millis) -> PageOutcome {
        let outcome = async {
            let mut incoming = self.files().incoming().await?;
            incoming.write(&fetched.body).await?;
            let Some(arrived) = incoming.finish().await? else {
                return Ok(self.retry_or_fail(job, None, false, now));
            };
            let (path, file) = (arrived.path().to_owned(), arrived.file.clone());
            let name = name_in(&fetched.url);
            let outcome = self.file_outcome(job, path, file, name, now).await;
            if let PageOutcome::File(_) = outcome {
                self.files().keep(arrived).await?;
            }
            Ok::<_, Error>(outcome)
        };
        outcome.await.unwrap_or_else(|err| {
            tracing::error!(%err, "a fetched file could not be stored");
            self.retry_or_fail(job, None, true, now)
        })
    }

    /// Reads again the file that a document was read from.
    async fn stored_outcome(&self, job: &PageJob, hash: &str, now: Millis) -> PageOutcome {
        let Some(document) = job.document_id else {
            return self.retry_or_fail(job, None, false, now);
        };
        let wanted = hash.to_owned();
        let found = self
            .0
            .store
            .read(move |conn| store::file_of(conn, document))
            .await;
        match found {
            Ok(Some((file, name))) if file.sha256 == wanted && self.files().has(&wanted) => {
                let path = self.files().path(&wanted);
                self.file_outcome(job, path, file, name, now).await
            }
            Ok(_) => self.retry_or_fail(job, None, false, now),
            Err(_) => self.retry_or_fail(job, None, true, now),
        }
    }

    async fn file_outcome(
        &self,
        job: &PageJob,
        path: PathBuf,
        file: KeptFile,
        name: Option<String>,
        now: Millis,
    ) -> PageOutcome {
        match self.read_file(path, file, name).await {
            Ok(file) => PageOutcome::File(Box::new(file)),
            Err(FileFailure::Problem(problem)) => {
                tracing::info!(?problem, "a file could not be read");
                self.retry_or_fail(job, None, false, now)
            }
            Err(FileFailure::NoAnswer) => self.retry_or_fail(job, None, true, now),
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
