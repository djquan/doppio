use axum::Json;
use axum::extract::DefaultBodyLimit;
use axum::http::StatusCode;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::router::UtoipaMethodRouterExt;
use utoipa_axum::routes;
use uuid::Uuid;

use super::docs::*;
use super::extract::{ApiJson, ApiPath, ApiQuery};
use super::types::*;
use crate::app::AppState;
use crate::error::{Error, Result};

pub const SAVE_BODY_LIMIT: usize = 20 * 1024 * 1024;

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list_documents))
        .routes(routes!(mark_seen))
        .routes(routes!(save_document).layer(DefaultBodyLimit::max(SAVE_BODY_LIMIT)))
        .routes(routes!(get_document, patch_document, delete_document))
        .routes(routes!(get_document_content))
        .routes(routes!(refetch_document))
}

/// Newest first by `sort_at`.
#[utoipa::path(
    get, path = "/documents", operation_id = "listDocuments", tag = "documents",
    security(("cookie" = []), ("bearer" = [])),
    params(DocumentsQuery),
    responses((status = 200, body = DocumentPage), E400, E401, E500)
)]
async fn list_documents(_query: ApiQuery<DocumentsQuery>) -> Result<Json<DocumentPage>> {
    Err(Error::not_implemented("listDocuments"))
}

/// Saves a URL. Saving one that is already saved returns the existing document, with its own id.
/// Not implemented yet.
#[utoipa::path(
    put, path = "/documents/{id}", operation_id = "saveDocument", tag = "documents",
    security(("cookie" = []), ("bearer" = [])),
    params(("id" = Uuid, Path, description = "A UUIDv7 made by the client")),
    request_body = SaveDocumentRequest,
    responses(
        (status = 201, body = Document, description = "Saved"),
        (status = 200, body = Document, description = "Already saved. The id may differ from the one asked for."),
        E400, E401, E403, E413, E500
    )
)]
async fn save_document(
    _id: ApiPath<Uuid>,
    _body: ApiJson<SaveDocumentRequest>,
) -> Result<(StatusCode, Json<Document>)> {
    Err(Error::not_implemented("saveDocument"))
}

#[utoipa::path(
    get, path = "/documents/{id}", operation_id = "getDocument", tag = "documents",
    security(("cookie" = []), ("bearer" = [])),
    params(("id" = Uuid, Path, description = "The document id")),
    responses((status = 200, body = Document), E401, E404, E500)
)]
async fn get_document(_id: ApiPath<Uuid>) -> Result<Json<Document>> {
    Err(Error::not_implemented("getDocument"))
}

/// Each field has its own last-writer-wins clock: a field changed after `at` keeps its value.
#[utoipa::path(
    patch, path = "/documents/{id}", operation_id = "patchDocument", tag = "documents",
    security(("cookie" = []), ("bearer" = [])),
    params(("id" = Uuid, Path, description = "The document id")),
    request_body = PatchDocumentRequest,
    responses((status = 200, body = Document), E400, E401, E403, E404, E413, E500)
)]
async fn patch_document(
    _id: ApiPath<Uuid>,
    _body: ApiJson<PatchDocumentRequest>,
) -> Result<Json<Document>> {
    Err(Error::not_implemented("patchDocument"))
}

/// Deletes the document and its highlights, which each become a tombstone. Repeating it succeeds.
#[utoipa::path(
    delete, path = "/documents/{id}", operation_id = "deleteDocument", tag = "documents",
    security(("cookie" = []), ("bearer" = [])),
    params(("id" = Uuid, Path, description = "The document id")),
    responses((status = 204, description = "Deleted"), E401, E403, E404, E500)
)]
async fn delete_document(_id: ApiPath<Uuid>) -> Result<StatusCode> {
    Err(Error::not_implemented("deleteDocument"))
}

/// Sanitized HTML. The `ETag` is the content id, and `If-None-Match` gets a 304.
#[utoipa::path(
    get, path = "/documents/{id}/content", operation_id = "getDocumentContent", tag = "documents",
    security(("cookie" = []), ("bearer" = [])),
    params(("id" = Uuid, Path, description = "The document id")),
    responses(
        (status = 200, body = DocumentContent,
            headers(("ETag" = String, description = "The content id, quoted"))),
        (status = 304, description = "The client's copy is current"),
        E401, E404, E500
    )
)]
async fn get_document_content(_id: ApiPath<Uuid>) -> Result<Json<DocumentContent>> {
    Err(Error::not_implemented("getDocumentContent"))
}

/// Tries extraction again. Not implemented yet.
#[utoipa::path(
    post, path = "/documents/{id}/refetch", operation_id = "refetchDocument", tag = "documents",
    security(("cookie" = []), ("bearer" = [])),
    params(("id" = Uuid, Path, description = "The document id")),
    responses((status = 202, body = Document, description = "Queued"), E401, E403, E404, E500)
)]
async fn refetch_document(_id: ApiPath<Uuid>) -> Result<(StatusCode, Json<Document>)> {
    Err(Error::not_implemented("refetchDocument"))
}

/// Marks documents seen. Ids that are not the caller's are ignored, whoever owns them.
#[utoipa::path(
    post, path = "/documents/seen", operation_id = "markDocumentsSeen", tag = "documents",
    security(("cookie" = []), ("bearer" = [])),
    request_body = MarkSeenRequest,
    responses((status = 204, description = "Marked"), E400, E401, E403, E413, E500)
)]
async fn mark_seen(_body: ApiJson<MarkSeenRequest>) -> Result<StatusCode> {
    Err(Error::not_implemented("markDocumentsSeen"))
}
