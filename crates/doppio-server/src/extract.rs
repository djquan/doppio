//! Everything fetched is untrusted. This turns it into sanitized bodies, on threads of their
//! own so hostile input cannot hold up the runtime or the database.

use std::collections::HashMap;
use std::sync::Arc;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use doppio_ingest::article::{self, ImageRewriter};
use doppio_ingest::feed::{self, Feed, FeedError};
use hmac::{Hmac, KeyInit, Mac};
use sha2::{Digest, Sha256};
use tokio::sync::Semaphore;
use url::Url;

use crate::api::PREFIX;
use crate::fetch::normalize_url;
use crate::store::{PageBody, PreparedEntry};

/// Concurrent extractions. One takes up to about 7 seconds of one core on a hostile 5 MB page.
const EXTRACTORS: usize = 2;
/// A feed body shorter than this is a teaser.
const TEASER_CHARS: usize = 500;
const TEASER_TAIL_CHARS: usize = 120;
const READ_MORE: &[&str] = &[
    "read more",
    "read the rest",
    "read full",
    "read on",
    "continue reading",
    "continue to read",
    "keep reading",
    "full story",
    "full article",
    "full post",
    "view original",
    "view the original",
    "see more",
    "weiterlesen",
    "lire la suite",
    "leer m\u{e1}s",
];

#[derive(Clone)]
pub struct SignedImages {
    key: Arc<[u8; 32]>,
}

impl SignedImages {
    pub fn new(key: [u8; 32]) -> Self {
        Self { key: Arc::new(key) }
    }

    fn mac(&self, address: &str) -> Hmac<Sha256> {
        // A 32-byte key is always accepted.
        let mut mac = <Hmac<Sha256> as KeyInit>::new_from_slice(self.key.as_slice())
            .unwrap_or_else(|_| unreachable!("HMAC takes keys of any length"));
        mac.update(address.as_bytes());
        mac
    }

    pub fn sign(&self, address: &str) -> String {
        URL_SAFE_NO_PAD.encode(self.mac(address).finalize().into_bytes())
    }

    pub fn verify(&self, address: &str, signature: &str) -> bool {
        URL_SAFE_NO_PAD
            .decode(signature)
            .is_ok_and(|given| self.mac(address).verify_slice(&given).is_ok())
    }
}

impl ImageRewriter for SignedImages {
    fn rewrite(&self, image: &Url) -> String {
        let address = image.as_str();
        format!(
            "{PREFIX}/images/{}/{}",
            self.sign(address),
            encode_segment(address)
        )
    }
}

/// Percent-encodes everything but unreserved characters, so an address is one path segment.
fn encode_segment(text: &str) -> String {
    let mut out = String::with_capacity(text.len() * 2);
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

#[derive(Clone)]
pub struct Extractor {
    gate: Arc<Semaphore>,
    images: SignedImages,
}

impl Extractor {
    pub fn new(images: SignedImages) -> Self {
        Self {
            gate: Arc::new(Semaphore::new(EXTRACTORS)),
            images,
        }
    }

    pub fn images(&self) -> &SignedImages {
        &self.images
    }

    /// Runs `work` on a blocking thread once one of the few permits is free. `None` if the
    /// work panicked.
    async fn blocking<T: Send + 'static>(
        &self,
        work: impl FnOnce(&SignedImages) -> T + Send + 'static,
    ) -> Option<T> {
        let permit = Arc::clone(&self.gate).acquire_owned().await.ok()?;
        let images = self.images.clone();
        tokio::task::spawn_blocking(move || {
            let _permit = permit;
            work(&images)
        })
        .await
        .ok()
    }

    /// The article in a whole page, or `None` when there is none.
    pub async fn page(&self, html: String, url: Url) -> Option<PageBody> {
        self.blocking(move |images| {
            let article = article::extract(&html, &url, images)?;
            Some(PageBody {
                title: article.title,
                author: article.author,
                site_name: article.site_name,
                image_url: article.image.as_ref().map(|image| images.rewrite(image)),
                published_at: article.published_at,
                excerpt: article.excerpt,
                html: article.body.html,
                text: article.body.text,
                word_count: to_i64(article.body.word_count),
            })
        })
        .await
        .flatten()
    }

    /// A body that is already just the readable part, such as what a client sends or a stub.
    pub async fn fragment(&self, html: String, base: Option<Url>) -> Option<PageBody> {
        self.blocking(move |images| {
            let body = article::sanitize(&html, base.as_ref(), images);
            Some(PageBody {
                title: None,
                author: None,
                site_name: None,
                image_url: None,
                published_at: None,
                excerpt: article::excerpt_of(&body),
                html: body.html,
                text: body.text,
                word_count: to_i64(body.word_count),
            })
        })
        .await
        .flatten()
    }

    pub async fn parse_feed(&self, bytes: Vec<u8>, url: Url) -> Result<Feed, FeedError> {
        self.blocking(move |_| feed::parse(&bytes, &url))
            .await
            .unwrap_or_else(|| {
                Err(FeedError::Malformed(
                    "the feed could not be processed".into(),
                ))
            })
    }

    /// Sanitizes the entries that are new or changed, and leaves the rest out: an entry whose
    /// fingerprint is already stored costs nothing.
    pub async fn prepare_entries(
        &self,
        feed: Feed,
        known: HashMap<String, Vec<u8>>,
    ) -> Option<(Option<String>, Option<String>, Vec<PreparedEntry>)> {
        self.blocking(move |images| {
            let mut prepared = Vec::new();
            for entry in &feed.entries {
                let fingerprint = fingerprint(entry);
                if known.get(&entry.guid) == Some(&fingerprint) {
                    continue;
                }
                prepared.push(prepare_entry(entry, fingerprint, images));
            }
            (
                feed.title.clone(),
                feed.site_url.as_ref().map(Url::to_string),
                prepared,
            )
        })
        .await
    }
}

