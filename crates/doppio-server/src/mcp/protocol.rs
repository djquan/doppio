//! The Model Context Protocol as far as Doppio speaks it. Every POST holds one JSON-RPC message
//! and gets one JSON answer, and the server remembers nothing in between.
//!
//! Two generations of clients are in use. A modern one names its version in `params._meta` of
//! every request and repeats the method in headers. An older one begins with `initialize` and
//! then sends only the version header.

use axum::Json;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Map, Value, json};

const MODERN_VERSION: &str = "2026-07-28";
const LATEST_LEGACY_VERSION: &str = "2025-11-25";
pub const VERSIONS: &[&str] = &[MODERN_VERSION, LATEST_LEGACY_VERSION, "2025-06-18"];

const VERSION_KEY: &str = "io.modelcontextprotocol/protocolVersion";
const CAPABILITIES_KEY: &str = "io.modelcontextprotocol/clientCapabilities";
const SERVER_INFO_KEY: &str = "io.modelcontextprotocol/serverInfo";

const VERSION_HEADER: &str = "mcp-protocol-version";
const METHOD_HEADER: &str = "mcp-method";
const NAME_HEADER: &str = "mcp-name";

const PARSE_ERROR: i32 = -32700;
const INVALID_REQUEST: i32 = -32600;
const METHOD_NOT_FOUND: i32 = -32601;
const INVALID_PARAMS: i32 = -32602;
const HEADER_MISMATCH: i32 = -32020;
const UNSUPPORTED_VERSION: i32 = -32022;

/// How long a client may keep a list of tools. It changes only with a new version of the server.
const LIST_TTL_MS: u32 = 5 * 60 * 1000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Era {
    Modern,
    Legacy,
}

#[derive(Debug, PartialEq)]
pub enum Message {
    /// Wants no answer. None that a client sends matters here.
    Notification,
    Request(Request),
}

#[derive(Debug, PartialEq)]
pub struct Request {
    pub call: Call,
    pub reply: Reply,
}

#[derive(Debug, PartialEq)]
pub enum Call {
    Discover,
    Initialize { version: &'static str },
    Ping,
    Tools,
    Tool { name: String, arguments: Value },
}

/// What an answer needs to know of its request.
#[derive(Debug, PartialEq)]
pub struct Reply {
    id: Value,
    era: Era,
}

impl Reply {
    fn send(self, mut result: Value) -> Response {
        if self.era == Era::Modern {
            result["resultType"] = json!("complete");
            result["_meta"] = json!({ SERVER_INFO_KEY: server_info() });
        }
        Json(json!({"jsonrpc": "2.0", "id": self.id, "result": result})).into_response()
    }

    pub fn discovered(self, instructions: &str) -> Response {
        self.send_list(json!({
            "supportedVersions": VERSIONS,
            "capabilities": {"tools": {}},
            "instructions": instructions,
        }))
    }

    pub fn initialized(self, version: &str, instructions: &str) -> Response {
        self.send(json!({
            "protocolVersion": version,
            "capabilities": {"tools": {}},
            "serverInfo": server_info(),
            "instructions": instructions,
        }))
    }

    pub fn pong(self) -> Response {
        self.send(json!({}))
    }

    pub fn tools(self, tools: &[Value]) -> Response {
        self.send_list(json!({ "tools": tools }))
    }

    /// A read-only token gets another list, so no two tokens may share a cached one.
    fn send_list(self, mut result: Value) -> Response {
        if self.era == Era::Modern {
            result["ttlMs"] = json!(LIST_TTL_MS);
            result["cacheScope"] = json!("private");
        }
        self.send(result)
    }

    /// What a tool returned, or why it could not, for the model to read.
    pub fn tool_result(self, outcome: Result<&str, &str>) -> Response {
        let (Ok(text) | Err(text)) = outcome;
        self.send(json!({
            "content": [{"type": "text", "text": text}],
            "isError": outcome.is_err(),
        }))
    }

