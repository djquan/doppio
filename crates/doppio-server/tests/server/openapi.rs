use std::collections::BTreeSet;
use std::path::PathBuf;

use serde_json::Value;

fn checked_in() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../openapi.json")
}

#[test]
fn openapi_json_at_the_repo_root_is_not_stale() {
    let generated = doppio_server::api::openapi_json();
    let stored = std::fs::read_to_string(checked_in()).unwrap_or_default();
    assert!(
        generated == stored,
        "openapi.json is stale. Regenerate it with:\n    cargo run -q -p doppio-server -- openapi > openapi.json"
    );
}

#[test]
fn every_operation_has_an_id_and_the_error_responses_it_can_return() {
    let doc: serde_json::Value =
        serde_json::from_str(&doppio_server::api::openapi_json()).expect("the description is JSON");
    let paths = doc["paths"].as_object().expect("paths");
    assert!(paths.len() > 20);
    for (path, item) in paths {
        assert!(path.starts_with("/api/v1/"), "{path}");
        for (method, op) in item.as_object().expect("path item") {
            let label = format!("{method} {path}");
            assert!(op["operationId"].is_string(), "{label} has no operationId");
            assert!(
                op["responses"].get("500").is_some(),
                "{label} documents no 500"
            );
            let secured = op.get("security").is_some();
            if secured {
                assert!(
                    op["responses"].get("401").is_some(),
                    "{label} is authenticated but documents no 401"
                );
            }
        }
    }
}

#[test]
fn every_ref_in_the_description_resolves_and_no_schema_is_named_after_a_primitive() {
    let doc: serde_json::Value =
        serde_json::from_str(&doppio_server::api::openapi_json()).expect("the description is JSON");
    let mut refs = Vec::new();
    collect_refs(&doc, &mut refs);
    assert!(refs.len() > 50, "the walk found only {} refs", refs.len());
    for target in refs {
        let path = target
            .strip_prefix('#')
            .unwrap_or_else(|| panic!("{target} is not a local ref"));
        assert!(doc.pointer(path).is_some(), "{target} does not resolve");
    }
    for name in ["i64", "ErrorBody", "ErrorCode", "ErrorDetail"] {
        let present = doc["components"]["schemas"].get(name).is_some();
        assert_eq!(present, name != "i64", "schema {name}");
    }
}

fn collect_refs(value: &Value, out: &mut Vec<String>) {
    match value {
        Value::Object(map) => {
            for (key, child) in map {
                match (key.as_str(), child) {
                    ("$ref", Value::String(target)) => out.push(target.clone()),
                    _ => collect_refs(child, out),
                }
            }
        }
        Value::Array(items) => items.iter().for_each(|item| collect_refs(item, out)),
        _ => {}
    }
}

/// The description that installed apps and API clients were built against. `scripts/release.sh`
/// asks for a new copy of `openapi.json` with each release.
const RELEASED: &str = include_str!("released-openapi.json");

/// What a client built against `released` would trip over in `current`. Additions are fine.
fn breaking_changes(released: &Value, current: &Value) -> Vec<String> {
    let mut found = Vec::new();
    for (path, item) in object(&released["paths"]) {
        for (method, old) in object(item) {
            let label = format!("{method} {path}");
            let new = &current["paths"][path][method];
            if new.is_null() {
                found.push(format!("{label} is gone"));
                continue;
            }
            let answers = |op: &Value| -> Vec<(String, Value)> {
                object(&op["responses"])
                    .map(|(status, reply)| (status.clone(), reply["content"].clone()))
                    .collect()
            };
            let (before, now) = (answers(old), answers(new));
            let new_success = now
                .iter()
                .any(|answer| answer.0.starts_with('2') && !before.contains(answer));
            if new_success || before.iter().any(|answer| !now.contains(answer)) {
                found.push(format!("{label} answers something else"));
            }
            if old["security"] != new["security"] {
                found.push(format!("{label} is authenticated in another way"));
            }
            if old["requestBody"] != new["requestBody"] {
                found.push(format!("{label} takes another body"));
            }
            let parameters = |op: &Value| op["parameters"].as_array().cloned().unwrap_or_default();
            for before in parameters(old) {
                let kept = parameters(new).into_iter().any(|now| {
                    now["name"] == before["name"]
                        && now["in"] == before["in"]
                        && without_words(&now["schema"]) == without_words(&before["schema"])
                });
                if !kept {
                    found.push(format!("{label} lost or changed {}", before["name"]));
                }
            }
            for now in parameters(new) {
                let was_required = parameters(old)
                    .iter()
                    .any(|before| before["name"] == now["name"] && before["required"] == true);
                if now["required"] == true && !was_required {
                    found.push(format!("{label} now needs {}", now["name"]));
                }
            }
        }
    }
    let (sent, received) = (
        used_by(current, "requestBody"),
        used_by(current, "responses"),
    );
    for (name, old) in object(&released["components"]["schemas"]) {
        let new = &current["components"]["schemas"][name];
        if new.is_null() {
            found.push(format!("{name} is gone"));
        } else {
            let role = (sent.contains(name), received.contains(name));
            compare_schemas(name, old, new, role, &mut found);
        }
    }
    found
}

/// The schemas that every operation's `part` refers to, also through other schemas.
fn used_by(doc: &Value, part: &str) -> BTreeSet<String> {
    let mut refs = Vec::new();
    for (_, item) in object(&doc["paths"]) {
        for (_, op) in object(item) {
            collect_refs(&op[part], &mut refs);
        }
    }
    let mut used = BTreeSet::new();
    while let Some(target) = refs.pop() {
        if let Some(name) = target.strip_prefix("#/components/schemas/")
            && used.insert(name.to_owned())
        {
            collect_refs(&doc["components"]["schemas"][name], &mut refs);
        }
    }
    used
}