fn to_i64(count: usize) -> i64 {
    i64::try_from(count).unwrap_or(i64::MAX)
}

fn fingerprint(entry: &feed::Entry) -> Vec<u8> {
    let mut hash = Sha256::new();
    for part in [
        entry.guid.as_str(),
        entry.url.as_ref().map_or("", Url::as_str),
        entry.title.as_str(),
        entry.author.as_deref().unwrap_or(""),
        entry.image.as_ref().map_or("", Url::as_str),
        entry.html.as_str(),
    ] {
        hash.update(part.as_bytes());
        hash.update([0]);
    }
    hash.update(entry.published_at.unwrap_or(0).to_le_bytes());
    hash.finalize().to_vec()
}

fn prepare_entry(
    entry: &feed::Entry,
    fingerprint: Vec<u8>,
    images: &SignedImages,
) -> PreparedEntry {
    let body = article::sanitize(&entry.html, entry.url.as_ref(), images);
    let url = entry
        .url
        .as_ref()
        .and_then(|url| normalize_url(url.as_str()))
        .map(String::from);
    let teaser = url.is_some() && is_teaser(&body.text);
    PreparedEntry {
        guid: entry.guid.clone(),
        fingerprint,
        url,
        title: entry.title.clone(),
        author: entry.author.clone(),
        image_url: entry.image.as_ref().map(|image| images.rewrite(image)),
        published_at: entry.published_at,
        excerpt: article::excerpt_of(&body),
        html: body.html,
        text: body.text,
        word_count: to_i64(body.word_count),
        teaser,
    }
}

/// Whether a feed entry's body is only a lead-in to the page. It is when the text is short
/// (under 500 characters), or when it ends with an ellipsis or with a "read more" style
/// phrase in its last 120 characters.
pub fn is_teaser(text: &str) -> bool {
    let trimmed = text.trim();
    if trimmed.chars().count() < TEASER_CHARS {
        return true;
    }
    let tail: String = {
        let chars: Vec<char> = trimmed.chars().collect();
        chars[chars.len().saturating_sub(TEASER_TAIL_CHARS)..]
            .iter()
            .collect()
    };
    let tail = tail.to_lowercase();
    let tail = tail
        .trim_end_matches(|c: char| c.is_whitespace() || matches!(c, ']' | ')' | '>' | '\u{bb}'));
    tail.ends_with('\u{2026}')
        || tail.ends_with("...")
        || tail.ends_with("[\u{2026}")
        || READ_MORE.iter().any(|phrase| tail.contains(phrase))
}

/// What a saved page shows when it could not be fetched and no body was ever sent.
pub fn unreadable_page_html(url: &Url) -> String {
    let address = url
        .as_str()
        .replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;");
    format!(
        "<p>Doppio could not read this page. <a href=\"{address}\">Open the original page</a>.</p>"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_text_ellipses_and_read_more_links_are_teasers() {
        assert!(is_teaser("A short summary of a long post."));
        let long = "word ".repeat(200);
        assert!(!is_teaser(&long));
        assert!(is_teaser(&format!("{long} and then it went on\u{2026}")));
        assert!(is_teaser(&format!("{long} and then it went on...")));
        assert!(is_teaser(&format!("{long} Continue reading \u{bb}")));
        assert!(is_teaser(&format!("{long} [Read more]")));
        assert!(!is_teaser(&format!(
            "{long} I like to read more books.\n{long}"
        )));
    }

    #[test]
    fn a_signature_verifies_only_for_its_own_address_and_key() {
        let one = SignedImages::new([1; 32]);
        let two = SignedImages::new([2; 32]);
        let sig = one.sign("https://a.test/i.png");
        assert!(one.verify("https://a.test/i.png", &sig));
        assert!(!one.verify("https://a.test/j.png", &sig));
        assert!(!two.verify("https://a.test/i.png", &sig));
        assert!(!one.verify("https://a.test/i.png", "not-base64!"));
    }

    #[test]
    fn a_rewritten_image_is_one_path_segment() {
        let images = SignedImages::new([3; 32]);
        let url = Url::parse("https://a.test/dir/i.png?w=1&h=2").expect("a url");
        let path = images.rewrite(&url);
        let tail = path
            .strip_prefix("/api/v1/images/")
            .expect("under the images route");
        assert_eq!(tail.matches('/').count(), 1, "{path}");
    }
}
