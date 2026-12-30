use axum::Json;
use axum::extract::{DefaultBodyLimit, State};
use axum::http::header::{CACHE_CONTROL, ETAG, IF_NONE_MATCH};
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::router::UtoipaMethodRouterExt;
use utoipa_axum::routes;
use uuid::Uuid;

use super::docs::*;
use super::extract::{ApiJson, ApiPath, ApiQuery};
use super::types::*;
use super::validate;
use crate::app::AppState;
use crate::auth::Auth;
use crate::error::{Error, Result};
use crate::extract::PageAnswer;
use crate::fetch::page_url;
use crate::store::{self, DocumentChange, DocumentEdit, DocumentFilter};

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
async fn list_documents(
    State(app): State<AppState>,
    auth: Auth,
    ApiQuery(query): ApiQuery<DocumentsQuery>,
) -> Result<Json<DocumentPage>> {
    let limit = validate::limit(query.limit, 50, 200);
    let filter = DocumentFilter {
        location: query.location,
        subscription_id: query.subscription_id,
        source: query.source,
        tag: query.tag,
        seen: query.seen,
        before: query
            .before
            .as_deref()
            .map(validate::decode_cursor)
            .transpose()?,
    };
    let user = auth.user.id;
    let page = app
        .store
        .read(move |conn| store::list_documents(conn, user, &filter, limit))
        .await?;
    Ok(Json(DocumentPage {
        documents: page.items,
        next: page.next.as_ref().map(validate::encode_cursor),
    }))
}

/// Saves a URL. With `html` the page is read at once and nothing is fetched. Without it the
/// document is `pending` until the page is fetched, and the answer does not wait for that.
/// Saving a URL that is already saved returns the existing document, with its own id. If that
/// one is still a feed item, it moves to the requested location.
#[utoipa::path(
    put, path = "/documents/{id}", operation_id = "saveDocument", tag = "documents",
    security(("cookie" = []), ("bearer" = [])),
    params(("id" = Uuid, Path, description = "A UUIDv7 made by the client")),
    request_body = SaveDocumentRequest,
    responses(
        (status = 201, body = Document, description = "Saved"),
        (status = 200, body = Document, description = "Already saved. The id may differ from the one asked for."),
        E400, E401, E403, E404, E409, E413, E500
    )
)]
async fn save_document(
    State(app): State<AppState>,
    auth: Auth,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(request): ApiJson<SaveDocumentRequest>,
) -> Result<(StatusCode, Json<Document>)> {
    validate::client_id(id)?;
    let (document, created) = save(&app, auth.user.id, id, request, Vec::new()).await?;
    let status = if created {
        StatusCode::CREATED
    } else {
        StatusCode::OK
    };
    Ok((status, Json(document)))
}

