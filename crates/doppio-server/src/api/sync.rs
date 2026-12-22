use axum::Json;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use super::docs::*;
use super::extract::ApiQuery;
use super::types::*;
use crate::app::AppState;
use crate::error::{Error, Result};

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new().routes(routes!(get_sync))
}

/// Rows changed since `cursor`, oldest first, with deletions as tombstones.
/// Cursor 0 is a full bootstrap and has no tombstones.
#[utoipa::path(
    get, path = "/sync", operation_id = "getSync", tag = "sync",
    security(("cookie" = []), ("bearer" = [])),
    params(SyncQuery),
    responses((status = 200, body = SyncPage), E400, E401, E410, E500)
)]
async fn get_sync(_query: ApiQuery<SyncQuery>) -> Result<Json<SyncPage>> {
    Err(Error::not_implemented("getSync"))
}
