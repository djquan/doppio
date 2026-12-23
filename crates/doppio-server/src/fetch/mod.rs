//! The one way Doppio talks to the outside network, except for mail servers. Those are reached
//! through the same address check (`resolve`).
//!
//! A fetch allows only http and https, refuses an address that is not public, connects to the
//! address it checked, and checks again on every redirect. It caps decompressed size and total
//! time, keeps no cookies, and ignores proxy variables.

mod address;
mod normalize;

use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use futures_util::StreamExt;
use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use reqwest::header::{
    ACCEPT, ACCEPT_LANGUAGE, CACHE_CONTROL, CONTENT_ENCODING, CONTENT_TYPE, ETAG, HeaderMap,
    HeaderValue, IF_MODIFIED_SINCE, IF_NONE_MATCH, LAST_MODIFIED, LOCATION, RETRY_AFTER,
};
use url::{Host, Url};

use crate::files::FileKind;
pub use address::is_public;
pub use normalize::{normalize_url, origin_of, page_url};

const USER_AGENT: &str = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) \
    Chrome/131.0.0.0 Safari/537.36";
const ACCEPT_PAGE: &str = "text/html,application/xhtml+xml,application/xml;q=0.9,\
    application/rss+xml,application/atom+xml,application/json;q=0.8,*/*;q=0.7";
const ACCEPT_IMAGE: &str = "image/avif,image/webp,image/png,image/jpeg,image/gif,image/*;q=0.8";

#[derive(Debug, Clone)]
pub struct FetchLimits {
    /// Decompressed size of a page or a feed.
    pub page_bytes: usize,
    pub image_bytes: usize,
    /// A PDF or an EPUB behind a saved address, and the time to fetch it.
    pub file_bytes: usize,
    pub file_timeout: Duration,
    /// Everything, from the first connection to the last byte.
    pub timeout: Duration,
    pub max_redirects: usize,
}

impl Default for FetchLimits {
    fn default() -> Self {
        Self {
            page_bytes: 5 * 1024 * 1024,
            image_bytes: 10 * 1024 * 1024,
            file_bytes: 50 * 1024 * 1024,
            file_timeout: Duration::from_secs(60),
            timeout: Duration::from_secs(20),
            max_redirects: 5,
        }
    }
}

/// Which addresses a fetch may reach.
#[derive(Debug, Clone, Default)]
pub enum AddressPolicy {
    #[default]
    PublicOnly,
    /// `DOPPIO_ALLOW_PRIVATE_NETWORK`.
    AllowPrivate,
    /// Public addresses and the ones listed, so a test origin on loopback can send a redirect
    /// to a private address that is still refused.
    PublicOr(Vec<IpAddr>),
}

impl AddressPolicy {
    pub fn allows(&self, ip: IpAddr) -> bool {
        match self {
            Self::PublicOnly => is_public(ip),
            Self::AllowPrivate => true,
            Self::PublicOr(extra) => is_public(ip) || extra.contains(&ip),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A page or a feed.
    Page,
    /// What a person saved. It may be a file, and then it may be larger.
    Saved,
    Image,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct Conditional<'a> {
    pub etag: Option<&'a str>,
    pub last_modified: Option<&'a str>,
}

#[derive(Debug, Clone)]
pub struct Fetched {
    /// Where the last request went.
    pub url: Url,
    pub status: u16,
    /// Empty unless the status is 2xx.
    pub body: Vec<u8>,
    pub content_type: Option<String>,
    pub etag: Option<String>,
    pub last_modified: Option<String>,
    pub retry_after: Option<Duration>,
    pub max_age: Option<Duration>,
    /// The address every hop of the redirect chain said was permanent (301 or 308).
    pub moved_to: Option<Url>,
}

/// Why a fetch failed, in terms that hold no address, so it is safe to log and to show.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum FetchError {
    #[error("only http and https addresses are allowed")]
    Scheme,
    #[error("the address contains a username or password")]
    Credentials,
    #[error("the address is not valid")]
    BadUrl,
    #[error("the address belongs to a private network")]
    Blocked,
    #[error("the site's name could not be found")]
    NameNotFound,
    #[error("the site could not be reached")]
    Connect,
    #[error("the site took too long")]
    Timeout,
    #[error("the address redirects too many times")]
    Redirects,
    #[error("a redirect did not say where to go")]
    BadRedirect,
    #[error("the answer is larger than Doppio reads")]
    TooLarge,
    #[error("the connection broke before the answer was complete")]
    Interrupted,
    #[error("the answer could not be decompressed")]
    Undecodable,
}

impl FetchError {
    /// Another try later can help.
    pub fn is_transient(self) -> bool {
        matches!(
            self,
            Self::NameNotFound | Self::Connect | Self::Timeout | Self::Interrupted
        )
    }
}

/// Why no connection to a name is made.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    Blocked,
    NameNotFound,
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the address was refused")
    }
}

