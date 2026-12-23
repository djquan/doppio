use axum::Json;
use axum::body::Body;
use axum::extract::{Request, State};
use axum::http::header::{
    CACHE_CONTROL, CONTENT_DISPOSITION, CONTENT_LENGTH, CONTENT_SECURITY_POLICY, CONTENT_TYPE,
    ETAG, IF_NONE_MATCH,
};
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use futures_util::StreamExt;
use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use tower_http::services::ServeFile;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use uuid::Uuid;

use super::docs::*;
use super::documents::etag_matches;
use super::extract::{ApiPath, ApiQuery};
use super::types::*;
use super::validate;
use crate::app::AppState;
use crate::auth::Auth;
use crate::error::{Error, Result};
use crate::extract::FileProblem;
use crate::files::{Arrived, FileImage};
use crate::store;
use crate::work::FileFailure;

pub const FILE_LIMIT: u64 = 100 * 1024 * 1024;
/// How wide a page is drawn. It is sharp on a phone and at the width of a laptop's text column.
const PAGE_PIXELS: u16 = 1600;

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(save_file, get_file))
        .routes(routes!(get_document_pages))
}

/// Saves a PDF or an EPUB, at most 100 MB. The body is the file itself. It is read before the
/// answer comes, which can take a minute for a very long book. Sending a file that is already
/// saved returns the existing document, with its own id.
#[utoipa::path(
    put, path = "/documents/{id}/file", operation_id = "saveFile", tag = "documents",
    security(("cookie" = []), ("bearer" = [])),
    params(("id" = Uuid, Path, description = "A UUIDv7 made by the client"), SaveFileQuery),
    request_body(content = String, content_type = "application/octet-stream", description = "The file"),
    responses(
        (status = 201, body = Document, description = "Saved"),
        (status = 200, body = Document, description = "Already saved. The id may differ from the one asked for."),
        E400, E401, E403, E404, E413, E500
    )
)]
async fn save_file(
    State(app): State<AppState>,
    auth: Auth,
    ApiPath(id): ApiPath<Uuid>,
    ApiQuery(query): ApiQuery<SaveFileQuery>,
    request: Request,
) -> Result<(StatusCode, Json<Document>)> {
    validate::client_id(id)?;
    let user = auth.user.id;
    let location = query.location.unwrap_or(Location::Inbox);
    if location == Location::Feed {
        return Err(Error::invalid(
            "a saved file goes to inbox, later or archive",
        ));
    }
    let name = query.name.as_deref().and_then(file_name);
    let at = validate::clamp_at(query.at);
    let promised = request
        .headers()
        .get(CONTENT_LENGTH)
        .and_then(|value| value.to_str().ok()?.parse::<u64>().ok());
    if promised.is_some_and(|size| size > FILE_LIMIT) {
        return Err(too_large());
    }

    let foreign = app
        .store
        .read(move |conn| store::document_is_foreign(conn, user, id))
        .await?;
    if foreign {
        return Err(Error::not_found());
    }

    let arrived = receive(&app, request.into_body()).await?;
    let sha256 = arrived.file.sha256.clone();
    let known = app
        .store
        .read(move |conn| store::document_for_file(conn, user, id, &sha256))
        .await?;
    let now = app.work.clock().now();
    if let Some(known) = known {
        let kept = app.work.files().keep(arrived).await?;
        let document = app
            .store
            .write(move |tx| {
                store::reuse_document(tx, user, known, location, at, &kept.sha256, now)
            })
            .await?;
        app.work.wake();
        return Ok((StatusCode::OK, Json(document)));
    }
    let file = app
        .work
        .read_file(arrived.path().to_owned(), arrived.file.clone(), name)
        .await
        .map_err(|failure| match failure {
            FileFailure::Problem(FileProblem::Protected) => {
                Error::invalid("This file is protected with a password or a copy lock.")
            }
            FileFailure::Problem(FileProblem::TooLarge) => {
                Error::invalid("This book is larger than Doppio reads.")
            }
            FileFailure::Problem(FileProblem::Unreadable) => {
                Error::invalid("Doppio cannot read this file. It may be damaged.")
            }
            FileFailure::NoAnswer => Error::invalid("Reading this file took too long."),
        })?;
    app.work.files().keep(arrived).await?;
    let input = store::FileInput {
        id,
        user,
        location,
        at,
        file,
    };
    let (document, created) = app
        .store
        .write(move |tx| store::save_file(tx, input, now))
        .await?;
    let status = if created {
        StatusCode::CREATED
    } else {
        StatusCode::OK
    };
    Ok((status, Json(document)))
}

async fn receive(app: &AppState, body: Body) -> Result<Arrived> {
    let not_a_file = || Error::invalid("Doppio reads PDF and EPUB files. This is neither.");
    let mut incoming = app.work.files().incoming().await?;
    let mut chunks = body.into_data_stream();
    while let Some(chunk) = chunks.next().await {
        let chunk = chunk.map_err(|_| Error::invalid("the file did not arrive whole"))?;
        incoming.write(&chunk).await?;
        if incoming.size() > FILE_LIMIT {
            return Err(too_large());
        }
        if incoming.is_readable_kind() == Some(false) {
            return Err(not_a_file());
        }
    }
    incoming.finish().await?.ok_or_else(not_a_file)
}

fn too_large() -> Error {
    Error::too_large_with("The file is larger than 100 MB.")
}