/// Saves a page for `user`. The boolean says whether it is new to them. `add_tags` join the tags it
/// has, where those of the request take their place.
pub(crate) async fn save(
    app: &AppState,
    user: Uuid,
    id: Uuid,
    request: SaveDocumentRequest,
    add_tags: Vec<String>,
) -> Result<(Document, bool)> {
    let url = page_url(&request.url).ok_or_else(|| {
        Error::invalid(
            "the address must be a web address (http or https) without a username or password",
        )
    })?;
    let location = request.location.unwrap_or(Location::Inbox);
    if location == Location::Feed {
        return Err(Error::invalid(
            "a saved page goes to inbox, later or archive",
        ));
    }
    let title = request.title.map(|title| title.trim().to_owned());
    if let Some(title) = &title {
        validate::text_at_most("the title", title, 500)?;
    }
    let tags = validate::tags(request.tags.unwrap_or_default())?;
    let address = url.to_string();

    let replace = request.replace.unwrap_or(false);
    let known = {
        let address = address.clone();
        app.store
            .read(move |conn| {
                if store::document_is_foreign(conn, user, id)? {
                    return Err(Error::not_found());
                }
                store::saved_state(conn, user, id, &address)
            })
            .await?
    };
    let body = match request.html {
        Some(html) if !html.trim().is_empty() => {
            let extractor = app.work.extractor();
            let page = match extractor.page(&html, url.clone()).await {
                PageAnswer::Article(page) => Some(page),
                PageAnswer::NoArticle | PageAnswer::NoAnswer => {
                    extractor.fragment(&html, Some(url.clone())).await
                }
            };
            let page = page.filter(|page| !page.text.trim().is_empty());
            if page.is_none() && (replace || known != Some(ContentState::Ready)) {
                return Err(Error::invalid("the page has no readable text"));
            }
            page
        }
        _ => None,
    };
    let queued = body.is_none();
    let input = store::SaveInput {
        id,
        user,
        url: address,
        title: title.filter(|title| !title.is_empty()),
        location,
        tags,
        at: validate::clamp_at(request.at),
        body,
        replace,
    };
    let now = app.work.clock().now();
    let (document, created) = app
        .store
        .write(move |tx| {
            let (document, created) = store::save_document(tx, input, now)?;
            if add_tags.is_empty() {
                return Ok((document, created));
            }
            let edit = DocumentEdit {
                add_tags,
                ..DocumentEdit::default()
            };
            let document = store::edit_document(tx, user, document.id, &edit, now)?;
            Ok((document, created))
        })
        .await?;
    if created && queued {
        app.work.wake();
    }
    Ok((document, created))
}

#[utoipa::path(
    get, path = "/documents/{id}", operation_id = "getDocument", tag = "documents",
    security(("cookie" = []), ("bearer" = [])),
    params(("id" = Uuid, Path, description = "The document id")),
    responses((status = 200, body = Document), E401, E404, E500)
)]
async fn get_document(
    State(app): State<AppState>,
    auth: Auth,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<Json<Document>> {
    let user = auth.user.id;
    let document = app
        .store
        .read(move |conn| store::get_document(conn, user, id))
        .await?;
    document.map(Json).ok_or_else(Error::not_found)
}

/// Each field has its own clock. With `tag_edit`, merge tag additions and removals regardless of `at`.
#[utoipa::path(
    patch, path = "/documents/{id}", operation_id = "patchDocument", tag = "documents",
    security(("cookie" = []), ("bearer" = [])),
    params(("id" = Uuid, Path, description = "The document id")),
    request_body = PatchDocumentRequest,
    responses((status = 200, body = Document), E400, E401, E403, E404, E413, E500)
)]
async fn patch_document(
    State(app): State<AppState>,
    auth: Auth,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(request): ApiJson<PatchDocumentRequest>,
) -> Result<Json<Document>> {
    if request.progress.is_some_and(|p| !(0.0..=1.0).contains(&p)) {
        return Err(Error::invalid("progress is from 0 to 1"));
    }
    if let Some(position) = request.reading_position
        && (request.progress.is_none() || position.offset < 0 || position.content_id <= 0)
    {
        return Err(Error::invalid(
            "a reading position needs progress, a content id and a nonnegative offset",
        ));
    }
    let change = DocumentChange {
        location: request.location,
        seen: request.seen,
        progress: request.progress,
        reading_position: request.reading_position,
        tags: store::TagChange::from_request(request.tags, request.tag_edit)?,
        at: store::EditTime::client(request.at),
    };
    let user = auth.user.id;
    let document = app
        .store
        .write(move |tx| store::change_document(tx, user, id, change))
        .await?;
    Ok(Json(document))
}

