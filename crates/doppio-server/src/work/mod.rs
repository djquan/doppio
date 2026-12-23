//! Background work. It is found by looking at the database, so a crash loses nothing: a feed
//! is due when its time has passed, and a page is waiting while its row is there.

mod backups;
mod files;
mod images;
mod limiter;
mod mailboxes;
mod pages;
mod polls;
mod retention;

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use tokio::sync::Notify;
use tokio::task::{JoinHandle, JoinSet};
use uuid::Uuid;

pub use files::FileFailure;
pub use images::{Image, ImageCache, ImageError};
use limiter::Limiter;
pub use polls::{describe, describe_status};

use crate::api::types::Millis;
use crate::clock::Clock;
use crate::config::Config;
use crate::error::{Error, Result};
use crate::extract::{Extractor, SignedImages};
use crate::fetch::{AddressPolicy, FetchLimits, Fetcher};
use crate::files::FileShelf;
use crate::mail::{MailClient, MailLimits, Passwords};
use crate::parser::Parser;
use crate::store::{self, Store};

const DAY_MS: Millis = 24 * 60 * 60 * 1000;
/// How many due items of a kind one pass starts at least, if there are that many.
const PASS: usize = 500;

#[derive(Debug, Clone)]
pub struct Tuning {
    pub poll_interval: Duration,
    pub max_interval: Duration,
    /// Everything about one poll: the fetch, reading the feed, and sanitizing it.
    pub poll_timeout: Duration,
    /// The pause between two checks of a mailbox.
    pub mail_interval: Duration,
    /// Everything about one check. What it stored by then stays.
    pub mail_timeout: Duration,
    /// Everything about one page, which may turn out to be a long PDF.
    pub page_timeout: Duration,
    /// How long after each failure a page is tried again. Three retries, then it has failed.
    pub page_retries: [Duration; 3],
    pub concurrency: usize,
    pub per_host: usize,
    /// How often the background loop looks for due work when nothing wakes it.
    pub idle_wait: Duration,
    pub shutdown_grace: Duration,
    /// How long an item is left alone after its result could not be saved.
    pub hold: Duration,
    /// All of one request a person waits for, such as looking up a feed.
    pub interactive_timeout: Duration,
}

impl Default for Tuning {
    fn default() -> Self {
        let hours = |n: u64| Duration::from_secs(n * 3600);
        Self {
            poll_interval: Duration::from_secs(30 * 60),
            max_interval: hours(24),
            poll_timeout: Duration::from_secs(60),
            mail_interval: Duration::from_secs(10 * 60),
            mail_timeout: Duration::from_secs(5 * 60),
            page_timeout: Duration::from_secs(180),
            page_retries: [hours(1), hours(3), hours(8)],
            concurrency: 8,
            per_host: 2,
            idle_wait: Duration::from_secs(5),
            shutdown_grace: Duration::from_secs(5),
            hold: Duration::from_secs(10 * 60),
            interactive_timeout: Duration::from_secs(30),
        }
    }
}

/// What a server runs on. Production uses the defaults. Tests move the clock, change the
/// limits, and drive the work by hand.
#[derive(Clone)]
pub struct Runtime {
    pub clock: Clock,
    pub limits: FetchLimits,
    pub mail_limits: MailLimits,
    /// Which certificates of mail servers to trust, instead of what this computer trusts. Only a
    /// test can set it, by starting the server itself.
    pub mail_tls: Option<Arc<rustls::ClientConfig>>,
    /// Overrides what `DOPPIO_ALLOW_PRIVATE_NETWORK` would choose.
    pub policy: Option<AddressPolicy>,
    pub tuning: Tuning,
    pub parser: Parser,
    /// Run the loop that finds due work. Tests turn it off and call `settle`.
    pub background: bool,
}

impl Runtime {
    pub fn production() -> Self {
        Self {
            clock: Clock::system(),
            limits: FetchLimits::default(),
            mail_limits: MailLimits::default(),
            mail_tls: None,
            policy: None,
            tuning: Tuning::default(),
            parser: Parser::this_program(),
            background: true,
        }
    }
}

/// Whether `interval` is over since `last`. It is too if `last` is in the future, because the clock
/// was ahead then.
fn has_passed(last: Millis, interval: Millis, now: Millis) -> bool {
    !(0..interval).contains(&(now - last))
}

