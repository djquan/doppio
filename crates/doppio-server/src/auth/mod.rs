//! Who is asking, and whether a browser may write for them.

mod limiter;
mod password;
mod secret;

use std::time::Duration;

use axum::extract::FromRequestParts;
use axum::http::header::{AUTHORIZATION, COOKIE, HOST, ORIGIN};
use axum::http::request::Parts;
use axum::http::{HeaderMap, HeaderValue, Method};

pub use limiter::RateLimiter;
pub use password::Hasher;
pub use secret::{hash_secret, random_secret};

use crate::api::docs::SESSION_COOKIE;
use crate::app::AppState;
use crate::error::{Error, Result};
use crate::now_ms;
use crate::store::{self, TokenHash, UserRow};

pub const SESSION_LIFETIME_MS: i64 = 90 * DAY_MS;
pub const INVITE_LIFETIME_MS: i64 = 7 * DAY_MS;
const DAY_MS: i64 = 24 * 60 * 60 * 1000;
/// The longest a browser keeps a cookie. The server ends an unused session long before.
const COOKIE_MAX_AGE_S: i64 = 400 * DAY_MS / 1000;
const TOKEN_TOUCH_EVERY_MS: i64 = 10 * 60 * 1000;
pub const ATTEMPT_WINDOW: Duration = Duration::from_secs(15 * 60);

pub const USERNAME_MAX: usize = 40;
pub const PASSWORD_MIN: usize = 10;
const PASSWORD_MAX: usize = 256;

pub fn check_username(username: &str) -> Result<String> {
    let username = username.trim();
    let length = username.chars().count();
    if length == 0 || length > USERNAME_MAX || username.chars().any(char::is_control) {
        return Err(Error::invalid(format!(
            "the username must be 1 to {USERNAME_MAX} characters"
        )));
    }
    Ok(username.to_owned())
}

pub fn check_password(password: &str) -> Result<()> {
    let length = password.chars().count();
    if !(PASSWORD_MIN..=PASSWORD_MAX).contains(&length) {
        return Err(Error::invalid(format!(
            "the password must be {PASSWORD_MIN} to {PASSWORD_MAX} characters"
        )));
    }
    Ok(())
}

/// A request that carries an API token, resolved to a user. Cookies are not looked at.
pub struct TokenAuth {
    pub user: UserRow,
    pub read_only: bool,
}

impl FromRequestParts<AppState> for TokenAuth {
    type Rejection = Error;

    async fn from_request_parts(parts: &mut Parts, app: &AppState) -> Result<Self> {
        let now = now_ms();
        let secret = parts
            .headers
            .get(AUTHORIZATION)
            .and_then(|header| header.to_str().ok())
            .and_then(|value| value.strip_prefix("Bearer "))
            .ok_or_else(Error::unauthorized)?;
        let hash = hash_secret(secret.trim());
        let principal = app
            .store
            .read(move |conn| store::find_token(conn, &hash))
            .await?
            .ok_or_else(Error::unauthorized)?;
        if let Some(token_id) = principal.token_id
            && principal
                .token_last_used_at
                .is_none_or(|at| now - at > TOKEN_TOUCH_EVERY_MS)
        {
            let touched = app
                .store
                .write(move |tx| store::touch_token(tx, token_id, now))
                .await;
            if let Err(err) = touched {
                tracing::warn!(%err, "could not record a token's last use");
            }
        }
        Ok(Self {
            user: principal.user,
            read_only: principal.read_only,
        })
    }
}

/// A request that carries credentials, resolved to a user who may do what its method says.
pub struct Auth {
    pub user: UserRow,
    pub credential: Credential,
}

pub enum Credential {
    Session(TokenHash),
    Token { read_only: bool },
}

impl FromRequestParts<AppState> for Auth {
    type Rejection = Error;

    async fn from_request_parts(parts: &mut Parts, app: &AppState) -> Result<Self> {
        if parts.headers.contains_key(AUTHORIZATION) {
            let token = TokenAuth::from_request_parts(parts, app).await?;
            if token.read_only && !is_safe(&parts.method) {
                return Err(Error::forbidden("this token can only read"));
            }
            return Ok(Self {
                user: token.user,
                credential: Credential::Token {
                    read_only: token.read_only,
                },
            });
        }

        let now = now_ms();
        let secret = session_cookie(&parts.headers).ok_or_else(Error::unauthorized)?;
        let hash = hash_secret(&secret);
        let principal = app
            .store
            .read(move |conn| store::find_session(conn, &hash, now))
            .await?
            .ok_or_else(Error::unauthorized)?;
        if !is_safe(&parts.method) {
            require_same_origin(&parts.headers)?;
        }
        if let Some(expires_at) = principal.session_expires_at
            && expires_at - now < SESSION_LIFETIME_MS - DAY_MS
        {
            let extended = app
                .store
                .write(move |tx| store::extend_session(tx, &hash, now + SESSION_LIFETIME_MS))
                .await;
            if let Err(err) = extended {
                tracing::warn!(%err, "could not extend a session");
            }
        }
        Ok(Self {
            user: principal.user,
            credential: Credential::Session(hash),
        })
    }
}

/// A request that needs the admin.
pub struct AdminAuth(pub Auth);

impl FromRequestParts<AppState> for AdminAuth {
    type Rejection = Error;

    async fn from_request_parts(parts: &mut Parts, app: &AppState) -> Result<Self> {
        let auth = Auth::from_request_parts(parts, app).await?;
        if !auth.user.is_admin {
            return Err(Error::forbidden("only the admin can do this"));
        }
        Ok(Self(auth))
    }
}

