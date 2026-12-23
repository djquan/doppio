//! A real HTTP origin inside the test process, with faults a real site has.

use std::collections::HashMap;
use std::io::Write;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use axum::Router;
use axum::body::Body;
use axum::extract::{Request, State as Shared};
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::Response;
use tokio::net::TcpListener;
use tokio::task::JoinHandle;

#[derive(Clone)]
pub struct Route {
    status: u16,
    content_type: String,
    body: Vec<u8>,
    headers: Vec<(String, String)>,
    delay: Option<Duration>,
    drip: Option<Duration>,
    gzip: bool,
    truncate_after: Option<usize>,
    hang: bool,
    etag: Option<String>,
}

impl Route {
    pub fn new(status: u16, content_type: &str, body: impl Into<Vec<u8>>) -> Self {
        Self {
            status,
            content_type: content_type.to_owned(),
            body: body.into(),
            headers: Vec::new(),
            delay: None,
            drip: None,
            gzip: false,
            truncate_after: None,
            hang: false,
            etag: None,
        }
    }

    pub fn html(body: impl Into<Vec<u8>>) -> Self {
        Self::new(200, "text/html; charset=utf-8", body)
    }

    pub fn feed(body: impl Into<Vec<u8>>) -> Self {
        Self::new(200, "application/rss+xml", body)
    }

    pub fn image(body: impl Into<Vec<u8>>) -> Self {
        Self::new(200, "image/png", body)
    }

    pub fn status(status: u16) -> Self {
        Self::new(status, "text/plain", "")
    }

    pub fn redirect(status: u16, to: &str) -> Self {
        Self::new(status, "text/plain", "").header("location", to)
    }

    pub fn header(mut self, name: &str, value: &str) -> Self {
        self.headers.push((name.to_owned(), value.to_owned()));
        self
    }

    /// Waits before answering.
    pub fn delay(mut self, delay: Duration) -> Self {
        self.delay = Some(delay);
        self
    }

    /// Sends the body in pieces with a pause after each.
    pub fn drip(mut self, pause: Duration) -> Self {
        self.drip = Some(pause);
        self
    }

    pub fn gzip(mut self) -> Self {
        self.gzip = true;
        self
    }

    /// Promises the whole body and breaks the connection after `bytes` of it.
    pub fn truncated_after(mut self, bytes: usize) -> Self {
        self.truncate_after = Some(bytes);
        self
    }

    /// Accepts the request and never answers.
    pub fn hang(mut self) -> Self {
        self.hang = true;
        self
    }

    /// Answers 304 to a request that sends this tag, and sends it with every 200.
    pub fn etag(mut self, tag: &str) -> Self {
        self.etag = Some(tag.to_owned());
        self
    }
}

#[derive(Clone, Debug)]
pub struct Hit {
    pub path: String,
    pub headers: HashMap<String, String>,
}

#[derive(Default)]
struct Hits {
    routes: Mutex<HashMap<String, Route>>,
    hits: Mutex<Vec<Hit>>,
}

pub struct Origin {
    pub addr: SocketAddr,
    state: Arc<Hits>,
    task: JoinHandle<()>,
}

impl Drop for Origin {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl Origin {
    pub async fn start() -> Self {
        Self::start_at("127.0.0.1").await
    }

    /// An origin whose host is another one than that of `start`.
    pub async fn start_elsewhere() -> Self {
        Self::start_at("127.0.0.2").await
    }

    async fn start_at(host: &str) -> Self {
        let state = Arc::new(Hits::default());
        let app = Router::new().fallback(serve).with_state(Arc::clone(&state));
        let listener = TcpListener::bind((host, 0)).await.unwrap();
        let addr = listener.local_addr().unwrap();
        let task = tokio::spawn(async move {
            axum::serve(listener, app).await.ok();
        });
        Self { addr, state, task }
    }

    /// The address of `path` on this origin, as a client would write it.
    pub fn url(&self, path: &str) -> String {
        format!("http://{}{path}", self.addr)
    }