impl std::error::Error for Refusal {}

/// A name is refused if any one of its addresses is not allowed, because the connection may
/// use any of them.
fn vet(policy: &AddressPolicy, addrs: &[SocketAddr]) -> Result<(), Refusal> {
    if addrs.iter().any(|addr| !policy.allows(addr.ip())) {
        return Err(Refusal::Blocked);
    }
    Ok(())
}

/// Where to connect for `host`, a name or an address. The name is resolved once and refused if any
/// answer is not allowed. The connection must go to what this returns, which is what was checked.
pub async fn resolve(
    policy: &AddressPolicy,
    host: &str,
    port: u16,
) -> Result<Vec<SocketAddr>, Refusal> {
    let addrs: Vec<SocketAddr> = tokio::net::lookup_host((host, port))
        .await
        .map_err(|_| Refusal::NameNotFound)?
        .collect();
    if addrs.is_empty() {
        return Err(Refusal::NameNotFound);
    }
    vet(policy, &addrs)?;
    Ok(addrs)
}

struct GuardedResolver {
    policy: AddressPolicy,
}

impl Resolve for GuardedResolver {
    fn resolve(&self, name: Name) -> Resolving {
        let policy = self.policy.clone();
        Box::pin(async move {
            let addrs = resolve(&policy, name.as_str(), 0).await?;
            Ok(Box::new(addrs.into_iter()) as Addrs)
        })
    }
}

#[derive(Clone)]
pub struct Fetcher {
    client: reqwest::Client,
    policy: AddressPolicy,
    limits: FetchLimits,
}

impl Fetcher {
    pub fn new(policy: AddressPolicy, limits: FetchLimits) -> Result<Self, FetchError> {
        let mut headers = HeaderMap::new();
        headers.insert(ACCEPT_LANGUAGE, HeaderValue::from_static("en-US,en;q=0.9"));
        let client = reqwest::Client::builder()
            .user_agent(USER_AGENT)
            .default_headers(headers)
            .redirect(reqwest::redirect::Policy::none())
            .no_proxy()
            .dns_resolver(GuardedResolver {
                policy: policy.clone(),
            })
            .connect_timeout(limits.timeout.min(Duration::from_secs(10)))
            .pool_idle_timeout(Duration::from_secs(30))
            .build()
            .map_err(|_| FetchError::Connect)?;
        Ok(Self {
            client,
            policy,
            limits,
        })
    }

    pub fn limits(&self) -> &FetchLimits {
        &self.limits
    }

    /// GET `url`, following redirects by hand.
    pub async fn get(
        &self,
        url: &Url,
        kind: Kind,
        conditional: Conditional<'_>,
    ) -> Result<Fetched, FetchError> {
        let time = match kind {
            Kind::Page | Kind::Image => self.limits.timeout,
            Kind::Saved => self.limits.file_timeout,
        };
        tokio::time::timeout(time, self.get_inner(url, kind, conditional))
            .await
            .map_err(|_| FetchError::Timeout)?
    }

