//! Everything Doppio understands about other people's formats, as pure functions.
//!
//! Input is hostile. No function here panics, does IO, or returns HTML that was not sanitized.

pub mod anchor;
pub mod article;
pub mod charset;
mod css;
mod depth;
pub mod epub;
pub mod feed;
pub mod mail;
pub mod opml;
pub mod pdf;
mod text;
mod xml;
