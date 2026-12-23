//! The one way Doppio talks to a mail server: over TLS, to an address the fetcher's guard allows,
//! and with commands that change nothing there. The folder is opened with `EXAMINE` and mails
//! are read with `BODY.PEEK`, so not even a mail's unread mark goes.

use std::io;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};
use std::time::Duration;

use async_imap::imap_proto::{AttributeValue, MailboxDatum, Response, Status};
use async_imap::{Client, Session};
use base64::Engine;
use base64::alphabet::IMAP_MUTF7;
use base64::engine::GeneralPurpose;
use base64::engine::general_purpose::NO_PAD;
use rustls::ClientConfig;
use rustls::pki_types::ServerName;
use rustls_platform_verifier::BuilderVerifierExt;
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;
use tokio_rustls::client::TlsStream;

use super::Password;
use crate::api::types::Millis;
use crate::fetch::{AddressPolicy, Refusal, resolve};
use crate::store::Account;

/// The most a server may answer to a command that does not ask for a mail.
const ANSWER_BYTES: usize = 1024 * 1024;

#[derive(Debug, Clone)]
pub struct MailLimits {
    /// A larger mail is left out.
    pub mail_bytes: usize,
    pub connect: Duration,
    /// One command and its answer.
    pub command: Duration,
}

impl Default for MailLimits {
    fn default() -> Self {
        Self {
            mail_bytes: 5 * 1024 * 1024,
            connect: Duration::from_secs(15),
            command: Duration::from_secs(60),
        }
    }
}

/// Why reading a mailbox failed, in terms that hold nothing the server or the person sent, so it
/// is safe to log and to show.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MailError {
    Blocked,
    NameNotFound,
    Unreachable,
    Insecure,
    NoTls,
    NotMail,
    Refused,
    Busy,
    NoFolder,
    Timeout,
    Interrupted,
    /// The server said no to a command that reads.
    Declined,
}

impl MailError {
    /// What a person can do about it.
    pub fn describe(self) -> &'static str {
        match self {
            Self::Blocked => {
                "This mail server is on a private network, and Doppio will not connect to it."
            }
            Self::NameNotFound => "There is no mail server with this name. Check it for a typo.",
            Self::Unreachable => {
                "Doppio could not connect to the mail server. It may be down, or the server name or the port may be wrong."
            }
            Self::Insecure => {
                "The mail server did not show a valid certificate for its name, so Doppio did not sign in."
            }
            Self::NoTls => {
                "Doppio could not start an encrypted connection (TLS) on this port. The usual port is 993."
            }
            Self::NotMail => "The server answers, but not the way a mail server (IMAP) does.",
            Self::Refused => {
                "The mail provider refused the address or the app password. Check both. Most providers want an app password here, not the one you sign in with."
            }
            Self::Busy => "The mail provider does not take a sign-in right now. Try again later.",
            Self::NoFolder => "The mailbox has no folder with this name.",
            Self::Timeout => "The mail server took too long to answer.",
            Self::Interrupted => "The connection to the mail server broke.",
            Self::Declined => "The mail server would not hand out the mails.",
        }
    }

    /// The person has to change what they entered. Trying the same again will not help.
    pub fn is_the_persons(self) -> bool {
        matches!(
            self,
            Self::Blocked
                | Self::NameNotFound
                | Self::Insecure
                | Self::NoTls
                | Self::NotMail
                | Self::Refused
                | Self::NoFolder
        )
    }
}

impl From<Refusal> for MailError {
    fn from(refusal: Refusal) -> Self {
        match refusal {
            Refusal::Blocked => Self::Blocked,
            Refusal::NameNotFound => Self::NameNotFound,
        }
    }
}

impl From<io::Error> for MailError {
    fn from(err: io::Error) -> Self {
        match err.kind() {
            // What the protocol reader makes of an answer it does not understand.
            io::ErrorKind::Other | io::ErrorKind::InvalidData | io::ErrorKind::FileTooLarge => {
                Self::NotMail
            }
            _ => Self::Interrupted,
        }
    }
}

/// The library's own messages quote what the server sent.
impl From<async_imap::error::Error> for MailError {
    fn from(err: async_imap::error::Error) -> Self {
        use async_imap::error::Error;
        match err {
            Error::Io(err) => err.into(),
            Error::ConnectionLost => Self::Interrupted,
            Error::No(_) | Error::Bad(_) => Self::Declined,
            _ => Self::NotMail,
        }
    }
}

/// A server can refuse a sign-in for a reason that has nothing to do with the password. That must
/// not count as a wrong one.
fn is_passing(refusal: &str) -> bool {
    let refusal = refusal.to_ascii_uppercase();
    [
        "[UNAVAILABLE]",
        "[INUSE]",
        "[LIMIT]",
        "[SERVERBUG]",
        "TOO MANY",
    ]
    .iter()
    .any(|sign| refusal.contains(sign))
}

