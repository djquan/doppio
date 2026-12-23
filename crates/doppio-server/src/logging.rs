//! What the server writes to its log.

use tracing_subscriber::EnvFilter;

/// Starts the log. `RUST_LOG` chooses what is in it, and `info` is the default.
///
/// Only what Doppio and the libraries on `tracing` say gets there. Records of the older `log` crate
/// do not, whatever `RUST_LOG` asks for: `async-imap` writes each command to it, and one of
/// them holds the password of a mailbox.
pub fn start() {
    let subscriber = tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()))
        .finish();
    // It fails only if there is a log already.
    let _ = tracing::subscriber::set_global_default(subscriber);
}