    fn check(&self, url: &Url) -> Result<(), FetchError> {
        if !matches!(url.scheme(), "http" | "https") {
            return Err(FetchError::Scheme);
        }
        if !url.username().is_empty() || url.password().is_some() {
            return Err(FetchError::Credentials);
        }
        let ip = match url.host() {
            None => return Err(FetchError::BadUrl),
            Some(Host::Domain(_)) => return Ok(()),
            Some(Host::Ipv4(ip)) => IpAddr::V4(ip),
            Some(Host::Ipv6(ip)) => IpAddr::V6(ip),
        };
        if self.policy.allows(ip) {
            Ok(())
        } else {
            Err(FetchError::Blocked)
        }
    }

    async fn get_inner(
        &self,
        url: &Url,
        kind: Kind,
        conditional: Conditional<'_>,
    ) -> Result<Fetched, FetchError> {
        let cap = match kind {
            Kind::Page => Cap::one(self.limits.page_bytes),
            Kind::Image => Cap::one(self.limits.image_bytes),
            Kind::Saved => Cap {
                other: self.limits.page_bytes,
                file: self.limits.file_bytes,
            },
        };
        let accept = match kind {
            Kind::Page | Kind::Saved => ACCEPT_PAGE,
            Kind::Image => ACCEPT_IMAGE,
        };
        let origin = origin_of(url);
        let mut current = url.clone();
        let mut permanent = true;
        for hop in 0..=self.limits.max_redirects {
            self.check(&current)?;
            let mut request = self.client.get(current.clone()).header(ACCEPT, accept);
            if origin_of(&current) == origin {
                if let Some(etag) = conditional.etag {
                    request = request.header(IF_NONE_MATCH, etag);
                }
                if let Some(modified) = conditional.last_modified {
                    request = request.header(IF_MODIFIED_SINCE, modified);
                }
            }
            let response = request.send().await.map_err(classify)?;
            let status = response.status().as_u16();
            if matches!(status, 301 | 302 | 303 | 307 | 308) {
                let location = response
                    .headers()
                    .get(LOCATION)
                    .and_then(|value| value.to_str().ok())
                    .ok_or(FetchError::BadRedirect)?;
                let next = current
                    .join(location.trim())
                    .map_err(|_| FetchError::BadRedirect)?;
                permanent &= matches!(status, 301 | 308);
                current = next;
                continue;
            }
            let moved_to = (hop > 0 && permanent).then(|| current.clone());
            return finish(response, current, moved_to, cap).await;
        }
        Err(FetchError::Redirects)
    }
}

/// The most bytes to read, for a PDF or an EPUB and for anything else.
#[derive(Clone, Copy)]
struct Cap {
    other: usize,
    file: usize,
}

impl Cap {
    fn one(bytes: usize) -> Self {
        Self {
            other: bytes,
            file: bytes,
        }
    }

    fn for_body(self, start: &[u8]) -> usize {
        match FileKind::of(start) {
            Some(_) => self.file,
            None => self.other,
        }
    }
}

async fn finish(
    response: reqwest::Response,
    url: Url,
    moved_to: Option<Url>,
    cap: Cap,
) -> Result<Fetched, FetchError> {
    let status = response.status().as_u16();
    let headers = response.headers().clone();
    let text = |name| {
        headers
            .get(name)
            .and_then(|value| value.to_str().ok())
            .map(|value| value.trim().to_owned())
    };
    let mut fetched = Fetched {
        url,
        status,
        body: Vec::new(),
        content_type: text(CONTENT_TYPE),
        etag: text(ETAG),
        last_modified: text(LAST_MODIFIED),
        retry_after: text(RETRY_AFTER).and_then(|value| parse_retry_after(&value)),
        max_age: text(CACHE_CONTROL).and_then(|value| parse_max_age(&value)),
        moved_to,
    };
    if !(200..300).contains(&status) {
        return Ok(fetched);
    }
    let plain = !headers.contains_key(CONTENT_ENCODING);
    if plain
        && response
            .content_length()
            .is_some_and(|length| length > cap.file as u64)
    {
        return Err(FetchError::TooLarge);
    }
    let mut stream = response.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|err| classify_body(err, plain))?;
        fetched.body.extend_from_slice(&chunk);
        if fetched.body.len() > cap.for_body(&fetched.body) {
            return Err(FetchError::TooLarge);
        }
    }
    Ok(fetched)
}