/// A schema can be sent, received or both, such as an anchor.
fn compare_schemas(
    name: &str,
    old: &Value,
    new: &Value,
    (sent, received): (bool, bool),
    found: &mut Vec<String>,
) {
    for (field, before) in object(&old["properties"]) {
        let now = &new["properties"][field];
        if now.is_null() {
            found.push(format!("{name}.{field} is gone"));
        } else if without_words(before) != without_words(now) {
            found.push(format!("{name}.{field} has another type"));
        }
    }
    for list in ["enum", "oneOf", "allOf"] {
        let have = items(&new[list]);
        for before in items(&old[list]) {
            if !have.contains(&before) {
                found.push(format!("{name} lost {before}"));
            }
        }
    }
    let (needed_before, needed_now) = (items(&old["required"]), items(&new["required"]));
    for field in needed_now.iter().filter(|_| sent) {
        if !needed_before.contains(field) {
            found.push(format!("{name} now needs {field}"));
        }
    }
    for field in needed_before.iter().filter(|_| received) {
        if !needed_now.contains(field) {
            found.push(format!("{name} no longer always has {field}"));
        }
    }
}

fn object(value: &Value) -> impl Iterator<Item = (&String, &Value)> {
    value.as_object().into_iter().flatten()
}

fn items(value: &Value) -> Vec<Value> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .map(without_words)
        .collect()
}

fn without_words(value: &Value) -> Value {
    match value {
        Value::Object(map) => map
            .iter()
            .filter(|(key, child)| !(*key == "description" && child.is_string()))
            .map(|(key, child)| (key.clone(), without_words(child)))
            .collect::<serde_json::Map<_, _>>()
            .into(),
        Value::Array(list) => list.iter().map(without_words).collect(),
        other => other.clone(),
    }
}

fn current() -> Value {
    serde_json::from_str(&doppio_server::api::openapi_json()).expect("the description is JSON")
}

#[test]
fn nothing_a_released_client_relies_on_has_changed() {
    let released = serde_json::from_str(RELEASED).expect("the released description is JSON");
    let found = breaking_changes(&released, &current());
    assert!(
        found.is_empty(),
        "these break clients that are out there; keep the old form or add /api/v2:\n{found:#?}"
    );
}

#[test]
fn the_comparison_sees_what_breaks_a_client_and_allows_what_does_not() {
    let released = current();
    let broken = |change: &dyn Fn(&mut Value)| {
        let mut changed = released.clone();
        change(&mut changed);
        assert_ne!(changed, released, "the change did something");
        breaking_changes(&released, &changed).len()
    };
    let schemas = "/components/schemas";
    let remove = |pointer: String, key: &'static str| {
        move |doc: &mut Value| {
            doc.pointer_mut(&pointer)
                .and_then(Value::as_object_mut)
                .expect("an object")
                .remove(key);
        }
    };
    assert_eq!(broken(&remove("/paths".into(), "/api/v1/sync")), 1);
    assert_eq!(
        broken(&remove(format!("{schemas}/Document/properties"), "title")),
        1
    );
    assert_eq!(
        broken(&remove(format!("{schemas}/Document"), "required")),
        13
    );
    assert_eq!(broken(&remove(format!("{schemas}/Location"), "enum")), 4);
    assert_eq!(
        broken(
            &|doc| doc["components"]["schemas"]["SaveDocumentRequest"]["required"]
                .as_array_mut()
                .expect("a list")
                .push("title".into())
        ),
        1
    );
    assert_eq!(
        broken(&|doc| doc["components"]["schemas"]["Anchor"]["required"]
            .as_array_mut()
            .expect("a list")
            .push("page".into())),
        1,
        "an anchor is sent inside a request"
    );
    let sync = "/paths/~1api~1v1~1sync/get";
    assert_eq!(broken(&remove(format!("{sync}/responses"), "410")), 1);
    assert_eq!(
        broken(&|doc| {
            doc["paths"]["/api/v1/sync"]["get"]["security"]
                .as_array_mut()
                .expect("a list")
                .pop();
        }),
        1
    );
    assert_eq!(
        broken(&|doc| {
            let list = &mut doc["paths"]["/api/v1/documents"]["get"]["parameters"];
            let place = list
                .as_array_mut()
                .and_then(|all| all.iter_mut().find(|one| one["name"] == "location"))
                .expect("the parameter");
            place["schema"] = serde_json::json!({"$ref": "#/components/schemas/ContentState"});
        }),
        1
    );
    assert_eq!(
        broken(&|doc| {
            let schemas = &mut doc["components"]["schemas"];
            schemas["Document"]["properties"]["saved_at"] = serde_json::json!({"type": "integer"});
            schemas["DocumentSource"]["enum"]
                .as_array_mut()
                .expect("a list")
                .push("newsletter".into());
            schemas["Anchor"]["properties"]["page"] = serde_json::json!({"type": "integer"});
            doc["paths"]["/api/v1/newsletters"] = serde_json::json!({"get": {}});
        }),
        0
    );
}

#[test]
fn the_description_names_doppio_and_nobody_else() {
    let info = &current()["info"];
    assert_eq!(info["title"], "Doppio");
    assert_eq!(info["contact"], Value::Null);
    assert_eq!(info["license"], Value::Null);
}
