//! From a page or a feed entry to a safe body and its canonical text.

use url::Url;

/// Turns the address of an image into the address a client should load.
pub trait ImageRewriter {
    fn rewrite(&self, image: &Url) -> String;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Body {
    /// Sanitized, with absolute links and rewritten images.
    pub html: String,
    /// What `textContent` gives for `html` in a browser.
    pub text: String,
    pub word_count: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Article {
    pub title: Option<String>,
    pub author: Option<String>,
    pub site_name: Option<String>,
    pub image: Option<Url>,
    pub published_at: Option<i64>,
    pub excerpt: String,
    pub body: Body,
}

/// The readable part of a whole page. `None` when there is no article in it.
pub fn extract(_page_html: &str, _page_url: &Url, _images: &dyn ImageRewriter) -> Option<Article> {
    todo!()
}

/// A body that is already just the article, such as a feed entry's.
pub fn sanitize(_fragment: &str, _base: Option<&Url>, _images: &dyn ImageRewriter) -> Body {
    todo!()
}

/// The first words of a text, for a list row.
pub fn excerpt(_text: &str) -> String {
    todo!()
}
