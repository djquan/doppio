//! The mailbox newsletters arrive in.

use std::net::IpAddr;

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use uuid::Uuid;

use super::docs::*;
use super::extract::ApiJson;
use super::types::*;
use super::validate;
use crate::app::AppState;
use crate::auth::Auth;
use crate::error::{Error, Result};
use crate::mail::{MailError, Password};
use crate::store::{self, Account, MailConnection, NEVER};

const IMAPS: u16 = 993;
const INBOX: &str = "INBOX";
/// What Google shows an app password with. It accepts it only without.
const SPACED_BY: &str = "imap.gmail.com";
/// Microsoft ended app passwords for these.
const NO_APP_PASSWORDS: &[&str] = &["outlook.office365.com", "imap-mail.outlook.com"];

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(get_mailbox, connect_mailbox, disconnect_mailbox))
        .routes(routes!(check_mailbox))
        .routes(routes!(unmute_sender))
}

async fn show(app: &AppState, user: Uuid) -> Result<Mailbox> {
    let now = app.work.clock().now();
    let (found, muted) = app
        .store
        .read(move |conn| {
            Ok((
                store::get_mailbox(conn, user)?,
                store::muted_senders(conn, user)?,
            ))
        })
        .await?;
    let Some((mailbox, connection)) =
        found.and_then(|mailbox| Some((mailbox.clone(), mailbox.connection?)))
    else {
        return Ok(Mailbox {
            state: MailboxState::Disconnected,
            host: None,
            port: None,
            username: None,
            folder: None,
            last_checked_at: None,
            problem: None,
            muted,
        });
    };
    let account = connection.account;
    Ok(Mailbox {
        state: match mailbox.next_check_at {
            NEVER => MailboxState::Stopped,
            at if at <= now => MailboxState::Checking,
            _ if mailbox.failures > 0 => MailboxState::Retrying,
            _ => MailboxState::Connected,
        },
        host: Some(account.host),
        port: Some(account.port),
        username: Some(account.username),
        folder: Some(account.folder),
        last_checked_at: mailbox.last_checked_at,
        problem: mailbox.last_error,
        muted,
    })
}

/// The mailbox the caller's newsletters arrive in, and the senders they muted. The answer never
/// has the password.
#[utoipa::path(
    get, path = "/mailbox", operation_id = "getMailbox", tag = "mailbox",
    security(("cookie" = []), ("bearer" = [])),
    responses((status = 200, body = Mailbox), E401, E500)
)]
async fn get_mailbox(State(app): State<AppState>, auth: Auth) -> Result<Json<Mailbox>> {
    Ok(Json(show(&app, auth.user.id).await?))
}

/// Signs in to the mailbox and opens the folder, and only if both work stores the connection.
/// It replaces the one there was. The first check then brings the newest 50 mails of the last
/// 30 days. Doppio only reads: it never changes, marks, moves or deletes a mail.
#[utoipa::path(
    put, path = "/mailbox", operation_id = "connectMailbox", tag = "mailbox",
    security(("cookie" = []), ("bearer" = [])),
    request_body = ConnectMailboxRequest,
    responses((status = 200, body = Mailbox), E400, E401, E403, E413, E429, E500, E502)
)]
async fn connect_mailbox(
    State(app): State<AppState>,
    auth: Auth,
    ApiJson(request): ApiJson<ConnectMailboxRequest>,
) -> Result<Json<Mailbox>> {
    let user = auth.user.id;
    let account = account_of(&request)?;
    let password = match request.password {
        Some(password) => password_of(&account, &password)?,
        None => stored_password(&app, user, &account).await?,
    };

    let key = user.to_string();
    app.mailbox_by_user.attempt(&key)?;
    let opened = app
        .work
        .within(async { Ok(app.work.mail().open(&account, &password).await) })
        .await;
    match opened {
        Ok(Ok(folder)) => {
            app.mailbox_by_user.clear(&key);
            tokio::spawn(folder.close());
        }
        Ok(Err(err)) => {
            if err != MailError::Refused {
                app.mailbox_by_user.forgive(&key);
            }
            return Err(explain(err, &account));
        }
        Err(_) => {
            app.mailbox_by_user.forgive(&key);
            return Err(explain(MailError::Timeout, &account));
        }
    }

    let connection = MailConnection {
        id: Uuid::now_v7(),
        account,
    };
    let now = app.work.clock().now();
    app.work
        .change_connection(Some((connection.id, password)), move |tx| {
            store::connect_mailbox(tx, user, &connection, now)
        })
        .await?;
    app.work.wake();
    Ok(Json(show(&app, user).await?))
}

fn explain(err: MailError, account: &Account) -> Error {
    if err == MailError::Refused && NO_APP_PASSWORDS.contains(&account.host.as_str()) {
        return Error::invalid(
            "Microsoft does not let other programs sign in to Outlook.com, Hotmail and Live with a password any more. Use a mailbox somewhere else and have the newsletters sent or forwarded there.",
        );
    }
    if err.is_the_persons() {
        Error::invalid(err.describe())
    } else {
        Error::upstream(err.describe())
    }
}

/// One line of printable text, as IMAP needs it.
fn line(label: &str, text: &str, max_chars: usize) -> Result<String> {
    let text = text.trim();
    if text.is_empty() {
        return Err(Error::invalid(format!("{label} is missing")));
    }
    if text.chars().any(char::is_control) {
        return Err(Error::invalid(format!(
            "{label} has a character that cannot be in it"
        )));
    }
    validate::text_at_most(label, text, max_chars)?;
    Ok(text.to_owned())
}

