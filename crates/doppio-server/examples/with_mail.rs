//! Doppio next to a mail server that only this program trusts, for the browser tests. It is
//! configured like `doppio serve`, and takes orders for the mailbox on standard input, one JSON
//! object on a line. The shipped program has no way to trust such a server.

use doppio_server::app::Server;
use doppio_server::clock::Clock;
use doppio_server::config::Config;
use doppio_server::parser::Parser;
use doppio_server::test_support::built_binary;
use doppio_server::test_support::imap::{self, ImapServer};
use doppio_server::work::Runtime;
use doppio_server::{logging, now_ms};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Order {
    AddAccount {
        username: String,
        password: String,
    },
    SetPassword {
        username: String,
        password: String,
    },
    Deliver {
        username: String,
        folder: String,
        raw: String,
        age_ms: i64,
    },
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    logging::start();
    let mail = ImapServer::start().await;
    println!("mail server: {}", mail.addr.port());
    let runtime = Runtime {
        clock: Clock::system(),
        parser: Parser::new(built_binary()),
        mail_tls: Some(imap::trust()),
        ..Runtime::production()
    };
    let server = Server::start_with(Config::from_env()?, runtime).await?;
    tracing::info!(addr = %server.addr, "listening");
    if let Some(token) = &server.setup_token {
        println!("setup token: {token}");
    }
    // This thread only waits for orders. The runtime has threads of its own.
    for line in std::io::stdin().lines() {
        match serde_json::from_str(&line?)? {
            Order::AddAccount { username, password } => mail.add_account(&username, &password),
            Order::SetPassword { username, password } => mail.set_password(&username, &password),
            Order::Deliver {
                username,
                folder,
                raw,
                age_ms,
            } => {
                mail.deliver(&username, &folder, raw.as_bytes(), now_ms() - age_ms);
            }
        }
        println!("done");
    }
    Ok(())
}
