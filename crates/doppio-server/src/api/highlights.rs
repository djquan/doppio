use axum::Json;
use axum::http::StatusCode;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use uuid::Uuid;

use super::docs::*;
use super::extract::{ApiJson, ApiPath, ApiQuery};
use super::types::*;
use crate::app::AppState;
use crate::error::{Error, Result};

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
async fn list_highlights(_query: ApiQuery<HighlightsQuery>) -> Result<Json<HighlightPage>> {
    Err(Error::not_implemented("listHighlights"))
}

/// Creates a highlight, once. Repeating it returns the stored row and changes nothing.
/// A quote that is not at its anchor is stored unanchored, never refused.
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
    _id: ApiPath<Uuid>,
    _body: ApiJson<CreateHighlightRequest>,
) -> Result<(StatusCode, Json<Highlight>)> {
    Err(Error::not_implemented("putHighlight"))
}

/// Each of note, color and tags has its own last-writer-wins clock.
#[utoipa::path(
    patch, path = "/highlights/{id}", operation_id = "patchHighlight", tag = "highlights",
    security(("cookie" = []), ("bearer" = [])),
    params(("id" = Uuid, Path, description = "The highlight id")),
    request_body = PatchHighlightRequest,
    responses((status = 200, body = Highlight), E400, E401, E403, E404, E413, E500)
)]
async fn patch_highlight(
    _id: ApiPath<Uuid>,
    _body: ApiJson<PatchHighlightRequest>,
) -> Result<Json<Highlight>> {
    Err(Error::not_implemented("patchHighlight"))
}

/// Repeating it succeeds.
#[utoipa::path(
    delete, path = "/highlights/{id}", operation_id = "deleteHighlight", tag = "highlights",
    security(("cookie" = []), ("bearer" = [])),
    params(("id" = Uuid, Path, description = "The highlight id")),
    responses((status = 204, description = "Deleted"), E401, E403, E404, E500)
)]
async fn delete_highlight(_id: ApiPath<Uuid>) -> Result<StatusCode> {
    Err(Error::not_implemented("deleteHighlight"))
}
