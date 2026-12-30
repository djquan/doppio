use axum::Json;
use axum::extract::{DefaultBodyLimit, State};
use axum::http::StatusCode;
use axum::http::header::CONTENT_TYPE;
use axum::response::{IntoResponse, Response};
use doppio_ingest::opml::{self, MAX_NAME_CHARS, Outline};
use utoipa_axum::router::{OpenApiRouter, UtoipaMethodRouterExt};
use utoipa_axum::routes;
use uuid::Uuid;

use super::docs::*;
use super::extract::{ApiBytes, ApiJson, ApiPath};
use super::types::*;
use super::validate;
use crate::app::AppState;
use crate::auth::Auth;
use crate::discovery;
use crate::error::{Error, Result};
use crate::fetch::normalize_url;
use crate::store;

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(discover))
        .routes(routes!(list_subscriptions))
        .routes(routes!(get_feed_rules, put_feed_rules))
        .routes(routes!(subscribe, patch_subscription, unsubscribe))
        .routes(routes!(refresh_subscription))
        .routes(routes!(export_opml, import_opml).layer(DefaultBodyLimit::max(OPML_BODY_LIMIT)))
}

/// Feeds found at a site or feed URL: the address itself if it is a feed, else the feeds its
/// page announces, else a few common paths such as `/feed` and `/atom.xml`.
#[utoipa::path(
    post, path = "/subscriptions/discover", operation_id = "discoverFeeds", tag = "subscriptions",
    security(("cookie" = []), ("bearer" = [])),
    request_body = DiscoverRequest,
    responses((status = 200, body = Vec<FeedCandidate>), E400, E401, E403, E413, E500, E502)
)]
async fn discover(
    State(app): State<AppState>,
    _auth: Auth,
    ApiJson(request): ApiJson<DiscoverRequest>,
) -> Result<Json<Vec<FeedCandidate>>> {
    let url = address_of(&request.url)?;
    Ok(Json(
        app.work.within(discovery::discover(&app.work, url)).await?,
    ))
}

/// An address a person typed, with `https://` added if they left the scheme off.
pub(crate) fn address_of(text: &str) -> Result<url::Url> {
    let text = text.trim();
    let given = if text.contains("://") {
        text.to_owned()
    } else {
        format!("https://{text}")
    };
    normalize_url(&given).ok_or_else(|| {
        Error::invalid(
            "the address must be a web address (http or https) without a username or password",
        )
    })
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

/// These settings are used only on arrival. Existing documents keep their current state.
#[utoipa::path(
    get, path = "/feed-rules", operation_id = "getFeedRules", tag = "subscriptions",
    security(("cookie" = []), ("bearer" = [])),
    responses((status = 200, body = FeedRules), E401, E500)
)]
async fn get_feed_rules(State(app): State<AppState>, auth: Auth) -> Result<Json<FeedRules>> {
    let user = auth.user.id;
    Ok(Json(
        app.store
            .read(move |conn| store::feed_rules(conn, user))
            .await?,
    ))
}

/// Replace up to 32 ordered rules together. A different current version gives a conflict,
/// except when the requested rules have already been saved.
#[utoipa::path(
    put, path = "/feed-rules", operation_id = "putFeedRules", tag = "subscriptions",
    security(("cookie" = []), ("bearer" = [])),
    request_body = FeedRules,
    responses((status = 200, body = FeedRules), E400, E401, E403, E404, E409, E413, E500)
)]
async fn put_feed_rules(
    State(app): State<AppState>,
    auth: Auth,
    ApiJson(mut request): ApiJson<FeedRules>,
) -> Result<Json<FeedRules>> {
    let user = auth.user.id;
    if request.rules.len() > 32 {
        return Err(Error::invalid("at most 32 feed rules"));
    }
    for rule in &mut request.rules {
        for text in [&mut rule.phrase, &mut rule.author].into_iter().flatten() {
            *text = text.trim().to_owned();
            if text.is_empty() {
                return Err(Error::invalid("a feed rule cannot match blank text"));
            }
            validate::text_at_most("a feed rule condition", text, 200)?;
        }
        if rule.subscription_id.is_none() && rule.phrase.is_none() && rule.author.is_none() {
            return Err(Error::invalid("choose a feed, a phrase or an author"));
        }
        if let Some(tag) = rule.tag.take() {
            rule.tag = validate::tags(vec![tag])?.pop();
        }
        if rule.location == Some(Location::Feed)
            || (!rule.mark_seen && rule.location.is_none() && rule.tag.is_none())
        {
            return Err(Error::invalid(
                "choose a destination, mark seen or add a tag",
            ));
        }
    }
    Ok(Json(
        app.store
            .write(move |tx| store::save_feed_rules(tx, user, request))
            .await?,
    ))
}

