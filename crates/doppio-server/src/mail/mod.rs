//! Reading a mailbox over IMAP, and keeping the password for it.

mod imap;
mod passwords;

pub use imap::{Folder, Listed, MailClient, MailError, MailLimits};
pub use passwords::{Password, Passwords};
