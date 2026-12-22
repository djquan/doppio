use axum::Json;
use axum::http::StatusCode;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use uuid::Uuid;

use super::docs::*;
use super::extract::{ApiJson, ApiPath};
use super::types::*;
use crate::app::AppState;
use crate::error::{Error, Result};

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list_tokens, create_token))
        .routes(routes!(delete_token))
}

#[utoipa::path(
    get, path = "/tokens", operation_id = "listTokens", tag = "tokens",
    security(("cookie" = []), ("bearer" = [])),
    responses((status = 200, body = Vec<ApiToken>), E401, E500)
)]
async fn list_tokens() -> Result<Json<Vec<ApiToken>>> {
    Err(Error::not_implemented("listTokens"))
}

/// The secret is in the answer and nowhere else, ever.
#[utoipa::path(
    post, path = "/tokens", operation_id = "createToken", tag = "tokens",
    security(("cookie" = []), ("bearer" = [])),
    request_body = CreateTokenRequest,
    responses((status = 201, body = CreatedToken), E400, E401, E403, E413, E500)
)]
async fn create_token(
    _body: ApiJson<CreateTokenRequest>,
) -> Result<(StatusCode, Json<CreatedToken>)> {
    Err(Error::not_implemented("createToken"))
}

#[utoipa::path(
    delete, path = "/tokens/{id}", operation_id = "deleteToken", tag = "tokens",
    security(("cookie" = []), ("bearer" = [])),
    params(("id" = Uuid, Path, description = "The token id")),
    responses((status = 204, description = "Deleted"), E401, E403, E404, E500)
)]
async fn delete_token(_id: ApiPath<Uuid>) -> Result<StatusCode> {
    Err(Error::not_implemented("deleteToken"))
}