    pub fn unknown_tool(self) -> Response {
        Refusal {
            status: StatusCode::OK,
            ..Refusal::new(INVALID_PARAMS, "there is no such tool")
        }
        .to(self.id)
        .into_response()
    }
}

fn server_info() -> Value {
    json!({"name": "doppio", "title": "Doppio", "version": env!("CARGO_PKG_VERSION")})
}

/// A message that cannot be served at all.
#[derive(Debug, PartialEq)]
pub struct Refusal {
    status: StatusCode,
    code: i32,
    message: String,
    data: Option<Value>,
    id: Option<Value>,
}

impl Refusal {
    fn new(code: i32, message: impl Into<String>) -> Self {
        Self {
            status: StatusCode::BAD_REQUEST,
            code,
            message: message.into(),
            data: None,
            id: None,
        }
    }

    fn unsupported(asked: &str) -> Self {
        Self {
            data: Some(json!({"supported": VERSIONS, "requested": asked})),
            ..Self::new(UNSUPPORTED_VERSION, "Unsupported protocol version")
        }
    }

    fn to(self, id: Value) -> Self {
        Self {
            id: Some(id),
            ..self
        }
    }
}

impl IntoResponse for Refusal {
    fn into_response(self) -> Response {
        let mut error = json!({"code": self.code, "message": self.message});
        if let Some(data) = self.data {
            error["data"] = data;
        }
        let mut body = json!({"jsonrpc": "2.0", "error": error});
        if let Some(id) = self.id {
            body["id"] = id;
        }
        (self.status, Json(body)).into_response()
    }
}

pub fn read(headers: &HeaderMap, body: &[u8]) -> Result<Message, Refusal> {
    let body = serde_json::from_slice(body)
        .map_err(|_| Refusal::new(PARSE_ERROR, "the body is not JSON"))?;
    let Value::Object(mut message) = body else {
        return Err(Refusal::new(INVALID_REQUEST, "send one message at a time"));
    };
    let version_two = message
        .get("jsonrpc")
        .is_some_and(|version| version == "2.0");
    let method = match message.remove("method") {
        Some(Value::String(method)) if version_two => method,
        _ => {
            return Err(Refusal::new(
                INVALID_REQUEST,
                "the body is not a JSON-RPC 2.0 request",
            ));
        }
    };
    let id = match message.remove("id") {
        None => {
            return match header(headers, VERSION_HEADER) {
                Some(asked) if !VERSIONS.contains(&asked) => Err(Refusal::unsupported(asked)),
                _ => Ok(Message::Notification),
            };
        }
        Some(id) if id.is_string() || id.is_i64() || id.is_u64() => id,
        Some(_) => {
            return Err(Refusal::new(
                INVALID_REQUEST,
                "the id must be a string or an integer",
            ));
        }
    };
    let params = match message.remove("params") {
        None => Map::new(),
        Some(Value::Object(params)) => params,
        Some(_) => {
            return Err(Refusal::new(INVALID_PARAMS, "params must be an object").to(id));
        }
    };
    let read = era_of(headers, &method, &params)
        .and_then(|era| Ok((era, call(era, headers, &method, params)?)));
    match read {
        Ok((era, call)) => Ok(Message::Request(Request {
            call,
            reply: Reply { id, era },
        })),
        Err(refusal) => Err(refusal.to(id)),
    }
}

fn era_of(headers: &HeaderMap, method: &str, params: &Map<String, Value>) -> Result<Era, Refusal> {
    let meta = params.get("_meta").and_then(Value::as_object);
    let header = header(headers, VERSION_HEADER);
    let asked = match (meta.and_then(|meta| meta.get(VERSION_KEY)), header) {
        (Some(Value::String(named)), Some(header)) if named == header => header,
        (Some(Value::String(_)), _) => return Err(mismatch(VERSION_HEADER)),
        (Some(_), _) => return Err(missing_meta(VERSION_KEY)),
        (None, _) if method == "initialize" => return Ok(Era::Legacy),
        (None, Some(MODERN_VERSION)) => return Err(missing_meta(VERSION_KEY)),
        (None, Some(header)) => header,
        (None, None) => return Err(mismatch(VERSION_HEADER)),
    };
    if !VERSIONS.contains(&asked) {
        return Err(Refusal::unsupported(asked));
    }
    if asked != MODERN_VERSION {
        return Ok(Era::Legacy);
    }
    if !meta.is_some_and(|meta| meta.get(CAPABILITIES_KEY).is_some_and(Value::is_object)) {
        return Err(missing_meta(CAPABILITIES_KEY));
    }
    if self::header(headers, METHOD_HEADER) != Some(method) {
        return Err(mismatch(METHOD_HEADER));
    }
    Ok(Era::Modern)
}

fn call(
    era: Era,
    headers: &HeaderMap,
    method: &str,
    mut params: Map<String, Value>,
) -> Result<Call, Refusal> {
    match (era, method) {
        (Era::Modern, "server/discover") => Ok(Call::Discover),
        (Era::Legacy, "initialize") => {
            let asked = params.get("protocolVersion").and_then(Value::as_str);
            let asked = asked.ok_or_else(|| {
                Refusal::new(INVALID_PARAMS, "params.protocolVersion must be a string")
            })?;
            let version = VERSIONS
                .iter()
                .find(|version| **version == asked && asked != MODERN_VERSION)
                .unwrap_or(&LATEST_LEGACY_VERSION);
            Ok(Call::Initialize { version })
        }
        (Era::Legacy, "ping") => Ok(Call::Ping),
        (_, "tools/list") => Ok(Call::Tools),
        (_, "tools/call") => {
            let Some(Value::String(name)) = params.remove("name") else {
                return Err(Refusal::new(INVALID_PARAMS, "params.name must be a string"));
            };
            if era == Era::Modern && name_in(headers).as_ref() != Some(&name) {
                return Err(mismatch(NAME_HEADER));
            }
            let arguments = params.remove("arguments").unwrap_or_else(|| json!({}));
            if !arguments.is_object() {
                return Err(Refusal::new(
                    INVALID_PARAMS,
                    "params.arguments must be an object",
                ));
            }
            Ok(Call::Tool { name, arguments })
        }
        _ => Err(Refusal {
            status: match era {
                Era::Modern => StatusCode::NOT_FOUND,
                Era::Legacy => StatusCode::OK,
            },
            ..Refusal::new(METHOD_NOT_FOUND, "Method not found")
        }),
    }
}

/// The header's value, unless it is there more than once and something in between may have read
/// another one.
fn header<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    let mut values = headers.get_all(name).iter();
    match (values.next(), values.next()) {
        (Some(value), None) => value.to_str().ok(),
        _ => None,
    }
}

