use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use uuid::Uuid;

use super::docs::*;
use super::extract::{ApiJson, ApiPath};
use super::types::*;
use super::validate;
use crate::app::AppState;
use crate::auth::Auth;
use crate::error::{Error, Result};
use crate::store;

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(discover))
        .routes(routes!(list_subscriptions))
        .routes(routes!(subscribe, patch_subscription, unsubscribe))
        .routes(routes!(refresh_subscription))
        .routes(routes!(export_opml, import_opml))
}

/// Feeds found at a site or feed URL. Not implemented yet.
#[utoipa::path(
    post, path = "/subscriptions/discover", operation_id = "discoverFeeds", tag = "subscriptions",
    security(("cookie" = []), ("bearer" = [])),
    request_body = DiscoverRequest,
    responses((status = 200, body = Vec<FeedCandidate>), E400, E401, E403, E413, E500, E502)
)]
async fn discover(
    _auth: Auth,
    ApiJson(_request): ApiJson<DiscoverRequest>,
) -> Result<Json<Vec<FeedCandidate>>> {
    Err(Error::not_implemented("discoverFeeds"))
}

#[utoipa::path(
    get, path = "/subscriptions", operation_id = "listSubscriptions", tag = "subscriptions",
    security(("cookie" = []), ("bearer" = [])),
    responses((status = 200, body = Vec<Subscription>), E401, E500)
)]
async fn list_subscriptions(
    State(app): State<AppState>,
    auth: Auth,
) -> Result<Json<Vec<Subscription>>> {
    let user = auth.user.id;
    let subscriptions = app
        .store
        .read(move |conn| store::list_subscriptions(conn, user))
        .await?;
    Ok(Json(subscriptions))
}

/// Follows a feed. Following one that is already followed returns the existing subscription.
/// Not implemented yet.
#[utoipa::path(
    put, path = "/subscriptions/{id}", operation_id = "subscribe", tag = "subscriptions",
    security(("cookie" = []), ("bearer" = [])),
    params(("id" = Uuid, Path, description = "A UUIDv7 made by the client")),
    request_body = SubscribeRequest,
    responses(
        (status = 201, body = Subscription, description = "Followed"),
        (status = 200, body = Subscription, description = "Already followed. The id may differ."),
        E400, E401, E403, E413, E500, E502
    )
)]
async fn subscribe(
    State(app): State<AppState>,
    auth: Auth,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(_request): ApiJson<SubscribeRequest>,
) -> Result<(StatusCode, Json<Subscription>)> {
    validate::client_id(id)?;
    let user = auth.user.id;
    let foreign = app
        .store
        .read(move |conn| store::subscription_is_foreign(conn, user, id))
        .await?;
    if foreign {
        return Err(Error::not_found());
    }
    Err(Error::not_implemented("subscribe"))
}

#[utoipa::path(
    patch, path = "/subscriptions/{id}", operation_id = "patchSubscription", tag = "subscriptions",
    security(("cookie" = []), ("bearer" = [])),
    params(("id" = Uuid, Path, description = "The subscription id")),
    request_body = PatchSubscriptionRequest,
    responses((status = 200, body = Subscription), E400, E401, E403, E404, E413, E500)
)]
async fn patch_subscription(
    State(app): State<AppState>,
    auth: Auth,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(request): ApiJson<PatchSubscriptionRequest>,
) -> Result<Json<Subscription>> {
    for (label, text) in [
        ("the title", &request.title),
        ("the folder", &request.folder),
    ] {
        if let Some(text) = text {
            validate::text_at_most(label, text, 200)?;
        }
    }
    let user = auth.user.id;
    let title = request.title.map(|t| t.trim().to_owned());
    let folder = request.folder.map(|f| f.trim().to_owned());
    let subscription = app
        .store
        .write(move |tx| {
            store::change_subscription(tx, user, id, title.as_deref(), folder.as_deref())
        })
        .await?;
    Ok(Json(subscription))
}

/// Unfollows. Documents still in `feed` with no highlights and no tags go with it, and the rest stay.
/// Repeating it succeeds.
#[utoipa::path(
    delete, path = "/subscriptions/{id}", operation_id = "unsubscribe", tag = "subscriptions",
    security(("cookie" = []), ("bearer" = [])),
    params(("id" = Uuid, Path, description = "The subscription id")),
    responses((status = 204, description = "Unfollowed"), E401, E403, E404, E500)
)]
async fn unsubscribe(
    State(app): State<AppState>,
    auth: Auth,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<StatusCode> {
    let (user, now) = (auth.user.id, crate::now_ms());
    app.store
        .write(move |tx| store::delete_subscription(tx, user, id, now))
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Polls the feed now. Not implemented yet.
#[utoipa::path(
    post, path = "/subscriptions/{id}/refresh", operation_id = "refreshSubscription", tag = "subscriptions",
    security(("cookie" = []), ("bearer" = [])),
    params(("id" = Uuid, Path, description = "The subscription id")),
    responses((status = 202, body = Subscription, description = "Queued"), E401, E403, E404, E500)
)]
async fn refresh_subscription(
    State(app): State<AppState>,
    auth: Auth,
    ApiPath(id): ApiPath<Uuid>,
) -> Result<(StatusCode, Json<Subscription>)> {
    let user = auth.user.id;
    let owned = app
        .store
        .read(move |conn| store::owns_subscription(conn, user, id))
        .await?;
    if !owned {
        return Err(Error::not_found());
    }
    Err(Error::not_implemented("refreshSubscription"))
}

/// The subscriptions as OPML. Not implemented yet.
#[utoipa::path(
    get, path = "/opml", operation_id = "exportOpml", tag = "subscriptions",
    security(("cookie" = []), ("bearer" = [])),
    responses(
        (status = 200, body = String, content_type = "text/x-opml", description = "An OPML file"),
        E401, E500
    )
)]
async fn export_opml(_auth: Auth) -> Result<String> {
    Err(Error::not_implemented("exportOpml"))
}

/// Follows every feed in an OPML file. Not implemented yet.
#[utoipa::path(
    post, path = "/opml", operation_id = "importOpml", tag = "subscriptions",
    security(("cookie" = []), ("bearer" = [])),
    request_body(content = String, content_type = "text/x-opml", description = "An OPML file"),
    responses((status = 200, body = OpmlResult), E400, E401, E403, E413, E500)
)]
async fn import_opml(_auth: Auth, _body: String) -> Result<Json<OpmlResult>> {
    Err(Error::not_implemented("importOpml"))
}
