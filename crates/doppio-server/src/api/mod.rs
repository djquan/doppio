pub mod docs;
pub mod extract;
pub mod types;
pub mod validate;

mod accounts;
mod documents;
mod highlights;
mod images;
mod search;
mod subscriptions;
mod sync;
mod tokens;

use utoipa::OpenApi;
use utoipa_axum::router::OpenApiRouter;

use crate::app::AppState;

pub const PREFIX: &str = "/api/v1";

pub fn router() -> OpenApiRouter<AppState> {
    let routes = OpenApiRouter::with_openapi(docs::ApiDoc::openapi())
        .merge(accounts::routes())
        .merge(tokens::routes())
        .merge(sync::routes())
        .merge(documents::routes())
        .merge(highlights::routes())
        .merge(subscriptions::routes())
        .merge(search::routes())
        .merge(images::routes());
    OpenApiRouter::new().nest(PREFIX, routes)
}

pub fn openapi() -> utoipa::openapi::OpenApi {
    let mut doc = router().split_for_parts().1;
    describe_bare_responses(&mut doc);
    doc
}

/// OpenAPI requires a description on every response, and utoipa leaves it empty when none is given.
fn describe_bare_responses(doc: &mut utoipa::openapi::OpenApi) {
    use utoipa::openapi::RefOr;

    for item in doc.paths.paths.values_mut() {
        let operations = [
            &mut item.get,
            &mut item.put,
            &mut item.post,
            &mut item.delete,
            &mut item.patch,
        ];
        for operation in operations.into_iter().flatten() {
            for (status, response) in &mut operation.responses.responses {
                if let RefOr::T(response) = response
                    && response.description.is_empty()
                {
                    response.description = match status.as_str() {
                        "200" => "Success",
                        "201" => "Created",
                        "202" => "Accepted",
                        _ => "Done",
                    }
                    .to_owned();
                }
            }
        }
    }
}

pub fn openapi_json() -> String {
    let mut json = openapi()
        .to_pretty_json()
        .unwrap_or_else(|err| unreachable!("the description serializes: {err}"));
    json.push('\n');
    json
}
