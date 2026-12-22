use axum::http::StatusCode;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use super::docs::*;
use crate::app::AppState;
use crate::auth::Auth;
use crate::error::{Error, Result};

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new().routes(routes!(get_image))
}

/// An article image through the proxy. Not implemented yet.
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
async fn get_image(_auth: Auth) -> Result<StatusCode> {
    Err(Error::not_implemented("getImage"))
}