/// The last part of a path, without what does not belong in a name.
fn file_name(given: &str) -> Option<String> {
    let last = given.rsplit(['/', '\\']).next().unwrap_or_default();
    let name: String = last
        .chars()
        .filter(|c| !c.is_control())
        .take(200)
        .collect::<String>()
        .trim()
        .to_owned();
    (!name.is_empty()).then_some(name)
}

/// The PDF or EPUB as it was saved. Only documents that were read from one have it.
#[utoipa::path(
    get, path = "/documents/{id}/file", operation_id = "getFile", tag = "documents",
    security(("cookie" = []), ("bearer" = [])),
    params(("id" = Uuid, Path, description = "The document id")),
    responses(
        (status = 200, content_type = "application/octet-stream", description = "The file"),
        E401, E404, E500
    )
)]
async fn get_file(
    State(app): State<AppState>,
    auth: Auth,
    ApiPath(id): ApiPath<Uuid>,
    request: Request,
) -> Result<Response> {
    let user = auth.user.id;
    let (file, name) = app
        .store
        .read(move |conn| {
            let document = store::get_document(conn, user, id)?.ok_or_else(Error::not_found)?;
            let (file, name) = store::file_of(conn, id)?.ok_or_else(Error::not_found)?;
            let name =
                name.unwrap_or_else(|| format!("{}.{}", document.title, file.kind.extension()));
            Ok((file, name))
        })
        .await?;
    let served = ServeFile::new(app.work.files().path(&file.sha256))
        .try_call(request)
        .await
        .map_err(|err| Error::internal(format!("a stored file could not be read: {err}")))?;
    if served.status() == StatusCode::NOT_FOUND {
        return Err(Error::internal("a stored file is missing"));
    }
    let mut response = served.map(Body::new);
    let disposition = format!(
        "attachment; filename*=UTF-8''{}",
        utf8_percent_encode(&name, NON_ALPHANUMERIC)
    );
    let headers = response.headers_mut();
    headers.insert(
        CONTENT_TYPE,
        HeaderValue::from_static(file.kind.content_type()),
    );
    headers.insert(
        CONTENT_DISPOSITION,
        HeaderValue::from_str(&disposition).map_err(|_| Error::internal("bad file name"))?,
    );
    headers.insert(
        CONTENT_SECURITY_POLICY,
        HeaderValue::from_static("default-src 'none'; sandbox"),
    );
    headers.insert(CACHE_CONTROL, HeaderValue::from_static("private, no-cache"));
    Ok(response)
}

/// The pages of a PDF as they were printed, and where each line of the text is on them. The
/// `ETag` is the content id, and `If-None-Match` gets a 304.
#[utoipa::path(
    get, path = "/documents/{id}/pages", operation_id = "getDocumentPages", tag = "documents",
    security(("cookie" = []), ("bearer" = [])),
    params(("id" = Uuid, Path, description = "The document id")),
    responses(
        (status = 200, body = DocumentPages,
            headers(("ETag" = String, description = "The content id, quoted"))),
        (status = 304, description = "The client's copy is current"),
        (status = 404, body = ErrorBody, description = "No such document, or it has no pages"),
        E401, E500
    )
)]
async fn get_document_pages(
    State(app): State<AppState>,
    auth: Auth,
    ApiPath(id): ApiPath<Uuid>,
    headers: HeaderMap,
) -> Result<Response> {
    let user = auth.user.id;
    let (file, content_id, pages) = app
        .store
        .read(move |conn| {
            let content_id =
                store::document_content_id(conn, user, id)?.ok_or_else(Error::not_found)?;
            let (file, _) = store::file_of(conn, id)?.ok_or_else(Error::not_found)?;
            let current = headers
                .get(IF_NONE_MATCH)
                .is_some_and(|given| etag_matches(given, content_id));
            let pages = if current {
                None
            } else {
                Some(store::page_layouts(conn, content_id)?.ok_or_else(Error::not_found)?)
            };
            Ok((file, content_id, pages))
        })
        .await?;
    let headers = [
        (
            ETAG,
            HeaderValue::from_str(&format!("\"{content_id}\""))
                .map_err(|_| Error::internal("bad etag"))?,
        ),
        (CACHE_CONTROL, HeaderValue::from_static("private, no-cache")),
    ];
    let Some(pages) = pages else {
        return Ok((StatusCode::NOT_MODIFIED, headers).into_response());
    };
    let images = app.work.extractor().images();
    let pages = pages
        .into_iter()
        .enumerate()
        .map(|(index, page)| FilePage {
            width: page.width,
            height: page.height,
            image_url: images
                .path(&FileImage::page(&file.sha256, index + 1, PAGE_PIXELS).address()),
            lines: page
                .lines
                .into_iter()
                .map(|line| PageLine {
                    start: line.start,
                    end: line.end,
                    x: line.x,
                    y: line.y,
                    width: line.width,
                    height: line.height,
                })
                .collect(),
        })
        .collect();
    let body = DocumentPages {
        document_id: id,
        content_id,
        pages,
    };
    Ok((headers, Json(body)).into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_name_has_no_path_and_no_control_characters() {
        assert_eq!(
            file_name("C:\\Books\\a\r\nb.pdf").as_deref(),
            Some("ab.pdf")
        );
        assert_eq!(file_name("/tmp/x.epub").as_deref(), Some("x.epub"));
        assert_eq!(file_name("  "), None);
        assert_eq!(
            file_name(&"\u{e9}".repeat(500)).map(|n| n.chars().count()),
            Some(200)
        );
    }
}
