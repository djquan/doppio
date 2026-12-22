use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::Json;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use super::docs::*;
use super::extract::ApiJson;
use super::types::*;
use crate::app::AppState;
use crate::error::Result;

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(get_status))
        .routes(routes!(setup))
        .routes(routes!(login, logout))
        .routes(routes!(get_me))
        .routes(routes!(change_password))
        .routes(routes!(create_invite))
        .routes(routes!(accept_invite))
}

/// Public. Says whether the first account still has to be made.
#[utoipa::path(
    get, path = "/status", operation_id = "getStatus", tag = "accounts",
    responses((status = 200, body = Status), E500)
)]
async fn get_status() -> Result<Json<Status>> {
    Err(crate::error::Error::not_implemented("getStatus"))
}

/// Makes the first account, which is the admin. Needs the setup token from the server log.
#[utoipa::path(
    post, path = "/setup", operation_id = "setup", tag = "accounts",
    request_body = SetupRequest,
    responses(
        (status = 201, body = User, description = "Created and signed in",
            headers(("Set-Cookie" = String, description = "The session cookie"))),
        E400, E403, E409, E413, E429, E500
    )
)]
async fn setup(_body: ApiJson<SetupRequest>) -> Result<impl IntoResponse> {
    Err::<(StatusCode, Json<User>), _>(crate::error::Error::not_implemented("setup"))
}

/// Signs in. The session lasts 90 days from the last request.
#[utoipa::path(
    post, path = "/session", operation_id = "login", tag = "accounts",
    request_body = LoginRequest,
    responses(
        (status = 200, body = User,
            headers(("Set-Cookie" = String, description = "The session cookie"))),
        E400, E401, E403, E413, E429, E500
    )
)]
async fn login(_body: ApiJson<LoginRequest>) -> Result<impl IntoResponse> {
    Err::<Json<User>, _>(crate::error::Error::not_implemented("login"))
}

/// Ends the session of the cookie, if there is one. Always succeeds.
#[utoipa::path(
    delete, path = "/session", operation_id = "logout", tag = "accounts",
    responses(
        (status = 204, description = "Signed out",
            headers(("Set-Cookie" = String, description = "Clears the session cookie"))),
        E403, E500
    )
)]
async fn logout() -> Result<StatusCode> {
    Err(crate::error::Error::not_implemented("logout"))
}

#[utoipa::path(
    get, path = "/me", operation_id = "getMe", tag = "accounts",
    security(("cookie" = []), ("bearer" = [])),
    responses((status = 200, body = User), E401, E500)
)]
async fn get_me() -> Result<Json<User>> {
    Err(crate::error::Error::not_implemented("getMe"))
}

/// Changes the password and ends every other session. API tokens stay.
#[utoipa::path(
    put, path = "/me/password", operation_id = "changePassword", tag = "accounts",
    security(("cookie" = []), ("bearer" = [])),
    request_body = ChangePasswordRequest,
    responses((status = 204, description = "Changed"), E400, E401, E403, E413, E429, E500)
)]
async fn change_password(_body: ApiJson<ChangePasswordRequest>) -> Result<StatusCode> {
    Err(crate::error::Error::not_implemented("changePassword"))
}

/// Admin only. The code is single use and lasts seven days.
#[utoipa::path(
    post, path = "/invites", operation_id = "createInvite", tag = "accounts",
    security(("cookie" = []), ("bearer" = [])),
    responses((status = 201, body = Invite), E401, E403, E500)
)]
async fn create_invite() -> Result<(StatusCode, Json<Invite>)> {
    Err(crate::error::Error::not_implemented("createInvite"))
}

/// Makes an account from an invite code and signs in.
#[utoipa::path(
    post, path = "/invites/accept", operation_id = "acceptInvite", tag = "accounts",
    request_body = AcceptInviteRequest,
    responses(
        (status = 201, body = User, description = "Created and signed in",
            headers(("Set-Cookie" = String, description = "The session cookie"))),
        E400, E403, E404, E409, E413, E429, E500
    )
)]
async fn accept_invite(_body: ApiJson<AcceptInviteRequest>) -> Result<impl IntoResponse> {
    Err::<(StatusCode, Json<User>), _>(crate::error::Error::not_implemented("acceptInvite"))
}
