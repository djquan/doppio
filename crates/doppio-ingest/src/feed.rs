//! RSS, Atom and JSON Feed.

use url::Url;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Feed {
    pub title: Option<String>,
    pub site_url: Option<Url>,
    pub entries: Vec<Entry>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// Stable across polls: the feed's own id, or else the link, or else a digest of the title and date.
    pub guid: String,
    pub url: Option<Url>,
    pub title: String,
    pub author: Option<String>,
    pub image: Option<Url>,
    pub published_at: Option<i64>,
    /// The fullest body the feed sent. Not sanitized.
    pub html: String,
}

#[derive(Debug, thiserror::Error)]
pub enum FeedError {
    #[error("this is a web page, not a feed")]
    IsHtml,
    #[error("the feed could not be read: {0}")]
    Malformed(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FeedLink {
    pub url: Url,
    pub title: Option<String>,
}

pub fn parse(_bytes: &[u8], _feed_url: &Url) -> Result<Feed, FeedError> {
    todo!()
}

/// The feeds a page announces, in its order.
pub fn discover(_page_html: &str, _page_url: &Url) -> Vec<FeedLink> {
    todo!()
}
