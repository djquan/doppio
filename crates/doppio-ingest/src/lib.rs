//! Everything Doppio understands about other people's formats, as pure functions.
//!
//! Input is hostile. No function here panics, does IO, or returns HTML that was not sanitized.

pub mod anchor;
pub mod article;
mod depth;
pub mod feed;
pub mod mail;
pub mod opml;
