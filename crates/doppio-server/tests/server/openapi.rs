use std::path::PathBuf;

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

fn collect_refs(value: &serde_json::Value, out: &mut Vec<String>) {
    match value {
        serde_json::Value::Object(map) => {
            for (key, child) in map {
                match (key.as_str(), child) {
                    ("$ref", serde_json::Value::String(target)) => out.push(target.clone()),
                    _ => collect_refs(child, out),
                }
            }
        }
        serde_json::Value::Array(items) => items.iter().for_each(|item| collect_refs(item, out)),
        _ => {}
    }
}