#[derive(Default)]
struct Running {
    active: HashSet<Key>,
    /// Items whose last attempt could not be recorded, and when that was. Kept in memory because
    /// the database is what failed.
    held: HashMap<Key, Millis>,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Key {
    Feed(i64),
    Page(i64),
    /// By its connection.
    Mailbox(Uuid),
}

struct Release {
    work: Work,
    key: Key,
}

impl Drop for Release {
    fn drop(&mut self) {
        self.work.running().active.remove(&self.key);
    }
}

struct Inner {
    store: Store,
    clock: Clock,
    fetcher: Fetcher,
    extractor: Extractor,
    mail: MailClient,
    passwords: Passwords,
    /// Held while a password and the connection it is for are changed together.
    connecting: tokio::sync::Mutex<()>,
    limiter: Limiter,
    /// For requests a person is waiting on, so a backlog of background work does not delay them.
    interactive: Limiter,
    tuning: Tuning,
    images: ImageCache,
    files: FileShelf,
    retention_days: u32,
    wake: Notify,
    stop: Notify,
    stopping: AtomicBool,
    running: Mutex<Running>,
    tasks: tokio::sync::Mutex<JoinSet<()>>,
    looping: Mutex<Option<JoinHandle<()>>>,
    last_retention: Mutex<Option<Millis>>,
    backup_dir: PathBuf,
    /// When a backup was last tried, so that one that fails is not tried without a pause.
    last_backup: Mutex<Option<Millis>>,
    last_file_backup: Mutex<Option<Millis>>,
}

#[derive(Clone)]
pub struct Work(Arc<Inner>);

impl Work {
    pub async fn start(store: Store, config: &Config, runtime: Runtime) -> Result<Self> {
        let policy = runtime.policy.unwrap_or(if config.allow_private_network {
            AddressPolicy::AllowPrivate
        } else {
            AddressPolicy::PublicOnly
        });
        let mail = MailClient::new(policy.clone(), runtime.mail_tls, runtime.mail_limits)
            .map_err(|_| Error::internal("the mail client could not start"))?;
        let fetcher = Fetcher::new(policy, runtime.limits)
            .map_err(|_| Error::internal("the fetcher could not start"))?;
        let key = store.write(store::image_key).await?;
        let extractor = Extractor::new(SignedImages::new(key), runtime.parser);
        let tuning = runtime.tuning;
        let limiter = Limiter::new(tuning.concurrency, tuning.per_host);
        let interactive = Limiter::new(tuning.concurrency, tuning.per_host * 2);
        let images = ImageCache::open(
            config.data_dir.join("images"),
            config.image_cache_bytes,
            fetcher.clone(),
        )
        .await?;
        let files = FileShelf::open(
            config.data_dir.join("files"),
            config.backup_dir.join("files"),
        )?;
        let work = Self(Arc::new(Inner {
            store,
            clock: runtime.clock,
            fetcher,
            extractor,
            mail,
            passwords: Passwords::new(config.data_dir.join("mailboxes")),
            connecting: tokio::sync::Mutex::new(()),
            limiter,
            interactive,
            tuning,
            images,
            files,
            retention_days: config.feed_retention_days,
            wake: Notify::new(),
            stop: Notify::new(),
            stopping: AtomicBool::new(false),
            running: Mutex::new(Running::default()),
            tasks: tokio::sync::Mutex::new(JoinSet::new()),
            looping: Mutex::new(None),
            last_retention: Mutex::new(None),
            backup_dir: config.backup_dir.clone(),
            last_backup: Mutex::new(None),
            last_file_backup: Mutex::new(None),
        }));
        if let Err(err) = work.sweep_passwords().await {
            tracing::error!(%err, "looking for old mailbox passwords failed");
        }
        if runtime.background {
            let handle = tokio::spawn(work.clone().run_loop());
            *work
                .0
                .looping
                .lock()
                .unwrap_or_else(PoisonError::into_inner) = Some(handle);
        }
        Ok(work)
    }

    pub fn clock(&self) -> &Clock {
        &self.0.clock
    }

    pub fn fetcher(&self) -> &Fetcher {
        &self.0.fetcher
    }

    pub fn extractor(&self) -> &Extractor {
        &self.0.extractor
    }

    pub fn images(&self) -> &ImageCache {
        &self.0.images
    }

    pub fn tuning(&self) -> &Tuning {
        &self.0.tuning
    }

    /// Tells the loop there is new work.
    pub fn wake(&self) {
        self.0.wake.notify_one();
    }

    /// Starts everything that is due and not already running. Returns how many it started.
    pub async fn start_due(&self) -> Result<usize> {
        if self.0.stopping.load(Ordering::SeqCst) {
            return Ok(0);
        }
        let now = self.0.clock.now();
        // What runs is due until it is done, and must not hide what is not started yet.
        let limit = PASS + {
            let running = self.running();
            running.active.len() + running.held.len()
        };
        let (feeds, pages, mailboxes) = self
            .0
            .store
            .read(move |conn| {
                Ok((
                    store::due_feeds(conn, now, limit)?,
                    store::due_page_fetches(conn, now, limit)?,
                    store::due_mailboxes(conn, now, limit)?,
                ))
            })
            .await?;
        let mut tasks = self.0.tasks.lock().await;
        let mut started = 0;
        for feed in feeds {
            started += self.start_one(&mut tasks, Key::Feed(feed.id), now, |work| async move {
                work.poll_feed(feed).await
            });
        }
        for job in pages {
            started += self.start_one(&mut tasks, Key::Page(job.id), now, |work| async move {
                work.fetch_page(job).await
            });
        }
        for mailbox in mailboxes {
            let key = Key::Mailbox(mailbox.connection.id);
            started += self.start_one(&mut tasks, key, now, |work| async move {
                work.check_mailbox(mailbox).await
            });
        }
        Ok(started)
    }