fn refusal_in(err: &reqwest::Error) -> Option<&Refusal> {
    let mut source: Option<&(dyn std::error::Error + 'static)> = Some(err);
    while let Some(err) = source {
        if let Some(refusal) = err.downcast_ref::<Refusal>() {
            return Some(refusal);
        }
        source = err.source();
    }
    None
}

fn classify(err: reqwest::Error) -> FetchError {
    match refusal_in(&err) {
        Some(Refusal::Blocked) => return FetchError::Blocked,
        Some(Refusal::NameNotFound) => return FetchError::NameNotFound,
        None => {}
    }
    if err.is_timeout() {
        FetchError::Timeout
    } else if err.is_decode() {
        FetchError::Undecodable
    } else if err.is_body() {
        FetchError::Interrupted
    } else if err.is_builder() {
        FetchError::BadUrl
    } else {
        FetchError::Connect
    }
}

/// Without a content encoding nothing is decoded, so a failure is the connection breaking.
fn classify_body(err: reqwest::Error, plain: bool) -> FetchError {
    if err.is_timeout() {
        FetchError::Timeout
    } else if err.is_decode() && !plain {
        FetchError::Undecodable
    } else {
        FetchError::Interrupted
    }
}

fn parse_retry_after(value: &str) -> Option<Duration> {
    if let Ok(seconds) = value.parse::<u64>() {
        return Some(Duration::from_secs(seconds));
    }
    let when = jiff::fmt::rfc2822::parse(value).ok()?.timestamp();
    let wait = when.as_millisecond() - jiff::Timestamp::now().as_millisecond();
    Some(Duration::from_millis(u64::try_from(wait.max(0)).ok()?))
}

fn parse_max_age(value: &str) -> Option<Duration> {
    value.split(',').find_map(|directive| {
        let (name, seconds) = directive.trim().split_once('=')?;
        name.trim()
            .eq_ignore_ascii_case("max-age")
            .then(|| seconds.trim().trim_matches('"').parse::<u64>().ok())
            .flatten()
            .map(Duration::from_secs)
    })
}

/// A short, address-free description of where a URL points, for logs.
pub fn host_of(url: &Url) -> String {
    url.host_str().unwrap_or("?").to_owned()
}

pub type SharedFetcher = Arc<Fetcher>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_with_one_private_address_among_public_ones_is_refused() {
        let at = |text: &str| SocketAddr::new(text.parse().expect("an address"), 0);
        let policy = AddressPolicy::PublicOnly;
        assert!(vet(&policy, &[at("8.8.8.8"), at("2606:4700:4700::1111")]).is_ok());
        assert!(vet(&policy, &[at("8.8.8.8"), at("10.0.0.1")]).is_err());
        assert!(vet(&policy, &[at("2606:4700:4700::1111"), at("::1")]).is_err());
        assert!(vet(&AddressPolicy::AllowPrivate, &[at("10.0.0.1")]).is_ok());
    }

    #[test]
    fn retry_after_reads_seconds_and_dates() {
        assert_eq!(parse_retry_after("120"), Some(Duration::from_secs(120)));
        assert_eq!(
            parse_retry_after("Wed, 21 Oct 2015 07:28:00 GMT"),
            Some(Duration::ZERO)
        );
        assert_eq!(parse_retry_after("soon"), None);
    }

    #[test]
    fn max_age_is_found_among_other_directives() {
        assert_eq!(
            parse_max_age("public, max-age=600, must-revalidate"),
            Some(Duration::from_secs(600))
        );
        assert_eq!(parse_max_age("no-store"), None);
    }
}
