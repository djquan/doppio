use axum::Json;
use axum::extract::State;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use super::docs::*;
use super::extract::ApiQuery;
use super::types::*;
use super::validate;
use crate::app::AppState;
use crate::auth::Auth;
use crate::error::Result;
use crate::store;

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
async fn search(
    State(app): State<AppState>,
    auth: Auth,
    ApiQuery(query): ApiQuery<SearchQuery>,
) -> Result<Json<SearchResults>> {
    let limit = validate::limit(query.limit, 20, 50);
    let user = auth.user.id;
    let hits = app
        .store
        .read(move |conn| store::search(conn, user, &query.q, query.scope, limit))
        .await?;
    Ok(Json(SearchResults { hits }))
}
