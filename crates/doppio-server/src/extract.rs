//! Everything fetched is untrusted. This turns it into sanitized bodies, a few at a time, each
//! in a process of its own.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use doppio_ingest::article::{self, ImageRewriter};
use doppio_ingest::charset::feed_bytes;
use doppio_ingest::epub::{self, EpubError};
use doppio_ingest::feed::{self, FeedError};
use doppio_ingest::mail;
use doppio_ingest::opml::{self, OpmlError, Outline};
use doppio_ingest::pdf::{self, FigurePlace, PdfError};
use hmac::{Hmac, KeyInit, Mac};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::sync::Semaphore;
use url::Url;

use crate::api::PREFIX;
use crate::fetch::{Fetched, page_url};
use crate::files::{FileImage, FileKind, Shown};
use crate::parser::{self, MARKUP, PICTURE, Parser, WHOLE_FILE};
use crate::store::{PageBody, PreparedEntry, PreparedMail};

/// Concurrent extractions. Each may use a core and the memory a parser is allowed.
const EXTRACTORS: usize = 2;
/// All the sanitized HTML of one page, feed or mail: twice what may be fetched. A short link can
/// become a long address, so a small document can ask for far more.
const MAX_HTML_BYTES: usize = 10 * 1024 * 1024;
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

    /// Where this server serves the image at `address`.
    pub fn path(&self, address: &str) -> String {
        format!(
            "{PREFIX}/images/{}/{}",
            self.sign(address),
            encode_segment(address)
        )
    }

    pub fn verify(&self, address: &str, signature: &str) -> bool {
        URL_SAFE_NO_PAD
            .decode(signature)
            .is_ok_and(|given| self.mac(address).verify_slice(&given).is_ok())
    }
}

impl ImageRewriter for SignedImages {
    fn rewrite(&self, image: &Url) -> String {
        self.path(image.as_str())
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

/// Why an address does not work as a feed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum NotAFeed {
    WebPage,
    Unreadable,
}

impl From<FeedError> for NotAFeed {
    fn from(err: FeedError) -> Self {
        match err {
            FeedError::IsHtml => Self::WebPage,
            FeedError::Malformed(_) => Self::Unreadable,
        }
    }
}

/// What became of a page.
pub enum PageAnswer {
    Article(PageBody),
    NoArticle,
    /// The parser was stopped or could not start. That can be the page's fault or a busy machine's.
    NoAnswer,
}

/// What became of a mail.
pub enum MailAnswer {
    Mail(Box<PreparedMail>),
    /// There is nothing to read in it, or it cannot be read.
    Nothing,
    /// The parser does not work at the moment, so this says nothing about the mail.
    NoAnswer,
}

/// Why a file cannot be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum FileProblem {
    Protected,
    TooLarge,
    Unreadable,
}

/// What a file says.
#[derive(Debug, Serialize, Deserialize)]
pub struct FileText {
    pub body: PageBody,
    /// Where the text of a PDF is on its pages.
    pub pages: Option<Vec<pdf::Page>>,
}

/// A feed with the entries that are new or changed.
#[derive(Debug, Serialize, Deserialize)]
pub struct PreparedFeed {
    /// The bodies were read too. If not, the feed must be asked for again in full, so its
    /// validators must not be stored.
    pub complete: bool,
    pub title: Option<String>,
    pub site_url: Option<String>,
    /// Of every entry the feed has, unlike `entries`, which leaves out unchanged ones.
    pub guids: HashSet<String>,
    pub entries: Vec<PreparedEntry>,
}

/// A feed that a page announces.
#[derive(Debug, Serialize, Deserialize)]
pub struct FeedLink {
    pub url: Url,
    pub title: Option<String>,
}

#[derive(Serialize, Deserialize)]
enum Job {
    Page {
        url: Url,
    },
    Fragment {
        base: Option<Url>,
    },
    Paragraphs,
    Opml,
    Feed {
        url: Url,
        content_type: Option<String>,
        /// The fingerprints of the entries that are stored. An unchanged entry costs nothing.
        known: HashMap<String, Vec<u8>>,
        bodies: bool,
    },
    FeedTitle {
        url: Url,
        content_type: Option<String>,
    },
    FeedLinks {
        url: Url,
    },
    Mail {
        /// Leave its HTML alone, because that is what the parser fails at.
        text_only: bool,
        include_images: bool,
    },
    File {
        path: PathBuf,
        kind: FileKind,
        sha256: String,
    },
    /// Answered with the picture itself, or with nothing if there is none.
    Picture {
        path: PathBuf,
        shown: Shown,
    },
}