fn is_safe(method: &Method) -> bool {
    matches!(*method, Method::GET | Method::HEAD | Method::OPTIONS)
}

pub fn session_cookie(headers: &HeaderMap) -> Option<String> {
    headers
        .get_all(COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(';'))
        .find_map(|pair| {
            let (name, value) = pair.trim().split_once('=')?;
            (name == SESSION_COOKIE && !value.is_empty()).then(|| value.to_owned())
        })
}

enum Provenance {
    Same,
    Cross,
    Unknown,
}

fn origin_of(headers: &HeaderMap) -> Provenance {
    if let Some(site) = headers.get("sec-fetch-site") {
        return match site.to_str() {
            Ok("same-origin") => Provenance::Same,
            _ => Provenance::Cross,
        };
    }
    let Some(origin) = headers.get(ORIGIN) else {
        return Provenance::Unknown;
    };
    let host = headers
        .get("x-forwarded-host")
        .or_else(|| headers.get(HOST))
        .and_then(|value| value.to_str().ok());
    let origin_host = origin
        .to_str()
        .ok()
        .and_then(|value| value.split_once("://"))
        .map(|(_, authority)| authority);
    match (origin_host, host) {
        (Some(origin), Some(host)) if origin.eq_ignore_ascii_case(host) => Provenance::Same,
        _ => Provenance::Cross,
    }
}

/// A write authenticated by cookie must say it came from this site.
pub fn require_same_origin(headers: &HeaderMap) -> Result<()> {
    match origin_of(headers) {
        Provenance::Same => Ok(()),
        Provenance::Cross | Provenance::Unknown => Err(Error::forbidden(
            "a write with a cookie must come from this site",
        )),
    }
}

/// For writes that start a session, which have no cookie to protect yet: refuses only a
/// browser that says the request is from another site.
pub fn refuse_cross_site(headers: &HeaderMap) -> Result<()> {
    match origin_of(headers) {
        Provenance::Cross => Err(Error::forbidden("this request came from another site")),
        Provenance::Same | Provenance::Unknown => Ok(()),
    }
}

pub fn is_https(headers: &HeaderMap) -> bool {
    headers
        .get("x-forwarded-proto")
        .and_then(|value| value.to_str().ok())
        .is_some_and(|proto| proto.eq_ignore_ascii_case("https"))
}

/// The `Set-Cookie` that starts, or with `None` ends, a session.
pub fn session_cookie_header(secret: Option<&str>, secure: bool) -> Result<HeaderValue> {
    let (value, max_age) = match secret {
        Some(secret) => (secret, COOKIE_MAX_AGE_S),
        None => ("", 0),
    };
    let secure = if secure { "; Secure" } else { "" };
    HeaderValue::from_str(&format!(
        "{SESSION_COOKIE}={value}; HttpOnly; SameSite=Lax; Path=/; Max-Age={max_age}{secure}"
    ))
    .map_err(|_| Error::internal("bad cookie"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn headers(pairs: &[(&'static str, &str)]) -> HeaderMap {
        let mut map = HeaderMap::new();
        for (name, value) in pairs {
            map.insert(*name, HeaderValue::from_str(value).expect("header"));
        }
        map
    }

    #[test]
    fn cookie_writes_need_same_origin_proof() {
        assert!(require_same_origin(&headers(&[("sec-fetch-site", "same-origin")])).is_ok());
        assert!(require_same_origin(&headers(&[("sec-fetch-site", "cross-site")])).is_err());
        assert!(require_same_origin(&headers(&[("sec-fetch-site", "same-site")])).is_err());
        assert!(
            require_same_origin(&headers(&[
                ("origin", "http://doppio.home"),
                ("host", "doppio.home")
            ]))
            .is_ok()
        );
        assert!(
            require_same_origin(&headers(&[
                ("origin", "http://evil.example"),
                ("host", "doppio.home")
            ]))
            .is_err()
        );
        assert!(
            require_same_origin(&headers(&[("origin", "null"), ("host", "doppio.home")])).is_err()
        );
        assert!(require_same_origin(&headers(&[])).is_err());
    }

    #[test]
    fn a_fetch_metadata_header_wins_over_origin() {
        let cross = headers(&[
            ("sec-fetch-site", "cross-site"),
            ("origin", "http://doppio.home"),
            ("host", "doppio.home"),
        ]);
        assert!(require_same_origin(&cross).is_err());
    }

    #[test]
    fn starting_a_session_is_refused_only_when_clearly_cross_site() {
        assert!(refuse_cross_site(&headers(&[])).is_ok());
        assert!(refuse_cross_site(&headers(&[("sec-fetch-site", "cross-site")])).is_err());
        assert!(
            refuse_cross_site(&headers(&[
                ("origin", "http://evil.example"),
                ("host", "doppio.home")
            ]))
            .is_err()
        );
    }

    #[test]
    fn the_session_cookie_is_found_among_others() {
        let map = headers(&[("cookie", "a=1; doppio_session=abc; b=2")]);
        assert_eq!(session_cookie(&map).as_deref(), Some("abc"));
        assert_eq!(session_cookie(&headers(&[("cookie", "a=1")])), None);
    }

    #[test]
    fn usernames_and_passwords_are_checked() {
        assert!(check_username("").is_err());
        assert!(check_username("   ").is_err());
        assert!(check_username(&"a".repeat(41)).is_err());
        assert!(check_username(&"é".repeat(40)).is_ok());
        assert!(check_username("a\nb").is_err());
        assert!(check_password("123456789").is_err());
        assert!(check_password("1234567890").is_ok());
    }
}