    /// The same, reached by the name `localhost` instead of the address.
    pub fn localhost_url(&self, path: &str) -> String {
        format!("http://localhost:{}{path}", self.addr.port())
    }

    pub fn set(&self, path: &str, route: Route) {
        self.state
            .routes
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(path.to_owned(), route);
    }

    pub fn hits(&self, path: &str) -> Vec<Hit> {
        self.state
            .hits
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .filter(|hit| hit.path == path)
            .cloned()
            .collect()
    }

    pub fn hit_count(&self, path: &str) -> usize {
        self.hits(path).len()
    }

    pub fn all_hits(&self) -> usize {
        self.state
            .hits
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .len()
    }
}

fn header_map(headers: &HeaderMap) -> HashMap<String, String> {
    headers
        .iter()
        .filter_map(|(name, value)| Some((name.to_string(), value.to_str().ok()?.to_owned())))
        .collect()
}

async fn serve(Shared(state): Shared<Arc<Hits>>, request: Request) -> Response {
    let path = request.uri().path().to_owned();
    let headers = header_map(request.headers());
    state
        .hits
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push(Hit {
            path: path.clone(),
            headers: headers.clone(),
        });
    let route = {
        let routes = state.routes.lock().unwrap_or_else(PoisonError::into_inner);
        let with_query = request.uri().path_and_query().map(|full| full.as_str());
        with_query
            .and_then(|full| routes.get(full))
            .or_else(|| routes.get(&path))
            .cloned()
    };
    let Some(route) = route else {
        return Response::builder()
            .status(StatusCode::NOT_FOUND)
            .body(Body::empty())
            .unwrap();
    };
    if route.hang {
        tokio::time::sleep(Duration::from_secs(3600)).await;
    }
    if let Some(delay) = route.delay {
        tokio::time::sleep(delay).await;
    }
    if let Some(tag) = &route.etag
        && headers.get("if-none-match") == Some(tag)
    {
        return Response::builder()
            .status(StatusCode::NOT_MODIFIED)
            .header("etag", tag)
            .body(Body::empty())
            .unwrap();
    }
    let mut body = route.body.clone();
    let mut builder = Response::builder()
        .status(StatusCode::from_u16(route.status).unwrap())
        .header("content-type", &route.content_type);
    if let Some(tag) = &route.etag {
        builder = builder.header("etag", tag);
    }
    for (name, value) in &route.headers {
        builder = builder.header(name, HeaderValue::from_str(value).unwrap());
    }
    if route.gzip {
        let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        encoder.write_all(&body).unwrap();
        body = encoder.finish().unwrap();
        builder = builder.header("content-encoding", "gzip");
    }
    if let Some(cut) = route.truncate_after {
        let promised = body.len();
        let sent = body[..cut.min(body.len())].to_vec();
        let stream = futures_util::stream::unfold(0, move |step| {
            let sent = sent.clone();
            async move {
                match step {
                    0 => Some((Ok(axum::body::Bytes::from(sent)), 1)),
                    1 => {
                        tokio::time::sleep(Duration::from_millis(150)).await;
                        Some((
                            Err(std::io::Error::other("the origin broke the connection")),
                            2,
                        ))
                    }
                    _ => None,
                }
            }
        });
        return builder
            .header("content-length", promised)
            .body(Body::from_stream(stream))
            .unwrap();
    }
    if let Some(pause) = route.drip {
        let pieces: Vec<Vec<u8>> = body.chunks(64).map(<[u8]>::to_vec).collect();
        let stream = futures_util::stream::unfold(pieces.into_iter(), move |mut rest| async move {
            let piece = rest.next()?;
            tokio::time::sleep(pause).await;
            Some((
                Ok::<_, std::io::Error>(axum::body::Bytes::from(piece)),
                rest,
            ))
        });
        return builder.body(Body::from_stream(stream)).unwrap();
    }
    builder.body(Body::from(body)).unwrap()
}
