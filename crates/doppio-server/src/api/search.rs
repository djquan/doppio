use axum::Json;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use super::docs::*;
use super::extract::ApiQuery;
use super::types::*;
use crate::app::AppState;
use crate::error::{Error, Result};

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new().routes(routes!(search))
}

/// Full text over documents and highlights, best match first. Any text is a valid query.
#[utoipa::path(
    get, path = "/search", operation_id = "search", tag = "search",
    security(("cookie" = []), ("bearer" = [])),
    params(SearchQuery),
    responses((status = 200, body = SearchResults), E400, E401, E500)
)]
async fn search(_query: ApiQuery<SearchQuery>) -> Result<Json<SearchResults>> {
    Err(Error::not_implemented("search"))
}
