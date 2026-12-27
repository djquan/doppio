use std::net::SocketAddr;
use std::ops::Deref;
use std::os::unix::fs::DirBuilderExt;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use axum::Router;
use axum::extract::DefaultBodyLimit;
use axum::middleware::from_fn;
use tokio::net::TcpListener;
use tokio::sync::oneshot;
use tokio::task::JoinHandle;
use tower_http::compression::CompressionLayer;

use crate::api;
use crate::auth::{ATTEMPT_WINDOW, Hasher, RateLimiter, hash_secret, random_secret};
use crate::config::Config;
use crate::error::{Error, Result};
use crate::http;
use crate::mcp;
use crate::store::{self, Store};
use crate::work::{Runtime, Work};

pub const BODY_LIMIT: usize = 1024 * 1024;

const LOGIN_FAILURES_PER_USER: usize = 10;
const LOGIN_FAILURES_PER_ADDRESS: usize = 30;
const MAILBOX_REFUSALS_PER_USER: usize = 10;
const INVITE_FAILURES_PER_ADDRESS: usize = 20;

#[derive(Clone)]
pub struct AppState(Arc<Shared>);

pub struct Shared {
    pub store: Store,
    pub config: Config,
    pub work: Work,
    pub hasher: Hasher,
    pub login_by_user: RateLimiter,
    pub login_by_address: RateLimiter,
    pub invites_by_address: RateLimiter,
    /// Refused sign-ins to a mail server, so that Doppio cannot be used to guess a password there.
    pub mailbox_by_user: RateLimiter,
    pub tool_calls_by_user: RateLimiter,
    setup_token: Mutex<Option<[u8; 32]>>,
}

impl Deref for AppState {
    type Target = Shared;

    fn deref(&self) -> &Shared {
        &self.0
    }
}

impl AppState {
    fn new(store: Store, config: Config, work: Work, setup_token: Option<&str>) -> Result<Self> {
        Ok(Self(Arc::new(Shared {
            store,
            config,
            work,
            hasher: Hasher::new()?,
            login_by_user: RateLimiter::new(LOGIN_FAILURES_PER_USER, ATTEMPT_WINDOW),
            login_by_address: RateLimiter::new(LOGIN_FAILURES_PER_ADDRESS, ATTEMPT_WINDOW),
            invites_by_address: RateLimiter::new(INVITE_FAILURES_PER_ADDRESS, ATTEMPT_WINDOW),
            mailbox_by_user: RateLimiter::new(MAILBOX_REFUSALS_PER_USER, ATTEMPT_WINDOW),
            tool_calls_by_user: RateLimiter::new(mcp::CALLS_PER_WINDOW, mcp::CALL_WINDOW),
            setup_token: Mutex::new(setup_token.map(hash_secret)),
        })))
    }

    /// True if `given` is the setup token. There is none once setup is done.
    pub fn setup_token_matches(&self, given: &str) -> bool {
        let guard = self
            .setup_token
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        guard.is_some_and(|expected| expected == hash_secret(given))
    }

    pub fn retire_setup_token(&self) {
        *self
            .setup_token
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = None;
    }
}

pub fn router(state: AppState) -> Router {
    let api = api::router().split_for_parts().0;
    let rest = match &state.config.web_dir {
        Some(dir) => crate::web::router(dir),
        None => Router::new().fallback(|| async { Error::not_found() }),
    };
    api.merge(mcp::router())
        .fallback_service(rest)
        .layer(DefaultBodyLimit::max(BODY_LIMIT))
        .layer(from_fn(http::finish_reading))
        .layer(from_fn(http::log_requests))
        .layer(from_fn(http::security_headers))
        .layer(CompressionLayer::new())
        .with_state(state)
}

/// Docker waits ten seconds before it kills the process.
const REQUEST_GRACE: Duration = Duration::from_secs(3);

pub struct Server {
    pub addr: SocketAddr,
    pub store: Store,
    pub work: Work,
    /// Printed to the log on a first run. Tests read it from here.
    pub setup_token: Option<String>,
    stop: Option<oneshot::Sender<()>>,
    task: JoinHandle<std::io::Result<()>>,
}

impl Server {
    pub async fn start(config: Config) -> Result<Self> {
        Self::start_with(config, Runtime::production()).await
    }

    pub async fn start_with(config: Config, runtime: Runtime) -> Result<Self> {
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&config.data_dir)
            .map_err(|err| Error::internal(format!("cannot create the data directory: {err}")))?;
        let (path, backups) = (config.database_path(), config.backup_dir.clone());
        let store = tokio::task::spawn_blocking(move || {
            store::prepare_backup_dir(&backups)?;
            Store::open(&path, &backups)
        })
        .await
        .map_err(|_| Error::internal("opening the database panicked"))??;

        let setup_required = store.read(|conn| Ok(store::user_count(conn)? == 0)).await?;
        let setup_token = setup_required.then(|| random_secret("dps_")).transpose()?;
        let work = Work::start(store.clone(), &config, runtime).await?;
        let state = AppState::new(
            store.clone(),
            config.clone(),
            work.clone(),
            setup_token.as_deref(),
        )?;

        let listener = TcpListener::bind(config.listen)
            .await
            .map_err(|err| Error::internal(format!("cannot listen on {}: {err}", config.listen)))?;
        let addr = listener
            .local_addr()
            .map_err(|err| Error::internal(err.to_string()))?;
        let (stop, stopped) = oneshot::channel();
        let app = router(state).into_make_service_with_connect_info::<SocketAddr>();
        let task = tokio::spawn(async move {
            axum::serve(listener, app)
                .with_graceful_shutdown(async {
                    let _ = stopped.await;
                })
                .await
        });
        Ok(Self {
            addr,
            store,
            work,
            setup_token,
            stop: Some(stop),
            task,
        })
    }

    /// Stops accepting, lets requests in flight and background writes finish, and returns. A
    /// request that is still going after `REQUEST_GRACE` is cut off.
    pub async fn stop(mut self) -> Result<()> {
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
        let served = match tokio::time::timeout(REQUEST_GRACE, &mut self.task).await {
            Ok(ended) => ended
                .map_err(|_| Error::internal("the server task panicked"))?
                .map_err(|err| Error::internal(err.to_string())),
            Err(_) => {
                tracing::warn!("a request was still open at shutdown");
                self.task.abort();
                Ok(())
            }
        };
        self.work.shutdown().await;
        served
    }
}

/// Runs until SIGTERM or Ctrl-C.
pub async fn run(config: Config) -> Result<()> {
    let server = Server::start(config).await?;
    tracing::info!(addr = %server.addr, "listening");
    if let Some(token) = &server.setup_token {
        println!("No account exists yet. Open the app and use this setup token: {token}");
    }
    shutdown_signal().await;
    tracing::info!("shutting down");
    server.stop().await
}

async fn shutdown_signal() {
    use tokio::signal::unix::{SignalKind, signal};
    let term = async {
        match signal(SignalKind::terminate()) {
            Ok(mut term) => {
                term.recv().await;
            }
            Err(_) => std::future::pending().await,
        }
    };
    tokio::select! {
        () = term => {}
        _ = tokio::signal::ctrl_c() => {}
    }
}
