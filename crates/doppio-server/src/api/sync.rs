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
use crate::error::{Error, Result};
use crate::store;

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new().routes(routes!(get_sync))
}

/// Rows changed since `cursor`, oldest first, with deletions as tombstones.
/// Cursor 0 is a full bootstrap and has no tombstones. Its later pages have none that are older
/// than the bootstrap if they are asked for with `bootstrap_rev`.
#[utoipa::path(
    get, path = "/sync", operation_id = "getSync", tag = "sync",
    security(("cookie" = []), ("bearer" = [])),
    params(SyncQuery),
    responses((status = 200, body = SyncPage), E400, E401, E410, E500)
)]
async fn get_sync(
    State(app): State<AppState>,
    auth: Auth,
    ApiQuery(query): ApiQuery<SyncQuery>,
) -> Result<Json<SyncPage>> {
    let cursor = query.cursor.unwrap_or(0);
    if cursor < 0 {
        return Err(Error::invalid("the cursor is not negative"));
    }
    let limit = validate::limit(query.limit, 200, 500);
    let user = auth.user.id;
    let page = app
        .store
        .read(move |conn| store::sync_page(conn, user, cursor, query.bootstrap_rev, limit))
        .await?;
    Ok(Json(page))
}