/// Follows a feed. Following one that is already followed returns the existing subscription,
/// with its own id and a 200. A feed the server already knows costs no fetch, and a new
/// follower gets its most recent 50 entries.
#[utoipa::path(
    put, path = "/subscriptions/{id}", operation_id = "subscribe", tag = "subscriptions",
    security(("cookie" = []), ("bearer" = [])),
    params(("id" = Uuid, Path, description = "A UUIDv7 made by the client")),
    request_body = SubscribeRequest,
    responses(
        (status = 201, body = Subscription, description = "Followed"),
        (status = 200, body = Subscription, description = "Already followed. The id may differ."),
        E400, E401, E403, E404, E413, E500, E502
    )
)]
async fn subscribe(
    State(app): State<AppState>,
    auth: Auth,
    ApiPath(id): ApiPath<Uuid>,
    ApiJson(request): ApiJson<SubscribeRequest>,
) -> Result<(StatusCode, Json<Subscription>)> {
    let (subscription, created) = follow(&app, auth.user.id, id, request).await?;
    let status = if created {
        StatusCode::CREATED
    } else {
        StatusCode::OK
    };
    Ok((status, Json(subscription)))
}

/// Follows a feed for `user`. The boolean says whether it is new to them.
pub(crate) async fn follow(
    app: &AppState,
    user: Uuid,
    id: Uuid,
    request: SubscribeRequest,
) -> Result<(Subscription, bool)> {
    validate::client_id(id)?;
    let feed_url = normalize_url(&request.feed_url).ok_or_else(|| {
        Error::invalid(
            "the feed address must be a web address (http or https) without a username or password",
        )
    })?;
    let title = request.title.map(|title| title.trim().to_owned());
    let folder = request.folder.map(|folder| folder.trim().to_owned());
    for (label, text) in [("the title", &title), ("the folder", &folder)] {
        if let Some(text) = text {
            validate::text_at_most(label, text, MAX_NAME_CHARS)?;
        }
    }
    let title = title.filter(|title| !title.is_empty());
    let folder = folder.filter(|folder| !folder.is_empty());
    let address = feed_url.to_string();

    let (foreign, known) = app
        .store
        .read(move |conn| {
            Ok((
                store::subscription_is_foreign(conn, user, id)?,
                store::feed_id_by_url(conn, &address)?,
            ))
        })
        .await?;
    if foreign {
        return Err(Error::not_found());
    }
    let now = app.work.clock().now();
    let feed_id = match known {
        Some(feed_id) => feed_id,
        None => {
            let fetched = app
                .work
                .within(discovery::fetch_new_feed(&app.work, &feed_url))
                .await?;
            app.store
                .write(move |tx| {
                    let name = fetched.title.as_deref().unwrap_or(&fetched.url).to_owned();
                    let feed_id = store::upsert_feed(
                        tx,
                        &fetched.url,
                        &name,
                        fetched.site_url.as_deref(),
                        now,
                    )?;
                    store::apply_poll(
                        tx,
                        feed_id,
                        store::PollResult::Fetched {
                            title: fetched.title,
                            site_url: fetched.site_url,
                            etag: fetched.etag,
                            last_modified: fetched.last_modified,
                            entries: fetched.entries,
                            new_followers: Vec::new(),
                            next_poll_at: fetched.next_poll_at,
                            moved_to: None,
                        },
                        now,
                    )?;
                    Ok(feed_id)
                })
                .await?
        }
    };
    let followed = app
        .store
        .write(move |tx| {
            store::follow_feed(
                tx,
                user,
                id,
                feed_id,
                title.as_deref(),
                folder.as_deref(),
                now,
            )
        })
        .await?;
    app.work.wake();
    Ok(followed)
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
            validate::text_at_most(label, text, MAX_NAME_CHARS)?;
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

/// Unfollows, and mutes the sender if it is a newsletter. Documents still in `feed` with no highlights and no tags go with it, and the rest stay.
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

/// Makes the feed due at once, or the mailbox if it is a newsletter. The poll happens in the background, so the answer does not
/// wait for it. Clients see the result through sync.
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
    let (user, now) = (auth.user.id, app.work.clock().now());
    let subscription = app
        .store
        .write(move |tx| store::request_refresh(tx, user, id, now)?.ok_or_else(Error::not_found))
        .await?;
    app.work.wake();
    Ok((StatusCode::ACCEPTED, Json(subscription)))
}