fn account_of(request: &ConnectMailboxRequest) -> Result<Account> {
    let host = line("the server", &request.host, 253)?;
    let host = match (host.parse(), url::Host::parse(host.trim_end_matches('.'))) {
        (Ok::<IpAddr, _>(ip), _) => ip.to_string(),
        (_, Ok(url::Host::Domain(name))) => name,
        (_, Ok(url::Host::Ipv4(ip))) => ip.to_string(),
        (_, Ok(url::Host::Ipv6(ip))) => ip.to_string(),
        (_, Err(_)) => {
            return Err(Error::invalid(
                "the server must be a name such as imap.example.com, without anything before or after it",
            ));
        }
    };
    let port = request.port.unwrap_or(IMAPS);
    if port == 0 {
        return Err(Error::invalid("the port must be from 1 to 65535"));
    }
    let folder = match request.folder.as_deref().map(str::trim) {
        None | Some("") => INBOX.to_owned(),
        Some(folder) if folder.eq_ignore_ascii_case(INBOX) => INBOX.to_owned(),
        Some(folder) => line("the folder", folder, 200)?,
    };
    Ok(Account {
        host,
        port,
        username: line("the address", &request.username, 320)?,
        folder,
    })
}

fn password_of(account: &Account, given: &str) -> Result<Password> {
    let given = if account.host == SPACED_BY {
        given.split_whitespace().collect()
    } else {
        given.to_owned()
    };
    Ok(Password::new(line("the app password", &given, 1000)?))
}

/// The password that is there, if this is the account it was given for.
async fn stored_password(app: &AppState, user: Uuid, account: &Account) -> Result<Password> {
    let had = app
        .store
        .read(move |conn| store::get_mailbox(conn, user))
        .await?
        .and_then(|mailbox| mailbox.connection)
        .filter(|had| {
            (&had.account.host, had.account.port, &had.account.username)
                == (&account.host, account.port, &account.username)
        });
    let stored = match had {
        Some(had) => app
            .work
            .passwords()
            .get(had.id)
            .await
            .map_err(|_| Error::internal("the stored password could not be read"))?,
        None => None,
    };
    stored.ok_or_else(|| Error::invalid("the app password is missing"))
}

/// Forgets the account and its password. The senders and the mails that are here stay, and
/// connecting again goes on with them. Repeating it succeeds.
#[utoipa::path(
    delete, path = "/mailbox", operation_id = "disconnectMailbox", tag = "mailbox",
    security(("cookie" = []), ("bearer" = [])),
    responses((status = 204, description = "Disconnected"), E401, E403, E500)
)]
async fn disconnect_mailbox(State(app): State<AppState>, auth: Auth) -> Result<StatusCode> {
    let user = auth.user.id;
    app.work
        .change_connection(None, move |tx| store::disconnect_mailbox(tx, user))
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Makes the mailbox due at once. The check happens in the background. `last_checked_at` changes
/// when it is done, and the mails come through sync as they arrive.
#[utoipa::path(
    post, path = "/mailbox/check", operation_id = "checkMailbox", tag = "mailbox",
    security(("cookie" = []), ("bearer" = [])),
    responses(
        (status = 202, body = Mailbox, description = "Queued"),
        (status = 409, body = ErrorBody, description = "Not connected, or stopped until the person connects again"),
        E401, E403, E500
    )
)]
async fn check_mailbox(
    State(app): State<AppState>,
    auth: Auth,
) -> Result<(StatusCode, Json<Mailbox>)> {
    let (user, now) = (auth.user.id, app.work.clock().now());
    let queued = app
        .store
        .write(move |tx| store::request_check(tx, user, now))
        .await?;
    if !queued {
        return Err(Error::conflict(
            "connect the mailbox first, with its app password",
        ));
    }
    app.work.wake();
    Ok((StatusCode::ACCEPTED, Json(show(&app, user).await?)))
}

/// Shows a muted sender again, with the mails that are still stored. One that is not muted is
/// returned as it is.
#[utoipa::path(
    post, path = "/mailbox/unmute", operation_id = "unmuteSender", tag = "mailbox",
    security(("cookie" = []), ("bearer" = [])),
    request_body = UnmuteRequest,
    responses((status = 200, body = Subscription), E400, E401, E403, E404, E413, E500)
)]
async fn unmute_sender(
    State(app): State<AppState>,
    auth: Auth,
    ApiJson(request): ApiJson<UnmuteRequest>,
) -> Result<Json<Subscription>> {
    let (user, now) = (auth.user.id, app.work.clock().now());
    let subscription = app
        .store
        .write(move |tx| store::unmute_sender(tx, user, &request.address, now))
        .await?;
    Ok(Json(subscription))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn account(host: &str) -> Account {
        account_of(&ConnectMailboxRequest {
            host: host.to_owned(),
            port: None,
            username: "a@example.com".to_owned(),
            password: None,
            folder: Some("inbox".to_owned()),
        })
        .expect("an account")
    }

    #[test]
    fn an_app_password_from_google_works_with_the_spaces_it_is_shown_with() {
        let shown = "abcd efgh\u{a0}ijkl mnop";
        let gmail = password_of(&account("IMAP.gmail.com."), shown).expect("a password");
        assert!(gmail == Password::new("abcdefghijklmnop".to_owned()));
        let other = password_of(&account("mail.example.com"), shown).expect("a password");
        assert!(other == Password::new(shown.to_owned()));
    }

    #[test]
    fn a_refusal_by_outlook_says_that_no_password_will_do() {
        let message = |host| explain(MailError::Refused, &account(host)).message;
        assert!(message("outlook.office365.com").contains("Microsoft"));
        assert!(!message("imap.fastmail.com").contains("Microsoft"));
    }
}
