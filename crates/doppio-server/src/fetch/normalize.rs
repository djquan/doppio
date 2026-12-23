//! The one place that decides when two addresses are the same page.

use url::Url;

const TRACKING_EXACT: &[&str] = &[
    "fbclid", "gclid", "dclid", "msclkid", "yclid", "twclid", "igshid", "mc_cid", "mc_eid",
    "_hsenc", "_hsmi", "mkt_tok", "vero_id",
];

/// Servers refuse a longer address, and it would be sent to every device with every list.
const MAX_ADDRESS_BYTES: usize = 8_000;

fn is_tracking(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    name.starts_with("utm_") || TRACKING_EXACT.contains(&name.as_str())
}

/// Parses `text` as an http or https address and cleans it conservatively. The fragment goes,
/// and so do `utm_*` and well-known click-tracking parameters. The host is lowercased and a
/// default port is dropped, which the parser does. The path, its case and its trailing slash,
/// and every other parameter stay as they are, because they may select a different page.
/// `None` for anything else, including an address with a username or password, or one that is too long.
pub fn normalize_url(text: &str) -> Option<Url> {
    let mut url = Url::parse(text.trim()).ok()?;
    if !matches!(url.scheme(), "http" | "https")
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.as_str().len() > MAX_ADDRESS_BYTES
    {
        return None;
    }
    url.set_fragment(None);
    if url.query().is_some() {
        let kept: Vec<(String, String)> = url
            .query_pairs()
            .filter(|(name, _)| !is_tracking(name))
            .map(|(name, value)| (name.into_owned(), value.into_owned()))
            .collect();
        if kept.len() == url.query_pairs().count() {
            return Some(url);
        }
        if kept.is_empty() {
            url.set_query(None);
        } else {
            url.query_pairs_mut().clear().extend_pairs(kept);
        }
    }
    Some(url)
}

/// The address of a page. Like `normalize_url`, but it keeps a fragment that a site routes by, such
/// as `#/notes/7` or `#inbox/18c2`, because each of those is a page of its own.
pub fn page_url(text: &str) -> Option<Url> {
    let mut url = normalize_url(text)?;
    let given = Url::parse(text.trim()).ok()?;
    let route = given
        .fragment()
        .filter(|f| (f.contains('/') || f.starts_with('!')) && !f.contains(":~:"));
    url.set_fragment(route);
    Some(url)
}

/// Scheme, host and port, for telling whether two addresses are the same site.
pub fn origin_of(url: &Url) -> (String, String, Option<u16>) {
    (
        url.scheme().to_owned(),
        url.host_str().unwrap_or_default().to_ascii_lowercase(),
        url.port_or_known_default(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clean(text: &str) -> String {
        normalize_url(text).expect("a usable address").to_string()
    }

    #[test]
    fn fragments_tracking_parameters_and_host_case_are_dropped() {
        assert_eq!(
            clean("HTTPS://Example.COM/Post?utm_source=x&id=7&fbclid=abc#top"),
            "https://example.com/Post?id=7"
        );
        assert_eq!(clean("https://a.test/p?utm_medium=rss"), "https://a.test/p");
        assert_eq!(clean("https://a.test:443/p"), "https://a.test/p");
    }

    #[test]
    fn what_may_select_another_page_is_kept() {
        assert_eq!(clean("https://a.test/Post/"), "https://a.test/Post/");
        assert_eq!(
            clean("https://a.test/p?b=2&a=1"),
            "https://a.test/p?b=2&a=1"
        );
        assert_eq!(
            clean("https://a.test/p?ref=home"),
            "https://a.test/p?ref=home"
        );
        assert_eq!(
            clean("https://a.test/p?q=a%20b"),
            "https://a.test/p?q=a%20b"
        );
    }

    #[test]
    fn a_page_keeps_the_fragment_that_selects_it() {
        let page = |text: &str| page_url(text).expect("a usable address").to_string();
        for route in ["#/notes/7", "#!notes", "#inbox/18c2"] {
            let address = format!("https://a.test/app{route}");
            assert_eq!(page(&address), address);
            assert_eq!(clean(&address), "https://a.test/app");
        }
        assert_eq!(
            page("https://a.test/p?utm_source=x#top"),
            "https://a.test/p"
        );
        assert_eq!(page("https://a.test/p#:~:text=and/or"), "https://a.test/p");
        assert!(page_url("https://user:pw@a.test/#/x").is_none());
    }

    #[test]
    fn other_schemes_and_credentials_are_not_addresses_to_save() {
        assert!(normalize_url("ftp://a.test/x").is_none());
        assert!(normalize_url("javascript:alert(1)").is_none());
        assert!(normalize_url("https://user:pw@a.test/x").is_none());
        assert!(normalize_url("https://user@a.test/x").is_none());
        assert!(normalize_url("not a url").is_none());
        let long = format!("https://a.test/{}", "x".repeat(MAX_ADDRESS_BYTES));
        assert!(normalize_url(&long).is_none());
    }
}
