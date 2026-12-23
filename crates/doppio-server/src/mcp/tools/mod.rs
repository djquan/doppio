//! The tools. Each is a struct of its arguments, and the schema a client sees is made from it.

mod changes;
mod library;

use futures_util::future::BoxFuture;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use utoipa::PartialSchema;
use uuid::Uuid;

use crate::api::types::Millis;
use crate::app::AppState;
use crate::error::{Error, Result};

/// The most a result may hold, in bytes. Claude Code takes 25,000 tokens and 50,000 characters,
/// and counting bytes also keeps text in Chinese or Japanese, at up to a token a character,
/// below that.
const MAX_RESULT_BYTES: usize = 40_000;
/// Room for what a result has besides its rows.
const ENVELOPE_BYTES: usize = 500;

/// What is wrong with the arguments repeats them, whatever their length.
const MISTAKE_CHARS: usize = 500;

/// Whose library a call is about.
pub struct Caller {
    pub app: AppState,
    pub user: Uuid,
}

/// What a tool does to the library, as clients want to know before they allow it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Effect {
    Reads,
    /// Everything that was there stays as it was.
    Adds,
    Changes,
}

trait Tool: DeserializeOwned + PartialSchema + Send + 'static {
    const NAME: &'static str;
    const TITLE: &'static str;
    const DESCRIPTION: &'static str;
    const EFFECT: Effect;
    /// It makes the server fetch an address from the web.
    const FETCHES: bool = false;

    /// The result as the text the model reads.
    fn run(self, caller: Caller) -> impl Future<Output = Result<String>> + Send;
}

pub struct Entry {
    pub name: &'static str,
    title: &'static str,
    description: &'static str,
    effect: Effect,
    fetches: bool,
    schema: fn() -> Value,
    run: fn(Caller, Value) -> BoxFuture<'static, Result<String>>,
}

impl Entry {
    const fn of<T: Tool>() -> Self {
        Self {
            name: T::NAME,
            title: T::TITLE,
            description: T::DESCRIPTION,
            effect: T::EFFECT,
            fetches: T::FETCHES,
            schema: || {
                let mut schema = serde_json::to_value(T::schema())
                    .unwrap_or_else(|err| unreachable!("a schema serializes: {err}"));
                join_inlined(&mut schema);
                schema
            },
            run: |caller, arguments| {
                Box::pin(async move {
                    let tool: T = serde_json::from_value(arguments).map_err(|err| {
                        let what = cut(&err.to_string(), MISTAKE_CHARS);
                        Error::invalid(format!("the arguments are wrong: {what}"))
                    })?;
                    tool.run(caller).await
                })
            },
        }
    }

    pub fn writes(&self) -> bool {
        self.effect != Effect::Reads
    }

    pub async fn call(&self, caller: Caller, arguments: Value) -> Result<String> {
        (self.run)(caller, arguments).await
    }

    fn describe(&self) -> Value {
        json!({
            "name": self.name,
            "title": self.title,
            "description": self.description,
            "inputSchema": (self.schema)(),
            "annotations": {
                "readOnlyHint": !self.writes(),
                "destructiveHint": self.effect == Effect::Changes,
                "idempotentHint": true,
                "openWorldHint": self.fetches,
            },
        })
    }
}

/// utoipa describes a field of an enum type in two halves, the enum and then an object that has
/// only the words. A client that takes both literally finds no value that is allowed.
fn join_inlined(schema: &mut Value) {
    let Some(properties) = schema["properties"].as_object_mut() else {
        return;
    };
    for property in properties.values_mut() {
        if let Some(Value::Array(halves)) = property.get_mut("allOf").map(Value::take) {
            let halves = halves.into_iter().rev().filter_map(|half| match half {
                Value::Object(half) => Some(half),
                _ => None,
            });
            *property = Value::Object(halves.flatten().collect());
        }
    }
}

const TOOLS: &[Entry] = &[
    Entry::of::<library::SearchLibrary>(),
    Entry::of::<library::ListArticles>(),
    Entry::of::<library::ReadArticle>(),
    Entry::of::<library::ListHighlights>(),
    Entry::of::<library::ListFeeds>(),
    Entry::of::<changes::UpdateArticles>(),
    Entry::of::<changes::AddHighlight>(),
    Entry::of::<changes::AnnotateHighlight>(),
    Entry::of::<changes::SaveArticle>(),
    Entry::of::<changes::FollowFeed>(),
];