#[derive(Clone)]
pub struct MailClient {
    policy: AddressPolicy,
    tls: TlsConnector,
    limits: MailLimits,
}

impl MailClient {
    /// `tls` says which certificates to trust. Without it that is what this computer trusts.
    pub fn new(
        policy: AddressPolicy,
        tls: Option<Arc<ClientConfig>>,
        limits: MailLimits,
    ) -> Result<Self, rustls::Error> {
        let tls = match tls {
            Some(tls) => tls,
            None => {
                let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
                Arc::new(
                    ClientConfig::builder_with_provider(provider)
                        .with_safe_default_protocol_versions()?
                        .with_platform_verifier()?
                        .with_no_client_auth(),
                )
            }
        };
        Ok(Self {
            policy,
            tls: TlsConnector::from(tls),
            limits,
        })
    }

    pub fn limits(&self) -> &MailLimits {
        &self.limits
    }

    /// Signs in and opens the folder for reading only.
    pub async fn open(&self, account: &Account, password: &Password) -> Result<Folder, MailError> {
        let stream = tokio::time::timeout(self.limits.connect, self.connect(account))
            .await
            .map_err(|_| MailError::Unreachable)??;
        let step = self.limits.command;
        let greeted = tokio::time::timeout(step, greet(stream));
        let client = greeted.await.map_err(|_| MailError::Timeout)??;
        let signed_in = client.login(&account.username, password.expose());
        let mut session = match tokio::time::timeout(step, signed_in).await {
            Err(_) => return Err(MailError::Timeout),
            Ok(Ok(session)) => session,
            Ok(Err((err, _))) => {
                return Err(match err {
                    async_imap::error::Error::No(text) if is_passing(&text) => MailError::Busy,
                    async_imap::error::Error::No(_) | async_imap::error::Error::Bad(_) => {
                        MailError::Refused
                    }
                    other => other.into(),
                });
            }
        };
        session.get_mut().allow(ANSWER_BYTES);
        let name = modified_utf7(&account.folder);
        let opened = tokio::time::timeout(step, session.examine(name))
            .await
            .map_err(|_| MailError::Timeout)?;
        let found = opened.map_err(|err| match err {
            async_imap::error::Error::No(text) if is_passing(&text) => MailError::Busy,
            async_imap::error::Error::No(_) => MailError::NoFolder,
            other => other.into(),
        })?;
        Ok(Folder {
            session,
            step,
            validity: found.uid_validity.unwrap_or(0),
            next_uid: found.uid_next,
        })
    }

    async fn connect(&self, account: &Account) -> Result<Metered, MailError> {
        let addresses = resolve(&self.policy, &account.host, account.port).await?;
        let name =
            ServerName::try_from(account.host.clone()).map_err(|_| MailError::NameNotFound)?;
        let tcp = TcpStream::connect(addresses.as_slice())
            .await
            .map_err(|_| MailError::Unreachable)?;
        let inner = self
            .tls
            .connect(name, tcp)
            .await
            .map_err(|err| no_tls(&err))?;
        Ok(Metered {
            inner,
            left: ANSWER_BYTES,
            place: Place::Line,
        })
    }
}

fn no_tls(err: &io::Error) -> MailError {
    let reason = err.get_ref().and_then(|err| err.downcast_ref());
    match reason {
        Some(rustls::Error::InvalidCertificate(_)) => MailError::Insecure,
        Some(_) => MailError::NoTls,
        None => MailError::Unreachable,
    }
}

async fn greet(stream: Metered) -> Result<Client<Metered>, MailError> {
    let mut client = Client::new(stream);
    let greeting = client
        .read_response()
        .await?
        .ok_or(MailError::Interrupted)?;
    match greeting.parsed() {
        Response::Data {
            status: Status::Ok, ..
        } => {}
        Response::Data {
            status: Status::Bye,
            ..
        } => return Err(MailError::Busy),
        _ => return Err(MailError::NotMail),
    }
    drop(greeting);
    Ok(client)
}

/// How IMAP writes a folder name that is not plain ASCII (RFC 3501, 5.1.3).
fn modified_utf7(name: &str) -> String {
    fn flush(wide: &mut Vec<u8>, out: &mut String) {
        if !wide.is_empty() {
            let base64 = GeneralPurpose::new(&IMAP_MUTF7, NO_PAD);
            out.push('&');
            out.push_str(&base64.encode(&*wide));
            out.push('-');
            wide.clear();
        }
    }
    let mut out = String::with_capacity(name.len());
    let mut wide = Vec::new();
    for c in name.chars() {
        if matches!(c, ' '..='~') {
            flush(&mut wide, &mut out);
            out.push(c);
            if c == '&' {
                out.push('-');
            }
        } else {
            for unit in c.encode_utf16(&mut [0; 2]) {
                wide.extend(unit.to_be_bytes());
            }
        }
    }
    flush(&mut wide, &mut out);
    out
}

