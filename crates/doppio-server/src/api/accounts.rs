use std::net::SocketAddr;

use axum::Json;
use axum::extract::{ConnectInfo, State};
use axum::http::header::SET_COOKIE;
use axum::http::{HeaderMap, StatusCode};
use axum::response::IntoResponse;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use uuid::Uuid;

use super::docs::*;
use super::extract::ApiJson;
use super::types::*;
use crate::app::AppState;
use crate::auth::{
    AdminAuth, Auth, Credential, INVITE_LIFETIME_MS, SESSION_LIFETIME_MS, check_password,
    check_username, hash_secret, is_https, random_secret, refuse_cross_site, session_cookie,
    session_cookie_header,
};
use crate::error::{Error, Result};
use crate::now_ms;
use crate::store;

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
async fn get_status(State(app): State<AppState>) -> Result<Json<Status>> {
    let setup_required = app
        .store
        .read(|conn| Ok(store::user_count(conn)? == 0))
        .await?;
    Ok(Json(Status {
        version: option_env!("DOPPIO_REVISION")
            .unwrap_or(env!("CARGO_PKG_VERSION"))
            .to_owned(),
        setup_required,
    }))
}

/// Makes a session for `user_id` and the cookie that carries it.
async fn start_session(
    app: &AppState,
    headers: &HeaderMap,
    user_id: Uuid,
) -> Result<[(axum::http::HeaderName, axum::http::HeaderValue); 1]> {
    let secret = random_secret("dps_")?;
    let hash = hash_secret(&secret);
    let now = now_ms();
    app.store
        .write(move |tx| store::create_session(tx, &hash, user_id, now, now + SESSION_LIFETIME_MS))
        .await?;
    let cookie = session_cookie_header(Some(&secret), is_https(headers))?;
    Ok([(SET_COOKIE, cookie)])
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
async fn setup(
    State(app): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    ApiJson(request): ApiJson<SetupRequest>,
) -> Result<impl IntoResponse> {
    refuse_cross_site(&headers)?;
    let key = format!("invite:{}", peer.ip());
    let username = check_username(&request.username)?;
    check_password(&request.password)?;
    app.invites_by_address.attempt(&key)?;
    if !app.setup_token_matches(&request.setup_token) {
        return Err(Error::forbidden("that is not the setup token"));
    }
    app.invites_by_address.forgive(&key);
    let hash = app.hasher.hash(request.password).await?;
    let user_id = Uuid::now_v7();
    let name = username.clone();
    let now = now_ms();
    app.store
        .write(move |tx| store::create_user(tx, user_id, &name, &hash, true, true, now))
        .await?;
    app.retire_setup_token();
    let cookie = start_session(&app, &headers, user_id).await?;
    let user = User {
        id: user_id,
        username,
        is_admin: true,
        token_read_only: None,
    };
    Ok((StatusCode::CREATED, cookie, Json(user)))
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
async fn login(
    State(app): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    ApiJson(request): ApiJson<LoginRequest>,
) -> Result<impl IntoResponse> {
    refuse_cross_site(&headers)?;
    let user_key = format!("user:{}", request.username.trim().to_lowercase());
    let address_key = format!("address:{}", peer.ip());
    app.login_by_address.attempt(&address_key)?;
    if let Err(locked) = app.login_by_user.attempt(&user_key) {
        app.login_by_address.forgive(&address_key);
        return Err(locked);
    }

    let name = request.username.trim().to_owned();
    let found = app
        .store
        .read(move |conn| store::find_user_by_name(conn, &name))
        .await?;
    let verified = match &found {
        Some(user) => {
            app.hasher
                .verify(request.password, user.password_hash.clone())
                .await?
        }
        None => {
            app.hasher.verify_nobody(request.password).await?;
            false
        }
    };
    let Some(user) = found.filter(|_| verified) else {
        return Err(Error::unauthorized_with("wrong username or password"));
    };
    app.login_by_user.clear(&user_key);
    app.login_by_address.forgive(&address_key);
    let cookie = start_session(&app, &headers, user.id).await?;
    Ok((StatusCode::OK, cookie, Json(user.to_api())))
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
async fn logout(State(app): State<AppState>, headers: HeaderMap) -> Result<impl IntoResponse> {
    refuse_cross_site(&headers)?;
    if let Some(secret) = session_cookie(&headers) {
        let hash = hash_secret(&secret);
        app.store
            .write(move |tx| store::delete_session(tx, &hash))
            .await?;
    }
    let cookie = session_cookie_header(None, is_https(&headers))?;
    Ok((StatusCode::NO_CONTENT, [(SET_COOKIE, cookie)]))
}

#[utoipa::path(
    get, path = "/me", operation_id = "getMe", tag = "accounts",
    security(("cookie" = []), ("bearer" = [])),
    responses((status = 200, body = User), E401, E500)
)]
async fn get_me(auth: Auth) -> Result<Json<User>> {
    let mut user = auth.user.to_api();
    if let Credential::Token { read_only } = auth.credential {
        user.token_read_only = Some(read_only);
    }
    Ok(Json(user))
}

/// Changes the password and ends every other session. API tokens stay.
#[utoipa::path(
    put, path = "/me/password", operation_id = "changePassword", tag = "accounts",
    security(("cookie" = []), ("bearer" = [])),
    request_body = ChangePasswordRequest,
    responses((status = 204, description = "Changed"), E400, E401, E403, E413, E429, E500)
)]
async fn change_password(
    State(app): State<AppState>,
    auth: Auth,
    ApiJson(request): ApiJson<ChangePasswordRequest>,
) -> Result<StatusCode> {
    check_password(&request.new_password)?;
    let key = format!("user:{}", auth.user.username.to_lowercase());
    app.login_by_user.attempt(&key)?;
    let current = app
        .hasher
        .verify(request.current_password, auth.user.password_hash.clone())
        .await?;
    if !current {
        return Err(Error::forbidden("the current password is wrong"));
    }
    app.login_by_user.forgive(&key);
    let hash = app.hasher.hash(request.new_password).await?;
    let user_id = auth.user.id;
    let keep = match auth.credential {
        Credential::Session(hash) => Some(hash),
        Credential::Token { .. } => None,
    };
    app.store
        .write(move |tx| {
            store::set_password(tx, user_id, &hash)?;
            store::delete_other_sessions(tx, user_id, keep.as_ref())
        })
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Admin only. The code is single use and lasts seven days.
#[utoipa::path(
    post, path = "/invites", operation_id = "createInvite", tag = "accounts",
    security(("cookie" = []), ("bearer" = [])),
    responses((status = 201, body = Invite), E401, E403, E500)
)]
async fn create_invite(
    State(app): State<AppState>,
    AdminAuth(auth): AdminAuth,
) -> Result<(StatusCode, Json<Invite>)> {
    let code = random_secret("dpi_")?;
    let hash = hash_secret(&code);
    let now = now_ms();
    let expires_at = now + INVITE_LIFETIME_MS;
    let admin = auth.user.id;
    app.store
        .write(move |tx| store::create_invite(tx, &hash, admin, now, expires_at))
        .await?;
    Ok((StatusCode::CREATED, Json(Invite { code, expires_at })))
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
async fn accept_invite(
    State(app): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    ApiJson(request): ApiJson<AcceptInviteRequest>,
) -> Result<impl IntoResponse> {
    refuse_cross_site(&headers)?;
    let key = format!("invite:{}", peer.ip());
    let username = check_username(&request.username)?;
    check_password(&request.password)?;
    app.invites_by_address.attempt(&key)?;
    let hash = app.hasher.hash(request.password).await?;

    let code_hash = hash_secret(request.code.trim());
    let (user_id, name) = (Uuid::now_v7(), username.clone());
    let now = now_ms();
    let made = app
        .store
        .write(move |tx| {
            store::consume_invite(tx, &code_hash, now)?;
            store::create_user(tx, user_id, &name, &hash, false, false, now)
        })
        .await;
    if !matches!(&made, Err(err) if err.code == ErrorCode::NotFound) {
        app.invites_by_address.forgive(&key);
    }
    made?;
    let cookie = start_session(&app, &headers, user_id).await?;
    let user = User {
        id: user_id,
        username,
        is_admin: false,
        token_read_only: None,
    };
    Ok((StatusCode::CREATED, cookie, Json(user)))
}
