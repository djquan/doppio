use axum::extract::State;
use axum::http::header::{CACHE_CONTROL, CONTENT_SECURITY_POLICY, CONTENT_TYPE};
use axum::http::{HeaderName, HeaderValue};
use axum::response::{IntoResponse, Response};
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use super::docs::*;
use super::extract::ApiPath;
use crate::app::AppState;
use crate::auth::Auth;
use crate::error::{Error, Result};
use crate::files::FileImage;
use crate::store;
use crate::work::ImageError;

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new().routes(routes!(get_image))
}

/// An article image through the proxy, or a picture out of a file that the person has. Only
/// addresses this server signed are served, and only
/// raster images (JPEG, PNG, GIF, WebP, AVIF), whatever the site says they are.
#[utoipa::path(
    get, path = "/images/{signature}/{url}", operation_id = "getImage", tag = "documents",
    security(("cookie" = []), ("bearer" = [])),
    params(
        ("signature" = String, Path, description = "HMAC of the url, made by the server"),
        ("url" = String, Path, description = "The image address, percent-encoded"),
    ),
    responses(
        (status = 200, content_type = "image/*", description = "A raster image"),
        E401, E404, E500, E502
    )
)]
async fn get_image(
    State(app): State<AppState>,
    auth: Auth,
    ApiPath((signature, address)): ApiPath<(String, String)>,
) -> Result<Response> {
    if !app.work.extractor().images().verify(&address, &signature) {
        return Err(Error::not_found());
    }
    let image = match FileImage::at(&address) {
        Some(asked) => {
            let (user, hash) = (auth.user.id, asked.sha256.clone());
            if !app
                .store
                .read(move |conn| store::has_file(conn, user, &hash))
                .await?
            {
                return Err(Error::not_found());
            }
            app.work.file_image(asked).await
        }
        None => app.work.images().get(&address).await,
    }
    .map_err(|err| match err {
        ImageError::Unavailable => Error::not_found(),
        ImageError::Upstream => Error::upstream("The site that has this image did not answer."),
    })?;
    Ok((
        [
            (CONTENT_TYPE, HeaderValue::from_static(image.content_type)),
            (
                HeaderName::from_static("x-content-type-options"),
                HeaderValue::from_static("nosniff"),
            ),
            (
                CONTENT_SECURITY_POLICY,
                HeaderValue::from_static("default-src 'none'; sandbox"),
            ),
            (
                CACHE_CONTROL,
                HeaderValue::from_static("private, max-age=31536000, immutable"),
            ),
        ],
        image.bytes.clone(),
    )
        .into_response())
}