/// A mail as the folder lists it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Listed {
    pub uid: u32,
    pub size: u32,
    /// When it reached the mailbox.
    pub received_at: Option<Millis>,
}

/// A folder that is open for reading.
pub struct Folder {
    session: Session<Metered>,
    step: Duration,
    /// Changes when the server numbers the mails anew.
    pub validity: u32,
    /// The number the next mail will get, if the server says.
    pub next_uid: Option<u32>,
}

impl Folder {
    /// The numbers of the mails that match, in order.
    pub async fn search(&mut self, what: &str) -> Result<Vec<u32>, MailError> {
        let mut found = Vec::new();
        self.command(&format!("UID SEARCH {what}"), ANSWER_BYTES, |answer| {
            if let Response::MailboxData(MailboxDatum::Search(uids)) = answer {
                found.extend(uids);
            }
        })
        .await?;
        found.sort_unstable();
        found.dedup();
        Ok(found)
    }

    /// The size and date of these mails. One that is gone is missing.
    pub async fn list(&mut self, uids: &[u32]) -> Result<Vec<Listed>, MailError> {
        let set: Vec<String> = uids.iter().map(u32::to_string).collect();
        let mut listed = Vec::new();
        let command = format!("UID FETCH {} (UID RFC822.SIZE INTERNALDATE)", set.join(","));
        self.command(&command, ANSWER_BYTES, |answer| {
            let Response::Fetch(_, attributes) = answer else {
                return;
            };
            let (mut uid, mut size, mut received_at) = (None, None, None);
            for attribute in attributes {
                match attribute {
                    AttributeValue::Uid(value) => uid = Some(*value),
                    AttributeValue::Rfc822Size(value) => size = Some(*value),
                    AttributeValue::InternalDate(value) => received_at = internal_date(value),
                    _ => {}
                }
            }
            if let (Some(uid), Some(size)) = (uid, size) {
                listed.push(Listed {
                    uid,
                    size,
                    received_at,
                });
            }
        })
        .await?;
        Ok(listed)
    }

    /// The mail as it was sent, or `None` if it is gone.
    pub async fn mail(&mut self, listed: Listed) -> Result<Option<Vec<u8>>, MailError> {
        let mut raw = None;
        let command = format!("UID FETCH {} (UID BODY.PEEK[])", listed.uid);
        let room = ANSWER_BYTES + usize::try_from(listed.size).unwrap_or(0);
        self.command(&command, room, |answer| {
            if let Response::Fetch(_, attributes) = answer
                && attributes.contains(&AttributeValue::Uid(listed.uid))
            {
                for attribute in attributes {
                    if let AttributeValue::BodySection {
                        section: None,
                        data: Some(data),
                        ..
                    } = attribute
                    {
                        raw = Some(data.to_vec());
                    }
                }
            }
        })
        .await?;
        Ok(raw)
    }

    /// Says goodbye. The server is not waited for long, because nothing depends on it.
    pub async fn close(mut self) {
        let _ = tokio::time::timeout(Duration::from_secs(5), self.session.logout()).await;
    }

    /// Runs a command, handing each answer to `take`, and fails unless the server says it is
    /// done. The library's own search and fetch do not look at that.
    async fn command(
        &mut self,
        command: &str,
        room: usize,
        mut take: impl FnMut(&Response<'_>),
    ) -> Result<(), MailError> {
        self.session.get_mut().allow(room);
        let run = async {
            let id = self.session.run_command(command).await?;
            loop {
                let answer = self
                    .session
                    .read_response()
                    .await?
                    .ok_or(MailError::Interrupted)?;
                match answer.parsed() {
                    Response::Done { tag, status, .. } if *tag == id => {
                        return match status {
                            Status::Ok => Ok(()),
                            _ => Err(MailError::Declined),
                        };
                    }
                    other => take(other),
                }
            }
        };
        tokio::time::timeout(self.step, run)
            .await
            .map_err(|_| MailError::Timeout)?
    }
}

/// `17-Jul-2026 02:44:25 -0700`, with a space before a day of one digit.
fn internal_date(text: &str) -> Option<Millis> {
    jiff::fmt::strtime::parse("%d-%b-%Y %H:%M:%S %z", text.trim())
        .and_then(|parsed| parsed.to_timestamp())
        .map(|time| time.as_millisecond())
        .ok()
}

/// Where in an answer the server is. A line that ends in `{size}` announces that many bytes of
/// anything.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    Line,
    Size(usize),
    SizeEnd(usize),
    LineEnd(usize),
    Inside(usize),
}

