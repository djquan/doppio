use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use uuid::Uuid;

use super::docs::*;
use super::extract::{ApiJson, ApiPath};
use super::types::*;
use crate::app::AppState;
use crate::auth::{Auth, hash_secret, random_secret};
use crate::error::{Error, Result};
use crate::now_ms;
use crate::store;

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
async fn list_tokens(State(app): State<AppState>, auth: Auth) -> Result<Json<Vec<ApiToken>>> {
    let user = auth.user.id;
    let tokens = app
        .store
        .read(move |conn| store::list_tokens(conn, user))
        .await?;
    Ok(Json(tokens))
}

/// The secret is in the answer and nowhere else, ever.
#[utoipa::path(
    post, path = "/tokens", operation_id = "createToken", tag = "tokens",
    security(("cookie" = []), ("bearer" = [])),
    request_body = CreateTokenRequest,
    responses((status = 201, body = CreatedToken), E400, E401, E403, E413, E500)
)]
async fn create_token(
    State(app): State<AppState>,
    auth: Auth,
    ApiJson(request): ApiJson<CreateTokenRequest>,
) -> Result<(StatusCode, Json<CreatedToken>)> {
    let name = request.name.trim().to_owned();
    if name.is_empty() || name.chars().count() > 80 {
        return Err(Error::invalid("the name is 1 to 80 characters"));
    }
    let read_only = request.read_only.unwrap_or(false);
    let secret = random_secret("dpt_")?;
    let hash = hash_secret(&secret);
    let (id, user, now) = (Uuid::now_v7(), auth.user.id, now_ms());
    let token = app
        .store
        .write(move |tx| store::create_token(tx, id, user, &name, read_only, &hash, now))
        .await?;
    Ok((StatusCode::CREATED, Json(CreatedToken { token, secret })))
}

#[utoipa::path(
    delete, path = "/tokens/{id}", operation_id = "deleteToken", tag = "tokens",
    security(("cookie" = []), ("bearer" = [])),
    params(("id" = Uuid, Path, description = "The token id")),
    responses((status = 204, description = "Deleted"), E401, E403, E404, E500)
)]
async fn delete_token(
    State(app): State<AppState>,
    auth: Auth,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<StatusCode> {
    let user = auth.user.id;
    app.store
        .write(move |tx| store::delete_token(tx, user, id))
        .await?;
    Ok(StatusCode::NO_CONTENT)
}
