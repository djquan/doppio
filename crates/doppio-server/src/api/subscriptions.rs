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
async fn discover(_body: ApiJson<DiscoverRequest>) -> Result<Json<Vec<FeedCandidate>>> {
    Err(Error::not_implemented("discoverFeeds"))
}

#[utoipa::path(
    get, path = "/subscriptions", operation_id = "listSubscriptions", tag = "subscriptions",
    security(("cookie" = []), ("bearer" = [])),
    responses((status = 200, body = Vec<Subscription>), E401, E500)
)]
async fn list_subscriptions() -> Result<Json<Vec<Subscription>>> {
    Err(Error::not_implemented("listSubscriptions"))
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
    _id: ApiPath<Uuid>,
    _body: ApiJson<SubscribeRequest>,
) -> Result<(StatusCode, Json<Subscription>)> {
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
    _id: ApiPath<Uuid>,
    _body: ApiJson<PatchSubscriptionRequest>,
) -> Result<Json<Subscription>> {
    Err(Error::not_implemented("patchSubscription"))
}

/// Unfollows. Documents still in `feed` with no highlights and no tags go with it, and the rest stay.
/// Repeating it succeeds.
#[utoipa::path(
    delete, path = "/subscriptions/{id}", operation_id = "unsubscribe", tag = "subscriptions",
    security(("cookie" = []), ("bearer" = [])),
    params(("id" = Uuid, Path, description = "The subscription id")),
    responses((status = 204, description = "Unfollowed"), E401, E403, E404, E500)
)]
async fn unsubscribe(_id: ApiPath<Uuid>) -> Result<StatusCode> {
    Err(Error::not_implemented("unsubscribe"))
}

/// Polls the feed now. Not implemented yet.
#[utoipa::path(
    post, path = "/subscriptions/{id}/refresh", operation_id = "refreshSubscription", tag = "subscriptions",
    security(("cookie" = []), ("bearer" = [])),
    params(("id" = Uuid, Path, description = "The subscription id")),
    responses((status = 202, body = Subscription, description = "Queued"), E401, E403, E404, E500)
)]
async fn refresh_subscription(_id: ApiPath<Uuid>) -> Result<(StatusCode, Json<Subscription>)> {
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
async fn export_opml() -> Result<String> {
    Err(Error::not_implemented("exportOpml"))
}

/// Follows every feed in an OPML file. Not implemented yet.
#[utoipa::path(
    post, path = "/opml", operation_id = "importOpml", tag = "subscriptions",
    security(("cookie" = []), ("bearer" = [])),
    request_body(content = String, content_type = "text/x-opml", description = "An OPML file"),
    responses((status = 200, body = OpmlResult), E400, E401, E403, E413, E500)
)]
async fn import_opml(_body: String) -> Result<Json<OpmlResult>> {
    Err(Error::not_implemented("importOpml"))
}