impl Place {
    fn after(self, byte: u8) -> Self {
        match (self, byte) {
            (Self::Inside(left), _) if left > 1 => Self::Inside(left - 1),
            (Self::Inside(_), _) => Self::Line,
            (_, b'{') => Self::Size(0),
            (Self::Size(size), b'0'..=b'9') => {
                Self::Size(size.saturating_mul(10).saturating_add((byte - b'0').into()))
            }
            (Self::Size(size), b'+') => Self::Size(size),
            (Self::Size(size), b'}') => Self::SizeEnd(size),
            (Self::SizeEnd(size), b'\r') => Self::LineEnd(size),
            (Self::LineEnd(size), b'\n') if size > 0 => Self::Inside(size),
            _ => Self::Line,
        }
    }
}

/// A connection that hands out a limited number of bytes, because the library keeps whatever
/// the server sends in memory. It also makes room for all that is announced before it arrives,
/// so an announcement counts like the bytes themselves.
#[derive(Debug)]
struct Metered {
    inner: TlsStream<TcpStream>,
    left: usize,
    place: Place,
}

impl Metered {
    fn allow(&mut self, bytes: usize) {
        self.left = bytes;
    }

    fn count(&mut self, bytes: &[u8]) -> io::Result<()> {
        for byte in bytes {
            self.left = self.left.saturating_sub(1);
            let was = self.place;
            self.place = was.after(*byte);
            if let (Place::LineEnd(_), Place::Inside(size)) = (was, self.place)
                && size > self.left
            {
                return Err(io::ErrorKind::FileTooLarge.into());
            }
        }
        Ok(())
    }
}

impl AsyncRead for Metered {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        if self.left == 0 {
            return Poll::Ready(Err(io::ErrorKind::FileTooLarge.into()));
        }
        let before = buf.filled().len();
        std::task::ready!(Pin::new(&mut self.inner).poll_read(cx, buf))?;
        Poll::Ready(self.count(&buf.filled()[before..]))
    }
}

impl AsyncWrite for Metered {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.inner).poll_write(cx, buf)
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.inner).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.inner).poll_shutdown(cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folder_names_are_written_the_way_imap_wants_them() {
        assert_eq!(modified_utf7("INBOX"), "INBOX");
        assert_eq!(modified_utf7("News & more"), "News &- more");
        assert_eq!(modified_utf7("Entw\u{fc}rfe"), "Entw&APw-rfe");
        // The example in RFC 3501.
        assert_eq!(
            modified_utf7("~peter/mail/\u{53f0}\u{5317}/\u{65e5}\u{672c}\u{8a9e}"),
            "~peter/mail/&U,BTFw-/&ZeVnLIqe-"
        );
    }

    #[test]
    fn the_date_of_arrival_is_read_with_its_offset() {
        let expected = Some(1_784_281_465_000);
        assert_eq!(internal_date("17-Jul-2026 02:44:25 -0700"), expected);
        assert_eq!(internal_date("17-Jul-2026 09:44:25 +0000"), expected);
        assert_eq!(
            internal_date(" 7-Jul-2026 09:44:25 +0000"),
            Some(1_783_417_465_000)
        );
        assert_eq!(internal_date("yesterday"), None);
    }

    #[test]
    fn announced_bytes_are_seen_wherever_the_reads_break_and_not_inside_a_mail() {
        let sizes = |answer: &[u8]| {
            let mut place = Place::Line;
            let mut sizes = Vec::new();
            for byte in answer {
                let was = place;
                place = was.after(*byte);
                if let (Place::LineEnd(_), Place::Inside(size)) = (was, place) {
                    sizes.push(size);
                }
            }
            sizes
        };
        assert_eq!(
            sizes(b"* 1 FETCH (BODY[] {9}\r\n{77}\r\nabc X {5+}\r\nhello)\r\n"),
            [9, 5]
        );
        assert_eq!(sizes(b"* OK {12} {a}\r\n{3}x\r\n{0}\r\n{8}\r\n"), [8]);
        assert_eq!(sizes(b"* {99999999999999999999999}\r\n"), [usize::MAX]);
    }

    #[test]
    fn a_refusal_that_will_pass_is_not_a_wrong_password() {
        assert!(is_passing(
            "code: None, info: Some(\"[UNAVAILABLE] Temporary authentication failure.\")"
        ));
        assert!(is_passing(
            "code: Some(Alert), info: Some(\"Too many simultaneous connections. (Failure)\")"
        ));
        assert!(!is_passing(
            "code: None, info: Some(\"[AUTHENTICATIONFAILED] Invalid credentials (Failure)\")"
        ));
    }
}