#[derive(Serialize, Deserialize)]
struct Order {
    image_key: [u8; 32],
    job: Job,
}

/// What the parser process does.
pub fn answer_one() -> std::io::Result<()> {
    parser::answer_one(|order: Order, input| {
        let images = SignedImages::new(order.image_key);
        let html = || String::from_utf8_lossy(input);
        let answer = match order.job {
            Job::Page { url } => {
                let page = page(&html(), &url, &images);
                within_bounds(page.iter().map(|page| &page.html))?;
                serde_json::to_vec(&page)
            }
            Job::Fragment { base } => {
                let body = fragment(&html(), base.as_ref(), &images);
                within_bounds([&body.html])?;
                serde_json::to_vec(&body)
            }
            Job::Paragraphs => serde_json::to_vec(&article::paragraphs(&html())),
            Job::Opml => serde_json::to_vec(&opml::parse(&html())),
            Job::Feed {
                url,
                content_type,
                known,
                bodies,
            } => {
                let input = feed_bytes(input, content_type.as_deref());
                let feed = prepare_feed(&input, &url, &known, bodies, &images);
                let entries = feed.iter().flat_map(|feed| &feed.entries);
                within_bounds(entries.map(|entry| &entry.html))?;
                serde_json::to_vec(&feed)
            }
            Job::FeedTitle { url, content_type } => serde_json::to_vec(
                &feed::parse_headlines(&feed_bytes(input, content_type.as_deref()), &url)
                    .map(|feed| feed.title)
                    .map_err(NotAFeed::from),
            ),
            Job::FeedLinks { url } => {
                let links: Vec<FeedLink> = feed::discover(&html(), &url)
                    .into_iter()
                    .map(|link| FeedLink {
                        url: link.url,
                        title: link.title,
                    })
                    .collect();
                serde_json::to_vec(&links)
            }
            Job::Mail {
                text_only,
                include_images,
            } => {
                let mail = prepare_mail(input, text_only, include_images, &images);
                within_bounds(mail.iter().map(|mail| &mail.entry.html))?;
                serde_json::to_vec(&mail)
            }
            Job::File { path, kind, sha256 } => {
                serde_json::to_vec(&file(&std::fs::read(path)?, kind, &sha256, &images))
            }
            Job::Picture { path, shown } => {
                let bytes = std::fs::read(path)?;
                return Ok(match shown {
                    Shown::Page { place, pixels } => pdf::draw(&bytes, &place, pixels),
                    Shown::Picture(url) => epub::picture(&bytes, &url),
                }
                .unwrap_or_default());
            }
        };
        Ok(answer?)
    })
}

fn within_bounds<'a>(bodies: impl IntoIterator<Item = &'a String>) -> std::io::Result<()> {
    let total: usize = bodies.into_iter().map(String::len).sum();
    if total > MAX_HTML_BYTES {
        return Err(std::io::ErrorKind::FileTooLarge.into());
    }
    Ok(())
}

#[derive(Clone)]
pub struct Extractor {
    gate: Arc<Semaphore>,
    /// A whole file takes long, so it does not hold up pages.
    files: Arc<Semaphore>,
    /// Somebody is looking at these.
    pictures: Arc<Semaphore>,
    parser: Parser,
    images: SignedImages,
    newsletter_images: bool,
}

impl Extractor {
    pub fn new(images: SignedImages, parser: Parser, newsletter_images: bool) -> Self {
        Self {
            gate: Arc::new(Semaphore::new(EXTRACTORS)),
            files: Arc::new(Semaphore::new(1)),
            pictures: Arc::new(Semaphore::new(EXTRACTORS)),
            parser,
            images,
            newsletter_images,
        }
    }

    pub fn images(&self) -> &SignedImages {
        &self.images
    }

    async fn run<T: DeserializeOwned>(&self, job: Job, input: &[u8]) -> Option<T> {
        let _permit = self.gate.acquire().await.ok()?;
        self.parser.run(&self.order(job), input, MARKUP).await
    }

    fn order(&self, job: Job) -> Order {
        Order {
            image_key: *self.images.key,
            job,
        }
    }

    /// The text of a stored file. `None` if the parser was stopped or could not start.
    pub async fn file(
        &self,
        path: PathBuf,
        kind: FileKind,
        sha256: String,
    ) -> Option<Result<FileText, FileProblem>> {
        let _permit = self.files.acquire().await.ok()?;
        let order = self.order(Job::File { path, kind, sha256 });
        self.parser.run(&order, &[], WHOLE_FILE).await
    }

