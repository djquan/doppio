//! Enums stored as TEXT, mapped in one place.

use crate::api::types::{
    ContentState, DocumentKind, DocumentSource, HighlightColor, HighlightSource, Location,
};
use crate::files::FileKind;

pub trait Text: Sized + Copy {
    /// Every value, as in the table that lists them.
    #[cfg(test)]
    const ALL: &'static [&'static str];
    fn as_str(self) -> &'static str;
    fn parse(text: &str) -> Option<Self>;
}

macro_rules! text_enum {
    ($ty:ty { $($variant:ident => $text:literal),+ $(,)? }) => {
        impl Text for $ty {
            #[cfg(test)]
            const ALL: &'static [&'static str] = &[$($text),+];
            fn as_str(self) -> &'static str {
                match self { $(Self::$variant => $text),+ }
            }
            fn parse(text: &str) -> Option<Self> {
                match text { $($text => Some(Self::$variant),)+ _ => None }
            }
        }
    };
}

text_enum!(DocumentKind { Article => "article", Book => "book", Pdf => "pdf" });
text_enum!(FileKind { Pdf => "pdf", Epub => "epub" });
text_enum!(DocumentSource { Feed => "feed", Saved => "saved", Kindle => "kindle", File => "file", Newsletter => "newsletter" });
text_enum!(Location { Feed => "feed", Inbox => "inbox", Later => "later", Archive => "archive" });
text_enum!(ContentState { Pending => "pending", Ready => "ready", Failed => "failed", None => "none" });
text_enum!(HighlightColor { Yellow => "yellow", Green => "green", Blue => "blue", Pink => "pink" });
text_enum!(HighlightSource { Doppio => "doppio", Kindle => "kindle" });

pub(super) fn enum_col<T: Text>(row: &rusqlite::Row<'_>, index: usize) -> rusqlite::Result<T> {
    let text: String = row.get(index)?;
    T::parse(&text).ok_or_else(|| conversion_error(index, format!("unknown value {text:?}")))
}

pub(super) fn uuid_col(row: &rusqlite::Row<'_>, index: usize) -> rusqlite::Result<uuid::Uuid> {
    let text: String = row.get(index)?;
    uuid::Uuid::parse_str(&text).map_err(|err| conversion_error(index, err.to_string()))
}

pub(super) fn opt_uuid_col(
    row: &rusqlite::Row<'_>,
    index: usize,
) -> rusqlite::Result<Option<uuid::Uuid>> {
    let text: Option<String> = row.get(index)?;
    text.map(|text| {
        uuid::Uuid::parse_str(&text).map_err(|err| conversion_error(index, err.to_string()))
    })
    .transpose()
}

pub(super) fn tags_col(row: &rusqlite::Row<'_>, index: usize) -> rusqlite::Result<Vec<String>> {
    let text: String = row.get(index)?;
    serde_json::from_str(&text).map_err(|err| conversion_error(index, err.to_string()))
}

pub(super) fn tags_json(tags: &[String]) -> String {
    serde_json::to_string(tags).unwrap_or_else(|_| "[]".to_owned())
}

fn conversion_error(index: usize, message: String) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(index, rusqlite::types::Type::Text, message.into())
}

/// A keyset position: the sort column and the id of the last row of a page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Keyset {
    pub at: i64,
    pub id: String,
}

pub struct Page<T> {
    pub items: Vec<T>,
    pub next: Option<Keyset>,
}

/// The values of a statement built in pieces, numbered as they are added.
#[derive(Default)]
pub struct Binds(pub Vec<rusqlite::types::Value>);

impl Binds {
    pub fn push(&mut self, value: impl Into<rusqlite::types::Value>) -> String {
        self.0.push(value.into());
        format!("?{}", self.0.len())
    }
}