    /// Runs one item in a task of its own, unless it is running or held. Returns how many it
    /// started. An item that panics, or whose result could not be saved, is held.
    fn start_one<F>(
        &self,
        tasks: &mut JoinSet<()>,
        key: Key,
        now: Millis,
        run: impl FnOnce(Self) -> F,
    ) -> usize
    where
        F: Future<Output = bool> + Send + 'static,
    {
        if self.is_held(key, now) || !self.running().active.insert(key) {
            return 0;
        }
        let (work, release) = (self.clone(), self.release(key));
        let item = run(self.clone());
        tasks.spawn(async move {
            let _release = release;
            if !matches!(tokio::spawn(item).await, Ok(true)) {
                work.hold(key);
            }
        });
        1
    }

    fn running(&self) -> std::sync::MutexGuard<'_, Running> {
        self.0
            .running
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    fn hold(&self, key: Key) {
        let now = self.0.clock.now();
        self.running().held.insert(key, now);
    }

    fn is_held(&self, key: Key, now: Millis) -> bool {
        let hold = Self::ms(self.0.tuning.hold);
        let mut running = self.running();
        running
            .held
            .retain(|_, since| !has_passed(*since, hold, now));
        running.held.contains_key(&key)
    }

    fn release(&self, key: Key) -> Release {
        Release {
            work: self.clone(),
            key,
        }
    }

    async fn join_all(&self) {
        let mut tasks = self.0.tasks.lock().await;
        while let Some(done) = tasks.join_next().await {
            if let Err(err) = done
                && err.is_panic()
            {
                tracing::error!("a background task panicked");
            }
        }
    }

    /// Runs what is due, and what that makes due, until nothing is. Tests call this after
    /// moving the clock.
    pub async fn settle(&self) {
        self.back_up_if_due().await;
        self.back_up_files_if_due().await;
        if self.retention_due() {
            self.run_retention().await;
        }
        loop {
            let started = match self.start_due().await {
                Ok(started) => started,
                Err(err) => {
                    tracing::error!(%err, "looking for due work failed");
                    0
                }
            };
            self.join_all().await;
            if started == 0 {
                break;
            }
        }
    }

    async fn run_loop(self) {
        loop {
            if self.0.stopping.load(Ordering::SeqCst) {
                break;
            }
            self.back_up_if_due().await;
            self.back_up_files_if_due().await;
            if self.retention_due() {
                self.run_retention().await;
            }
            if let Err(err) = self.start_due().await {
                tracing::error!(%err, "looking for due work failed");
            }
            self.reap().await;
            tokio::select! {
                () = self.0.wake.notified() => {}
                () = self.0.stop.notified() => {}
                () = tokio::time::sleep(self.0.tuning.idle_wait) => {}
            }
        }
    }

    async fn reap(&self) {
        let mut tasks = self.0.tasks.lock().await;
        while let Some(done) = tasks.try_join_next() {
            if let Err(err) = done
                && err.is_panic()
            {
                tracing::error!("a background task panicked");
            }
        }
    }

    fn retention_due(&self) -> bool {
        let now = self.0.clock.now();
        self.0
            .last_retention
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .is_none_or(|last| has_passed(last, DAY_MS, now))
    }

    /// Stops starting work and lets what is running finish its writes.
    pub async fn shutdown(&self) {
        self.0.stopping.store(true, Ordering::SeqCst);
        self.0.stop.notify_waiters();
        self.0.stop.notify_one();
        let looping = self
            .0
            .looping
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        let abort_loop = looping.as_ref().map(tokio::task::JoinHandle::abort_handle);
        let drained = async {
            if let Some(handle) = looping {
                let _ = handle.await;
            }
            self.join_all().await;
        };
        if tokio::time::timeout(self.0.tuning.shutdown_grace, drained)
            .await
            .is_err()
        {
            tracing::warn!("background work was still running at shutdown");
            if let Some(handle) = abort_loop {
                handle.abort();
            }
            self.0.tasks.lock().await.abort_all();
        }
    }
}

impl Work {
    /// A fetch on behalf of a request, within the same limits as the poller's.
    pub async fn fetch(
        &self,
        url: &url::Url,
        kind: crate::fetch::Kind,
        conditional: crate::fetch::Conditional<'_>,
    ) -> std::result::Result<crate::fetch::Fetched, crate::fetch::FetchError> {
        let _places = self
            .0
            .interactive
            .acquire(&crate::fetch::host_of(url))
            .await
            .ok_or(crate::fetch::FetchError::Connect)?;
        self.0.fetcher.get(url, kind, conditional).await
    }
}

impl Work {
    /// Runs what a person is waiting for under one overall time limit.
    pub async fn within<T>(&self, work: impl std::future::Future<Output = Result<T>>) -> Result<T> {
        tokio::time::timeout(self.0.tuning.interactive_timeout, work)
            .await
            .unwrap_or_else(|_| Err(Error::upstream("The site took too long to answer.")))
    }
}