/// The feeds as OPML, folders included. Newsletters are not in it, because only their mailbox
/// brings them.
#[utoipa::path(
    get, path = "/opml", operation_id = "exportOpml", tag = "subscriptions",
    security(("cookie" = []), ("bearer" = [])),
    responses(
        (status = 200, body = String, content_type = "text/x-opml", description = "An OPML file"),
        E401, E500
    )
)]
async fn export_opml(State(app): State<AppState>, auth: Auth) -> Result<Response> {
    let user = auth.user.id;
    let subscriptions = app
        .store
        .read(move |conn| store::list_subscriptions(conn, user))
        .await?;
    let outlines: Vec<Outline> = subscriptions
        .into_iter()
        .filter(|sub| sub.kind == SubscriptionKind::Feed)
        .map(|sub| Outline {
            feed_url: sub.feed_url,
            site_url: sub.site_url,
            title: Some(sub.title),
            folder: sub.folder,
        })
        .collect();
    let xml = opml::write("Doppio subscriptions", &outlines);
    Ok(([(CONTENT_TYPE, "text/x-opml; charset=utf-8")], xml).into_response())
}

/// Other readers write about 500 bytes for each feed.
const OPML_BODY_LIMIT: usize = 5 * 1024 * 1024;

/// Follows every feed in an OPML file, without waiting for any of them. Each new feed is polled
/// soon after, a few at a time. Importing the same file again follows nothing new.
#[utoipa::path(
    post, path = "/opml", operation_id = "importOpml", tag = "subscriptions",
    security(("cookie" = []), ("bearer" = [])),
    request_body(content = String, content_type = "text/x-opml", description = "An OPML file"),
    responses((status = 200, body = OpmlResult), E400, E401, E403, E413, E500)
)]
async fn import_opml(
    State(app): State<AppState>,
    auth: Auth,
    ApiBytes(body): ApiBytes,
) -> Result<Json<OpmlResult>> {
    let xml =
        std::str::from_utf8(&body).map_err(|_| Error::invalid("the file is not UTF-8 text"))?;
    let outlines = app
        .work
        .extractor()
        .opml(xml)
        .await
        .ok_or_else(|| Error::internal("the file could not be read; try again"))?
        .map_err(|err| Error::invalid(err.to_string()))?;
    let mut rejected = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut feeds = Vec::new();
    for outline in outlines {
        let Some(url) = normalize_url(&outline.feed_url) else {
            rejected.push(outline.feed_url.chars().take(200).collect());
            continue;
        };
        if seen.insert(url.to_string()) {
            feeds.push(store::ImportedFeed {
                url: url.to_string(),
                title: outline.title,
                folder: outline.folder,
            });
        }
    }
    let (user, now) = (auth.user.id, app.work.clock().now());
    let (added, already_followed) = app
        .store
        .write(move |tx| store::import_feeds(tx, user, &feeds, now))
        .await?;
    app.work.wake();
    Ok(Json(OpmlResult {
        added,
        already_followed,
        rejected,
    }))
}
