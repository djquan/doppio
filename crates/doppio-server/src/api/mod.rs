pub mod docs;
pub mod extract;
pub mod types;
pub mod validate;

mod accounts;
pub(crate) mod documents;
mod files;
mod highlights;
mod images;
mod kindle;
mod mailbox;
mod search;
pub(crate) mod subscriptions;
mod sync;
mod tokens;

use utoipa::OpenApi;
use utoipa_axum::router::OpenApiRouter;

use crate::app::AppState;

pub const PREFIX: &str = "/api/v1";

pub fn router() -> OpenApiRouter<AppState> {
    let routes = OpenApiRouter::new()
        .merge(accounts::routes())
        .merge(tokens::routes())
        .merge(sync::routes())
        .merge(documents::routes())
        .merge(files::routes())
        .merge(highlights::routes())
        .merge(kindle::routes())
        .merge(subscriptions::routes())
        .merge(mailbox::routes())
        .merge(search::routes())
        .merge(images::routes());
    OpenApiRouter::with_openapi(docs::ApiDoc::openapi()).nest(PREFIX, routes)
}

pub fn openapi() -> utoipa::openapi::OpenApi {
    let mut doc = router().split_for_parts().1;
    doc.info.license = None;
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
    let mut value = serde_json::to_value(openapi())
        .unwrap_or_else(|err| unreachable!("the description serializes: {err}"));
    inline_millis(&mut value);
    let mut json = serde_json::to_string_pretty(&value)
        .unwrap_or_else(|err| unreachable!("the description serializes: {err}"));
    json.push('\n');
    json
}

/// utoipa refers to the `Millis` alias as a schema named `i64`. A plain integer says it better.
fn inline_millis(value: &mut serde_json::Value) {
    use serde_json::Value;

    const REF: &str = "#/components/schemas/i64";
    match value {
        Value::Object(map) => {
            if map.get("$ref").and_then(Value::as_str) == Some(REF) {
                map.clear();
                map.insert("type".into(), "integer".into());
                map.insert("format".into(), "int64".into());
                return;
            }
            for child in map.values_mut() {
                inline_millis(child);
            }
            if let Some(Value::Object(schemas)) = map.get_mut("schemas") {
                schemas.remove("i64");
            }
        }
        Value::Array(items) => items.iter_mut().for_each(inline_millis),
        _ => {}
    }
}