/// The name of the tool in the headers. One that is not plain ASCII comes as `=?base64?...?=`.
fn name_in(headers: &HeaderMap) -> Option<String> {
    let value = header(headers, NAME_HEADER)?;
    match value
        .strip_prefix("=?base64?")
        .and_then(|rest| rest.strip_suffix("?="))
    {
        Some(encoded) => String::from_utf8(STANDARD.decode(encoded).ok()?).ok(),
        None => Some(value.to_owned()),
    }
}

fn mismatch(header: &str) -> Refusal {
    Refusal::new(
        HEADER_MISMATCH,
        format!("Header mismatch: the {header} header is missing or differs from the body"),
    )
}

fn missing_meta(key: &str) -> Refusal {
    Refusal::new(
        INVALID_PARAMS,
        format!("params._meta must have a valid {key}"),
    )
}

#[cfg(test)]
mod tests {
    use axum::http::{HeaderName, HeaderValue};

    use super::*;

    fn headers(pairs: &[(&str, &str)]) -> HeaderMap {
        pairs
            .iter()
            .map(|(name, value)| {
                (
                    HeaderName::from_bytes(name.as_bytes()).expect("a name"),
                    HeaderValue::from_str(value).expect("a value"),
                )
            })
            .collect()
    }

    fn modern_headers(method: &str) -> HeaderMap {
        headers(&[
            ("MCP-Protocol-Version", MODERN_VERSION),
            ("Mcp-Method", method),
        ])
    }

