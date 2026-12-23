use axum::Json;
use axum::extract::{DefaultBodyLimit, State};
use doppio_ingest::article::ImageRewriter;
use utoipa_axum::router::{OpenApiRouter, UtoipaMethodRouterExt};
use utoipa_axum::routes;

use super::docs::*;
use super::documents::SAVE_BODY_LIMIT;
use super::extract::{ApiJson, ApiPath};
use super::types::*;
use super::validate;
use crate::app::AppState;
use crate::auth::Auth;
use crate::error::{Error, Result};
use crate::fetch::normalize_url;
use crate::store::{self, KindleBookInput, MAX_KINDLE_OFFSET};

const MAX_HIGHLIGHTS: usize = 200;
const MAX_NAME_CHARS: usize = 200;

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list_kindle_books))
        .routes(routes!(sync_kindle_book).layer(DefaultBodyLimit::max(SAVE_BODY_LIMIT)))
}

/// Every Kindle book that was ever sent, deleted ones too, so a client can tell what to read.
#[utoipa::path(
    get, path = "/kindle/books", operation_id = "listKindleBooks", tag = "kindle",
    security(("cookie" = []), ("bearer" = [])),
    responses((status = 200, body = KindleBooks), E401, E500)
)]
async fn list_kindle_books(State(app): State<AppState>, auth: Auth) -> Result<Json<KindleBooks>> {
    let user = auth.user.id;
    let books = app
        .store
        .read(move |conn| store::list_kindle_books(conn, user))
        .await?;
    Ok(Json(KindleBooks { books }))
}

/// Adds the book and its highlights, and applies what changed in Kindle since. Repeating it changes
/// nothing. A person's own notes, colors, tags and deletions stay: when a note changed on both
/// sides, both texts are kept.
#[utoipa::path(
    put, path = "/kindle/books/{asin}", operation_id = "syncKindleBook", tag = "kindle",
    security(("cookie" = []), ("bearer" = [])),
    params(("asin" = String, Path, description = "What Amazon calls the book")),
    request_body = SyncKindleBookRequest,
    responses((status = 200, body = KindleBookResult), E400, E401, E403, E413, E500)
)]
async fn sync_kindle_book(
    State(app): State<AppState>,
    auth: Auth,
    ApiPath(asin): ApiPath<String>,
    ApiJson(request): ApiJson<SyncKindleBookRequest>,
) -> Result<Json<KindleBookResult>> {
    name("the asin", &asin)?;
    let title = request.title.trim().to_owned();
    if title.is_empty() {
        return Err(Error::invalid("the title is empty"));
    }
    validate::text_at_most("the title", &title, 500)?;
    let author = request
        .author
        .map(|author| author.trim().to_owned())
        .filter(|author| !author.is_empty());
    validate::text_at_most("the author", author.as_deref().unwrap_or_default(), 500)?;
    if let Some(marker) = &request.marker {
        name("the marker", marker)?;
    }
    if request.highlights.len() > MAX_HIGHLIGHTS {
        return Err(Error::invalid(format!(
            "at most {MAX_HIGHLIGHTS} highlights"
        )));
    }
    for highlight in &request.highlights {
        check(highlight)?;
    }
    let cover = request
        .cover_url
        .as_deref()
        .and_then(normalize_url)
        .map(|url| app.work.extractor().images().rewrite(&url));
    let input = KindleBookInput {
        user: auth.user.id,
        asin,
        title,
        author,
        cover,
        marker: request.marker,
        at: validate::clamp_at(request.at),
        highlights: request.highlights,
    };
    let now = app.work.clock().now();
    let result = app
        .store
        .write(move |tx| store::sync_kindle_book(tx, &input, now))
        .await?;
    Ok(Json(result))
}

fn name(label: &str, text: &str) -> Result<()> {
    if text.trim().is_empty() {
        return Err(Error::invalid(format!("{label} is empty")));
    }
    validate::text_at_most(label, text, MAX_NAME_CHARS)
}

fn check(highlight: &KindleHighlight) -> Result<()> {
    name("the external id", &highlight.external_id)?;
    if highlight.quote.trim().is_empty() && highlight.note.trim().is_empty() {
        return Err(Error::invalid("a highlight has neither a quote nor a note"));
    }
    validate::text_at_most("the quote", &highlight.quote, validate::MAX_QUOTE_CHARS)?;
    validate::text_at_most("the note", &highlight.note, validate::MAX_NOTE_CHARS)?;
    if !(0..=MAX_KINDLE_OFFSET).contains(&highlight.offset) {
        return Err(Error::invalid("the offset is out of range"));
    }
    if highlight.position.is_some_and(|position| position < 0) {
        return Err(Error::invalid("the position is negative"));
    }
    Ok(())
}
