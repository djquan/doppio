//! Shared pieces of the OpenAPI description.

use utoipa::openapi::security::{ApiKey, ApiKeyValue, HttpAuthScheme, HttpBuilder, SecurityScheme};
use utoipa::{Modify, OpenApi};

use super::types::{ErrorBody, ErrorCode, ErrorDetail, SearchScope};

pub const SESSION_COOKIE: &str = "doppio_session";

macro_rules! error_response {
    ($name:ident, $status:literal, $description:literal) => {
        #[derive(utoipa::IntoResponses)]
        #[allow(dead_code)]
        pub enum $name {
            #[response(status = $status, description = $description)]
            Error(ErrorBody),
        }
    };
}

error_response!(E400, 400, "The body or a parameter is malformed");
error_response!(E401, 401, "Not signed in");
error_response!(
    E403,
    403,
    "Not allowed: the action needs the admin, or a cookie request came from another site"
);
error_response!(E404, 404, "No such row, or it belongs to someone else");
error_response!(E409, 409, "The id or name is taken by something else");
error_response!(E410, 410, "The sync cursor is ahead of the server");
error_response!(E413, 413, "The body is too large");
error_response!(E429, 429, "Too many attempts");
error_response!(E502, 502, "A site this request depends on failed");
error_response!(E500, 500, "Server error");

struct Security;

impl Modify for Security {
    fn modify(&self, openapi: &mut utoipa::openapi::OpenApi) {
        let components = openapi.components.get_or_insert_with(Default::default);
        components.add_security_scheme(
            "cookie",
            SecurityScheme::ApiKey(ApiKey::Cookie(ApiKeyValue::with_description(
                SESSION_COOKIE,
                "Set by login. A write with it must be same-origin.",
            ))),
        );
        components.add_security_scheme(
            "bearer",
            SecurityScheme::Http(
                HttpBuilder::new()
                    .scheme(HttpAuthScheme::Bearer)
                    .description(Some("An API token from `POST /tokens`."))
                    .build(),
            ),
        );
    }
}

#[derive(OpenApi)]
#[openapi(
    info(
        title = "Doppio",
        description = "A self-hosted feed reader and highlight manager. Times are Unix milliseconds.",
        version = "1"
    ),
    modifiers(&Security),
    components(schemas(ErrorBody, ErrorDetail, ErrorCode, SearchScope)),
    tags(
        (name = "accounts"),
        (name = "tokens"),
        (name = "sync"),
        (name = "documents"),
        (name = "highlights"),
        (name = "kindle"),
        (name = "subscriptions"),
        (name = "mailbox"),
        (name = "search"),
    )
)]
pub struct ApiDoc;
