use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use uuid::Uuid;

use super::docs::*;
use super::extract::{ApiJson, ApiPath, ApiQuery};
use super::types::*;
use super::validate;
use crate::app::AppState;
use crate::auth::Auth;
use crate::error::{Error, Result};
use crate::store::{self, HighlightChange, HighlightFilter, NewHighlight};

/// One edit of a note is bounded, but merging adds edits up. A device that makes a highlight again
/// sends the whole note it has.
const MAX_WHOLE_NOTE_CHARS: usize = 10 * validate::MAX_NOTE_CHARS;

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list_highlights))
        .routes(routes!(put_highlight, patch_highlight, delete_highlight))
}

/// Newest first by `highlighted_at`.
#[utoipa::path(
    get, path = "/highlights", operation_id = "listHighlights", tag = "highlights",
    security(("cookie" = []), ("bearer" = [])),
    params(HighlightsQuery),
    responses((status = 200, body = HighlightPage), E400, E401, E500)
)]
async fn list_highlights(
    State(app): State<AppState>,
    auth: Auth,
    ApiQuery(query): ApiQuery<HighlightsQuery>,
) -> Result<Json<HighlightPage>> {
    let limit = validate::limit(query.limit, 50, 200);
    let filter = HighlightFilter {
        document_id: query.document_id,
        tag: query.tag,
        before: query
            .before
            .as_deref()
            .map(validate::decode_cursor)
            .transpose()?,
    };
    let user = auth.user.id;
    let page = app
        .store
        .read(move |conn| store::list_highlights(conn, user, &filter, limit))
        .await?;
    Ok(Json(HighlightPage {
        highlights: page.items,
        next: page.next.as_ref().map(validate::encode_cursor),
    }))
}

/// Creates a highlight, once. Repeating it returns the stored row and changes nothing.
/// A quote that is not at its anchor is stored unanchored, never refused. Only in a book from Kindle can
/// it be empty, because a note there can stand alone.
#[utoipa::path(
    put, path = "/highlights/{id}", operation_id = "putHighlight", tag = "highlights",
    security(("cookie" = []), ("bearer" = [])),
    params(("id" = Uuid, Path, description = "A UUIDv7 made by the client")),
    request_body = CreateHighlightRequest,
    responses(
        (status = 201, body = Highlight, description = "Created"),
        (status = 200, body = Highlight, description = "Already there"),
        E400, E401, E403, E404, E413, E500
    )
)]
async fn put_highlight(
    State(app): State<AppState>,
    auth: Auth,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(request): ApiJson<CreateHighlightRequest>,
) -> Result<(StatusCode, Json<Highlight>)> {
    validate::client_id(id)?;
    validate::text_at_most("the quote", &request.quote, validate::MAX_QUOTE_CHARS)?;
    let note = request.note.unwrap_or_default();
    validate::text_at_most("the note", &note, MAX_WHOLE_NOTE_CHARS)?;
    let new = NewHighlight {
        id,
        document_id: request.document_id,
        source: HighlightSource::Doppio,
        external_id: None,
        quote: request.quote,
        anchor: request.anchor,
        position: None,
        note,
        color: request.color.unwrap_or(HighlightColor::Yellow),
        tags: validate::tags(request.tags.unwrap_or_default())?,
        at: validate::clamp_at(request.at),
    };
    let (user, now) = (auth.user.id, app.work.clock().now());
    let (highlight, created) = app
        .store
        .write(move |tx| store::put_highlight(tx, user, new, now))
        .await?;
    app.work.wake();
    let status = if created {
        StatusCode::CREATED
    } else {
        StatusCode::OK
    };
    Ok((status, Json(highlight)))
}

/// Each field has its own clock. Use `note_was` to keep concurrent notes and `tag_edit` to
/// merge tag additions and removals. `reviewed_at` only moves forward.
#[utoipa::path(
    patch, path = "/highlights/{id}", operation_id = "patchHighlight", tag = "highlights",
    security(("cookie" = []), ("bearer" = [])),
    params(("id" = Uuid, Path, description = "The highlight id")),
    request_body = PatchHighlightRequest,
    responses((status = 200, body = Highlight), E400, E401, E403, E404, E413, E500)
)]
async fn patch_highlight(
    State(app): State<AppState>,
    auth: Auth,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(request): ApiJson<PatchHighlightRequest>,
) -> Result<Json<Highlight>> {
    if let Some(note) = &request.note {
        validate::text_at_most("the note", note, validate::MAX_NOTE_CHARS)?;
    }
    if let Some(days) = request.review_interval_days
        && (request.reviewed_at.is_none() || !(1..=365).contains(&days))
    {
        return Err(Error::invalid(
            "A review interval needs a review time and must be between 1 and 365 days.",
        ));
    }
    let change = HighlightChange {
        note: request.note,
        note_was: request.note_was,
        color: request.color,
        tags: store::TagChange::from_request(request.tags, request.tag_edit)?,
        reviewed_at: request.reviewed_at,
        review_interval_days: request.review_interval_days,
        at: store::EditTime::client(request.at),
    };
    let user = auth.user.id;
    let highlight = app
        .store
        .write(move |tx| store::change_highlight(tx, user, id, change))
        .await?;
    Ok(Json(highlight))
}

/// Repeating it succeeds.
#[utoipa::path(
    delete, path = "/highlights/{id}", operation_id = "deleteHighlight", tag = "highlights",
    security(("cookie" = []), ("bearer" = [])),
    params(("id" = Uuid, Path, description = "The highlight id")),
    responses((status = 204, description = "Deleted"), E401, E403, E404, E500)
)]
async fn delete_highlight(
    State(app): State<AppState>,
    auth: Auth,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<StatusCode> {
    let (user, now) = (auth.user.id, crate::now_ms());
    app.store
        .write(move |tx| store::delete_highlight(tx, user, id, now))
        .await?;
    Ok(StatusCode::NO_CONTENT)
}