    /// A picture out of a stored file. It is empty if there is none, and `None` if the parser was
    /// stopped or could not start.
    pub async fn picture(&self, path: PathBuf, shown: Shown) -> Option<Vec<u8>> {
        let _permit = self.pictures.acquire().await.ok()?;
        let order = self.order(Job::Picture { path, shown });
        self.parser.run_bytes(&order, &[], PICTURE).await
    }

    /// The article in a whole page.
    pub async fn page(&self, html: &str, url: Url) -> PageAnswer {
        match self.run(Job::Page { url }, html.as_bytes()).await {
            Some(Some(body)) => PageAnswer::Article(body),
            Some(None) => PageAnswer::NoArticle,
            None => PageAnswer::NoAnswer,
        }
    }

    /// A body that is already just the readable part, such as what a client sends or a stub.
    pub async fn fragment(&self, html: &str, base: Option<Url>) -> Option<PageBody> {
        self.run(Job::Fragment { base }, html.as_bytes()).await
    }

    /// The text of a stored body, with its blocks kept apart.
    pub async fn paragraphs(&self, html: &str) -> Option<String> {
        self.run(Job::Paragraphs, html.as_bytes()).await
    }

    /// The feeds in a subscription list. `None` if the parser was stopped or could not start.
    pub async fn opml(&self, xml: &str) -> Option<Result<Vec<Outline>, OpmlError>> {
        self.run(Job::Opml, xml.as_bytes()).await
    }

    /// The feed, with its entries that are not in `known`. If the parser gives no answer, only
    /// entries that have no stored body come, without one, and the pages they link to are
    /// fetched instead.
    pub async fn feed(
        &self,
        fetched: &Fetched,
        known: HashMap<String, Vec<u8>>,
    ) -> Result<PreparedFeed, NotAFeed> {
        let bytes = &fetched.body;
        let job = |bodies, known| Job::Feed {
            url: fetched.url.clone(),
            content_type: fetched.content_type.clone(),
            known,
            bodies,
        };
        if let Some(answer) = self.run(job(true, known.clone()), bytes).await {
            return answer;
        }
        self.run(job(false, known), bytes)
            .await
            .unwrap_or(Err(NotAFeed::Unreadable))
    }

    /// The title of the feed, if this is one.
    pub async fn feed_title(&self, fetched: &Fetched) -> Result<Option<String>, NotAFeed> {
        let job = Job::FeedTitle {
            url: fetched.url.clone(),
            content_type: fetched.content_type.clone(),
        };
        self.run(job, &fetched.body)
            .await
            .unwrap_or(Err(NotAFeed::Unreadable))
    }

    /// The feeds a page announces.
    pub async fn feed_links(&self, html: &str, url: Url) -> Vec<FeedLink> {
        self.run(Job::FeedLinks { url }, html.as_bytes())
            .await
            .unwrap_or_default()
    }

    /// A mail as it was sent. If the parser gives no answer, the text in it is read instead.
    pub async fn mail(&self, raw: &[u8]) -> MailAnswer {
        for text_only in [false, true] {
            let job = Job::Mail {
                text_only,
                include_images: self.newsletter_images,
            };
            let answer: Option<Option<PreparedMail>> = self.run(job, raw).await;
            match answer {
                Some(Some(mail)) => return MailAnswer::Mail(Box::new(mail)),
                Some(None) if !text_only => return MailAnswer::Nothing,
                _ => {}
            }
        }
        if self.paragraphs("").await.is_some() {
            MailAnswer::Nothing
        } else {
            MailAnswer::NoAnswer
        }
    }
}

fn page(html: &str, url: &Url, images: &SignedImages) -> Option<PageBody> {
    let article = article::extract(html, url, images)?;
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
}

/// How wide a picture is that takes the whole width of its page.
const PAGE_PIXELS: f64 = 1800.0;
const COVER_PIXELS: u16 = 600;

