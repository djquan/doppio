//! Subscription lists.

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outline {
    /// As written in the file. The caller decides whether it is a usable URL.
    pub feed_url: String,
    pub site_url: Option<String>,
    pub title: Option<String>,
    /// The nearest enclosing outline.
    pub folder: Option<String>,
}

#[derive(Debug, thiserror::Error)]
#[error("this is not an OPML file: {0}")]
pub struct OpmlError(pub String);

pub fn parse(_xml: &str) -> Result<Vec<Outline>, OpmlError> {
    todo!()
}

pub fn write(_title: &str, _outlines: &[Outline]) -> String {
    todo!()
}