    fn modern_body(method: &str, params: Value) -> Value {
        let mut body = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params});
        body["params"]["_meta"] = json!({VERSION_KEY: MODERN_VERSION, CAPABILITIES_KEY: {}});
        body
    }

    fn read_json(headers: &HeaderMap, body: &Value) -> Result<Message, Refusal> {
        read(headers, body.to_string().as_bytes())
    }

    fn call_of(headers: &HeaderMap, body: &Value) -> Call {
        match read_json(headers, body).expect("a request") {
            Message::Request(request) => request.call,
            Message::Notification => panic!("a notification"),
        }
    }

    fn refusal(headers: &HeaderMap, body: &Value) -> (u16, i32) {
        let refusal = read_json(headers, body).expect_err("a refusal");
        (refusal.status.as_u16(), refusal.code)
    }

    #[test]
    fn what_is_not_one_request_is_refused() {
        let none = HeaderMap::new();
        assert_eq!(read(&none, b"{").expect_err("a refusal").code, PARSE_ERROR);
        for body in [
            json!([]),
            json!([{"jsonrpc": "2.0", "id": 1, "method": "ping"}]),
            json!("ping"),
            json!({"id": 1, "method": "ping"}),
            json!({"jsonrpc": "1.0", "id": 1, "method": "ping"}),
            json!({"jsonrpc": "2.0", "id": 1}),
            json!({"jsonrpc": "2.0", "id": null, "method": "ping"}),
            json!({"jsonrpc": "2.0", "id": 1.5, "method": "ping"}),
            json!({"jsonrpc": "2.0", "id": {}, "method": "ping"}),
        ] {
            assert_eq!(refusal(&none, &body), (400, INVALID_REQUEST), "{body}");
        }
        let listed = json!({"jsonrpc": "2.0", "id": 1, "method": "ping", "params": [1]});
        assert_eq!(refusal(&none, &listed), (400, INVALID_PARAMS));
    }

    #[test]
    fn a_message_without_an_id_is_a_notification() {
        let body = json!({"jsonrpc": "2.0", "method": "notifications/initialized"});
        assert_eq!(
            read_json(&HeaderMap::new(), &body),
            Ok(Message::Notification)
        );
    }

    #[test]
    fn an_answer_carries_the_id_of_its_request_even_when_it_is_a_refusal() {
        for id in [json!("a"), json!(7), json!(-7), json!(u64::MAX)] {
            let body = json!({"jsonrpc": "2.0", "id": id, "method": "initialize",
                "params": {"protocolVersion": "2025-06-18"}});
            let Ok(Message::Request(request)) = read_json(&HeaderMap::new(), &body) else {
                panic!("a request");
            };
            assert_eq!(request.reply.id, id);
            let body = json!({"jsonrpc": "2.0", "id": id, "method": "tools/list"});
            let refusal = read_json(&HeaderMap::new(), &body).expect_err("no version");
            assert_eq!(refusal.id, Some(id));
        }
    }

    #[test]
    fn a_modern_request_needs_its_metadata() {
        let headers = modern_headers("tools/list");
        let whole = modern_body("tools/list", json!({}));
        assert_eq!(call_of(&headers, &whole), Call::Tools);
        for key in [VERSION_KEY, CAPABILITIES_KEY] {
            let mut body = whole.clone();
            body["params"]["_meta"]
                .as_object_mut()
                .expect("the metadata")
                .remove(key);
            assert_eq!(refusal(&headers, &body), (400, INVALID_PARAMS), "{key}");
            body["params"]["_meta"][key] = json!(5);
            assert_eq!(refusal(&headers, &body), (400, INVALID_PARAMS), "{key}");
        }
    }

    #[test]
    fn modern_headers_must_say_what_the_body_says() {
        let body = modern_body("tools/list", json!({}));
        for wrong in [
            headers(&[]),
            headers(&[("mcp-protocol-version", MODERN_VERSION)]),
            headers(&[("mcp-method", "tools/list")]),
            headers(&[
                ("mcp-protocol-version", "2025-11-25"),
                ("mcp-method", "tools/list"),
            ]),
            modern_headers("tools/call"),
            modern_headers("Tools/List"),
            headers(&[
                ("mcp-protocol-version", MODERN_VERSION),
                ("mcp-method", "tools/list"),
                ("mcp-method", "tools/call"),
            ]),
        ] {
            assert_eq!(refusal(&wrong, &body), (400, HEADER_MISMATCH), "{wrong:?}");
        }
    }

    #[test]
    fn the_name_header_may_be_encoded_and_must_match() {
        let named = |name: &str| {
            let mut headers = modern_headers("tools/call");
            headers.insert("mcp-name", HeaderValue::from_str(name).expect("a value"));
            headers
        };
        let body = |name: &str| modern_body("tools/call", json!({"name": name}));
        let encoded = |name: &str| format!("=?base64?{}?=", STANDARD.encode(name));
        for (header, name) in [
            ("read_article".to_owned(), "read_article"),
            (encoded("read_article"), "read_article"),
            (encoded("l\u{e9}s"), "l\u{e9}s"),
        ] {
            let expected = Call::Tool {
                name: name.to_owned(),
                arguments: json!({}),
            };
            assert_eq!(call_of(&named(&header), &body(name)), expected);
        }
        for header in [
            "save_article".to_owned(),
            encoded("save_article"),
            "=?base64?%%%?=".to_owned(),
        ] {
            assert_eq!(
                refusal(&named(&header), &body("read_article")),
                (400, HEADER_MISMATCH),
                "{header}"
            );
        }
        assert_eq!(
            refusal(&modern_headers("tools/call"), &body("read_article")),
            (400, HEADER_MISMATCH)
        );
    }

    #[test]
    fn a_version_this_server_does_not_speak_gets_the_ones_it_does() {
        let mut body = modern_body("tools/list", json!({}));
        body["params"]["_meta"][VERSION_KEY] = json!("2099-01-01");
        let modern = read_json(&headers(&[("mcp-protocol-version", "2099-01-01")]), &body);
        let legacy = read_json(
            &headers(&[("mcp-protocol-version", "2025-03-26")]),
            &json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"}),
        );
        for (read, asked) in [(modern, "2099-01-01"), (legacy, "2025-03-26")] {
            let refusal = read.expect_err("a refusal");
            assert_eq!((refusal.status.as_u16(), refusal.code), (400, -32022));
            assert_eq!(
                refusal.data,
                Some(json!({"supported": VERSIONS, "requested": asked}))
            );
        }
    }

    #[test]
    fn initialize_agrees_on_the_version_asked_for_or_the_latest_older_one() {
        for (asked, agreed) in [
            ("2025-06-18", "2025-06-18"),
            ("2025-11-25", "2025-11-25"),
            ("2024-11-05", "2025-11-25"),
            ("2026-07-28", "2025-11-25"),
        ] {
            let body = json!({"jsonrpc": "2.0", "id": 1, "method": "initialize",
                "params": {"protocolVersion": asked, "capabilities": {}}});
            assert_eq!(
                call_of(&HeaderMap::new(), &body),
                Call::Initialize { version: agreed }
            );
        }
    }

    #[test]
    fn an_older_client_may_send_metadata_of_its_own() {
        let body = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list",
            "params": {"_meta": {"progressToken": 1}}});
        let headers = headers(&[("mcp-protocol-version", "2025-06-18")]);
        assert_eq!(call_of(&headers, &body), Call::Tools);
    }

    #[test]
    fn each_generation_has_methods_the_other_does_not_know() {
        let legacy = headers(&[("mcp-protocol-version", "2025-11-25")]);
        for method in ["server/discover", "resources/list", "nonsense"] {
            let body = json!({"jsonrpc": "2.0", "id": 1, "method": method});
            assert_eq!(refusal(&legacy, &body), (200, METHOD_NOT_FOUND), "{method}");
        }
        for method in ["initialize", "ping", "resources/list", "nonsense"] {
            let body = modern_body(method, json!({}));
            assert_eq!(
                refusal(&modern_headers(method), &body),
                (404, METHOD_NOT_FOUND),
                "{method}"
            );
        }
    }
}
