//! The Doppio server.

pub mod anchoring;
pub mod api;
pub mod app;
pub mod auth;
pub mod clock;
pub mod config;
pub mod discovery;
pub mod error;
pub mod extract;
pub mod fetch;
pub mod files;
pub mod health;
pub mod http;
pub mod logging;
pub mod mail;
mod mcp;
pub mod parser;
pub mod store;
#[cfg(feature = "test-support")]
pub mod test_support;
pub mod web;
pub mod work;

/// Now, in Unix milliseconds.
pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| {
            i64::try_from(elapsed.as_millis()).unwrap_or(i64::MAX)
        })
}
