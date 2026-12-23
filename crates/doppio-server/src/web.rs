//! The built web app, served from `DOPPIO_WEB_DIR`.

use std::path::Path;

use axum::Router;
use axum::extract::Request;
use axum::http::header::{CACHE_CONTROL, CONTENT_TYPE};
use axum::http::{HeaderValue, StatusCode};
use axum::middleware::{Next, from_fn};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::post;
use tower_http::services::{ServeDir, ServeFile};

use crate::error::Error;

const IMMUTABLE: &str = "public, max-age=31536000, immutable";
const REVALIDATE: &str = "no-cache";

pub fn router(dir: &Path) -> Router {
    let files = ServeDir::new(dir).not_found_service(ServeFile::new(dir.join("index.html")));
    Router::new()
        .fallback_service(files)
        .layer(from_fn(serve))
        .route("/share", post(share_too_early))
}

/// The service worker of the installed app takes what other apps share. A share gets here when
/// there is none, which is after a browser forgot the app's data. The app then finds no files
/// where the service worker leaves them, and says so.
async fn share_too_early() -> Redirect {
    Redirect::to("/?files")
}

/// A path that is not a file is a screen of the app, so it gets `index.html`, unless it looks
/// like a file (a missing script must not come back as HTML), belongs to the API, or is where other
/// programs ask what this server offers.
async fn serve(request: Request, next: Next) -> Response {
    let path = request.uri().path().to_owned();
    if path == "/api" || path.starts_with("/api/") || path.starts_with("/.well-known/") {
        return Error::not_found().into_response();
    }
    let looks_like_file = path
        .rsplit('/')
        .next()
        .is_some_and(|name| name.contains('.'));
    let mut response = next.run(request).await;

    if response.status() == StatusCode::NOT_FOUND {
        if looks_like_file {
            return StatusCode::NOT_FOUND.into_response();
        }
        *response.status_mut() = StatusCode::OK;
    }
    let is_html = response
        .headers()
        .get(CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.starts_with("text/html"));
    let hashed = path.starts_with("/assets/") && response.status().is_success() && !is_html;
    response.headers_mut().insert(
        CACHE_CONTROL,
        HeaderValue::from_static(if hashed { IMMUTABLE } else { REVALIDATE }),
    );
    response
}