fn file(
    bytes: &[u8],
    kind: FileKind,
    sha256: &str,
    images: &SignedImages,
) -> Result<FileText, FileProblem> {
    match kind {
        FileKind::Pdf => {
            let figure = |place: &FigurePlace| {
                let pixels = (place.width * PAGE_PIXELS).clamp(300.0, PAGE_PIXELS);
                images.path(&FileImage::part(sha256, *place, pixels as u16).address())
            };
            let read = pdf::read(bytes, &figure).map_err(|err| match err {
                PdfError::Protected => FileProblem::Protected,
                PdfError::Unreadable => FileProblem::Unreadable,
            })?;
            let cover = FileImage::page(sha256, 1, COVER_PIXELS);
            Ok(FileText {
                body: PageBody {
                    title: read.title,
                    author: read.author,
                    site_name: None,
                    image_url: Some(images.path(&cover.address())),
                    published_at: read.published_at,
                    excerpt: read.excerpt,
                    html: read.body.html,
                    text: read.body.text,
                    word_count: to_i64(read.body.word_count),
                },
                pages: Some(read.pages),
            })
        }
        FileKind::Epub => {
            let pictures = BookPictures { sha256, images };
            let read = epub::read(bytes, &pictures).map_err(|err| match err {
                EpubError::Protected => FileProblem::Protected,
                EpubError::TooLarge => FileProblem::TooLarge,
                EpubError::Unreadable => FileProblem::Unreadable,
            })?;
            Ok(FileText {
                body: PageBody {
                    title: read.title,
                    author: read.author,
                    site_name: read.publisher,
                    image_url: read.cover.map(|cover| pictures.rewrite(&cover)),
                    published_at: read.published_at,
                    excerpt: read.excerpt,
                    html: read.body.html,
                    text: read.body.text,
                    word_count: to_i64(read.body.word_count),
                },
                pages: None,
            })
        }
    }
}

struct BookPictures<'a> {
    sha256: &'a str,
    images: &'a SignedImages,
}

impl ImageRewriter for BookPictures<'_> {
    fn rewrite(&self, image: &Url) -> String {
        let image = FileImage {
            sha256: self.sha256.to_owned(),
            shown: Shown::Picture(image.clone()),
        };
        self.images.path(&image.address())
    }
}

fn fragment(html: &str, base: Option<&Url>, images: &SignedImages) -> PageBody {
    let body = article::sanitize(html, base, images);
    PageBody {
        title: None,
        author: None,
        site_name: None,
        image_url: None,
        published_at: None,
        excerpt: article::excerpt_of(&body),
        html: body.html,
        text: body.text,
        word_count: to_i64(body.word_count),
    }
}

fn prepare_feed(
    bytes: &[u8],
    url: &Url,
    known: &HashMap<String, Vec<u8>>,
    bodies: bool,
    images: &SignedImages,
) -> Result<PreparedFeed, NotAFeed> {
    let feed = if bodies {
        feed::parse(bytes, url)?
    } else {
        feed::parse_headlines(bytes, url)?
    };
    let entries = feed
        .entries
        .iter()
        .filter_map(|entry| {
            let fingerprint = fingerprint(entry);
            let stored = known.get(&entry.guid);
            let wanted = if bodies {
                stored != Some(&fingerprint)
            } else {
                stored.is_none_or(Vec::is_empty)
            };
            wanted.then(|| prepare_entry(entry, fingerprint, images))
        })
        .collect();
    Ok(PreparedFeed {
        complete: bodies,
        title: feed.title,
        site_url: feed.site_url.map(String::from),
        guids: feed.entries.into_iter().map(|entry| entry.guid).collect(),
        entries,
    })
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
        .and_then(|url| page_url(url.as_str()))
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

/// A longer `Message-ID` is not one, and would be stored with every mail.
const MAX_MESSAGE_ID_BYTES: usize = 500;

fn prepare_mail(
    raw: &[u8],
    text_only: bool,
    include_images: bool,
    images: &SignedImages,
) -> Option<PreparedMail> {
    let read = if text_only {
        mail::read_text
    } else if !include_images {
        mail::read_without_images
    } else {
        mail::read
    };
    let mail = read(raw, images)?;
    let hash = Sha256::digest(raw);
    Some(PreparedMail {
        sender: mail.sender.unwrap_or_default(),
        sender_name: mail.sender_name,
        entry: PreparedEntry {
            guid: mail
                .message_id
                .filter(|id| id.len() <= MAX_MESSAGE_ID_BYTES)
                .unwrap_or_else(|| format!("sha256:{}", URL_SAFE_NO_PAD.encode(hash))),
            fingerprint: hash.to_vec(),
            url: mail
                .url
                .and_then(|url| page_url(url.as_str()))
                .map(String::from),
            title: mail.title,
            author: None,
            image_url: None,
            published_at: mail.sent_at,
            excerpt: mail.excerpt,
            html: mail.body.html,
            text: mail.body.text,
            word_count: to_i64(mail.body.word_count),
            teaser: false,
        },
    })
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