/// Deletes the document and its highlights, which each become a tombstone. Repeating it succeeds.
#[utoipa::path(
    delete, path = "/documents/{id}", operation_id = "deleteDocument", tag = "documents",
    security(("cookie" = []), ("bearer" = [])),
    params(("id" = Uuid, Path, description = "The document id")),
    responses((status = 204, description = "Deleted"), E401, E403, E404, E500)
)]
async fn delete_document(
    State(app): State<AppState>,
    auth: Auth,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<StatusCode> {
    let (user, now) = (auth.user.id, crate::now_ms());
    app.store
        .write(move |tx| store::delete_document(tx, user, id, now))
        .await?;
    Ok(StatusCode::NO_CONTENT)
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
async fn get_document_content(
    State(app): State<AppState>,
    auth: Auth,
    ApiPath(id): ApiPath<Uuid>,
    headers: HeaderMap,
) -> Result<Response> {
    let user = auth.user.id;
    let revalidating = headers.get(IF_NONE_MATCH).cloned();
    let found = app
        .store
        .read(move |conn| {
            let Some(content_id) = store::document_content_id(conn, user, id)? else {
                return Ok(None);
            };
            if revalidating
                .as_ref()
                .is_some_and(|given| etag_matches(given, content_id))
            {
                return Ok(Some((content_id, None)));
            }
            Ok(Some((content_id, store::content_html(conn, content_id)?)))
        })
        .await?;
    let (content_id, html) = found.ok_or_else(Error::not_found)?;
    let etag = HeaderValue::from_str(&format!("\"{content_id}\""))
        .map_err(|_| Error::internal("bad etag"))?;
    let revalidate = HeaderValue::from_static("private, no-cache");
    let Some(html) = html else {
        return Ok((
            StatusCode::NOT_MODIFIED,
            [(ETAG, etag), (CACHE_CONTROL, revalidate)],
        )
            .into_response());
    };
    let body = DocumentContent {
        document_id: id,
        content_id,
        html,
    };
    Ok(([(ETAG, etag), (CACHE_CONTROL, revalidate)], Json(body)).into_response())
}

pub(super) fn etag_matches(header: &HeaderValue, content_id: i64) -> bool {
    let ours = content_id.to_string();
    header.to_str().is_ok_and(|value| {
        value.split(',').any(|tag| {
            let tag = tag.trim().trim_start_matches("W/").trim_matches('"');
            tag == ours || tag == "*"
        })
    })
}

/// Fetches the page again and extracts it. The body stays readable meanwhile, and a document
/// with highlights keeps the body they are anchored to.
#[utoipa::path(
    post, path = "/documents/{id}/refetch", operation_id = "refetchDocument", tag = "documents",
    security(("cookie" = []), ("bearer" = [])),
    params(("id" = Uuid, Path, description = "The document id")),
    responses((status = 202, body = Document, description = "Queued"), E400, E401, E403, E404, E500)
)]
async fn refetch_document(
    State(app): State<AppState>,
    auth: Auth,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<(StatusCode, Json<Document>)> {
    let (user, now) = (auth.user.id, app.work.clock().now());
    let document = app
        .store
        .write(move |tx| store::request_refetch(tx, user, id, now))
        .await?;
    app.work.wake();
    Ok((StatusCode::ACCEPTED, Json(document)))
}

/// Marks documents seen or unseen. Ids that are not the caller's are ignored, whoever owns them.
#[utoipa::path(
    post, path = "/documents/seen", operation_id = "markDocumentsSeen", tag = "documents",
    security(("cookie" = []), ("bearer" = [])),
    request_body = MarkSeenRequest,
    responses((status = 204, description = "Marked"), E400, E401, E403, E413, E500)
)]
async fn mark_seen(
    State(app): State<AppState>,
    auth: Auth,
    ApiJson(request): ApiJson<MarkSeenRequest>,
) -> Result<StatusCode> {
    if request.ids.len() > 1000 {
        return Err(Error::invalid("at most 1000 ids"));
    }
    let (user, at) = (auth.user.id, store::EditTime::client(request.at));
    let seen = request.seen.unwrap_or(true);
    app.store
        .write(move |tx| store::mark_seen(tx, user, &request.ids, seen, at))
        .await?;
    Ok(StatusCode::NO_CONTENT)
}