pub fn find(name: &str) -> Option<&'static Entry> {
    TOOLS.iter().find(|tool| tool.name == name)
}

/// The tools this token may use, always in the same order.
pub fn describe_for(read_only: bool) -> Vec<Value> {
    TOOLS
        .iter()
        .filter(|tool| !(read_only && tool.writes()))
        .map(Entry::describe)
        .collect()
}

fn text(result: &impl Serialize) -> Result<String> {
    serde_json::to_string(result).map_err(|err| Error::internal(err.to_string()))
}

/// The first of `rows` that fit in one result, at least one, and whether some were left out.
fn that_fit<T: Serialize>(mut rows: Vec<T>) -> Result<(Vec<T>, bool)> {
    let mut left = MAX_RESULT_BYTES - ENVELOPE_BYTES;
    let mut fit = 0;
    for row in &rows {
        let size = text(row)?.len() + 1;
        if size > left && fit > 0 {
            break;
        }
        left = left.saturating_sub(size);
        fit += 1;
    }
    let cut = fit < rows.len();
    rows.truncate(fit);
    Ok((rows, cut))
}

/// The start of a text, saying how much is missing.
fn cut(text: &str, max_chars: usize) -> String {
    let Some((at, _)) = text.char_indices().nth(max_chars) else {
        return text.to_owned();
    };
    let missing = text[at..].chars().count();
    format!("{}\u{2026} [{missing} more characters]", &text[..at])
}

fn date(at: Millis) -> String {
    jiff::Timestamp::from_millisecond(at)
        .map(|at| at.strftime("%Y-%m-%dT%H:%M:%SZ").to_string())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_stop_before_the_limit_but_one_always_comes() {
        let row = "x".repeat(9_998);
        let (rows, cut) = that_fit(vec![row.clone(); 3]).expect("rows");
        assert_eq!((rows.len(), cut), (3, false));
        let (rows, cut) = that_fit(vec![row.clone(); 9]).expect("rows");
        assert_eq!((rows.len(), cut), (3, true));
        assert!(text(&rows).expect("text").len() + ENVELOPE_BYTES <= MAX_RESULT_BYTES);
        let (rows, cut) = that_fit(vec!["x".repeat(90_000), row]).expect("rows");
        assert_eq!((rows.len(), cut), (1, true));
        assert_eq!(that_fit(Vec::<u8>::new()).expect("rows"), (vec![], false));
    }

    #[test]
    fn a_cut_text_ends_on_a_character_and_says_so() {
        assert_eq!(cut("h\u{e9}llo", 5), "h\u{e9}llo");
        assert_eq!(cut("h\u{e9}llo", 2), "h\u{e9}\u{2026} [3 more characters]");
    }

    #[test]
    fn a_date_is_written_out() {
        assert_eq!(date(1_798_000_000_999), "2026-12-23T04:26:40Z");
    }

    /// Clients refuse a tool with a longer name, and Claude Code cuts a longer description.
    #[test]
    fn every_tool_is_described_the_way_clients_need() {
        for tool in describe_for(false) {
            let name = tool["name"].as_str().expect("a name");
            assert!(name.len() <= 64, "{name}");
            assert!(name.chars().all(|c| c.is_ascii_lowercase() || c == '_'));
            let description = tool["description"].as_str().expect("a description");
            assert!((20..2048).contains(&description.len()), "{name}");
            let schema = &tool["inputSchema"];
            assert_eq!(schema["type"], "object", "{name}");
            assert_eq!(schema["additionalProperties"], false, "{name}");
            assert!(!schema.to_string().contains("$ref"), "{name}: {schema}");
            for (field, property) in schema["properties"].as_object().expect("properties") {
                assert!(property["type"].is_string(), "{name}.{field}: {property}");
                assert!(
                    property["description"].is_string(),
                    "{name}.{field}: {property}"
                );
            }
        }
    }
}
