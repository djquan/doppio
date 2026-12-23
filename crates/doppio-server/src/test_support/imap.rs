//! A mail server that speaks IMAP over TLS on a real port and keeps its own mailbox, for tests.
//! It does what RFC 3501 says for the commands it knows. Among them are ones that change a
//! mailbox, so a client that uses them by mistake leaves traces here.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::net::SocketAddr;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use rustls::{ClientConfig, RootCertStore, ServerConfig};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::JoinHandle;
use tokio_rustls::TlsAcceptor;
use tokio_rustls::server::TlsStream;

/// The name on the certificate.
pub const HOST: &str = "localhost";
const CERTIFICATE: &[u8] = include_bytes!("localhost.crt");
const KEY: &[u8] = include_bytes!("localhost.key");

fn provider() -> Arc<rustls::crypto::CryptoProvider> {
    Arc::new(rustls::crypto::aws_lc_rs::default_provider())
}

/// Trusts the certificate of this server and no other, for `Runtime::mail_tls`.
pub fn trust() -> Arc<ClientConfig> {
    let mut roots = RootCertStore::empty();
    roots
        .add(CertificateDer::from_pem_slice(CERTIFICATE).expect("a certificate"))
        .expect("a usable certificate");
    let config = ClientConfig::builder_with_provider(provider())
        .with_safe_default_protocol_versions()
        .expect("protocol versions")
        .with_root_certificates(roots)
        .with_no_client_auth();
    Arc::new(config)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredMail {
    pub uid: u32,
    pub raw: Vec<u8>,
    /// Unix milliseconds.
    pub received_at: i64,
    pub flags: BTreeSet<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MailFolder {
    pub validity: u32,
    pub next_uid: u32,
    pub mails: Vec<StoredMail>,
}

impl Default for MailFolder {
    fn default() -> Self {
        Self {
            validity: 1,
            next_uid: 1,
            mails: Vec::new(),
        }
    }
}

/// What goes wrong on purpose.
#[derive(Debug, Clone, Default)]
pub struct Faults {
    /// Every sign-in is answered with this instead.
    pub sign_in: Option<&'static str>,
    /// The connection breaks in the middle of these mails.
    pub break_at: BTreeSet<u32>,
    /// Asking for these mails is answered with a NO.
    pub refuse: BTreeSet<u32>,
    /// The list gives this as the size of every mail.
    pub claimed_size: Option<u32>,
    /// Each command is answered only after this long.
    pub delay: Duration,
    /// The first line is this instead of a greeting.
    pub greeting: Option<&'static str>,
}

#[derive(Default)]
struct State {
    accounts: HashMap<String, (String, BTreeMap<String, MailFolder>)>,
    faults: Faults,
    /// Each command as it came, without what a sign-in holds.
    commands: Vec<String>,
    connections: usize,
}

pub struct ImapServer {
    pub addr: SocketAddr,
    state: Arc<Mutex<State>>,
    accepting: JoinHandle<()>,
}

fn lock(state: &Mutex<State>) -> MutexGuard<'_, State> {
    state.lock().unwrap_or_else(PoisonError::into_inner)
}

impl ImapServer {
    pub async fn start() -> Self {
        Self::start_at("127.0.0.1:0".parse().expect("an address")).await
    }

    pub async fn start_at(addr: SocketAddr) -> Self {
        let config = ServerConfig::builder_with_provider(provider())
            .with_safe_default_protocol_versions()
            .expect("protocol versions")
            .with_no_client_auth()
            .with_single_cert(
                vec![CertificateDer::from_pem_slice(CERTIFICATE).expect("a certificate")],
                PrivateKeyDer::from_pem_slice(KEY).expect("a key"),
            )
            .expect("a usable certificate");
        let acceptor = TlsAcceptor::from(Arc::new(config));
        let listener = TcpListener::bind(addr).await.expect("a port");
        let addr = listener.local_addr().expect("its address");
        let state = Arc::new(Mutex::new(State::default()));
        let shared = Arc::clone(&state);
        let accepting = tokio::spawn(async move {
            while let Ok((tcp, _)) = listener.accept().await {
                lock(&shared).connections += 1;
                let (acceptor, state) = (acceptor.clone(), Arc::clone(&shared));
                tokio::spawn(async move { serve(tcp, acceptor, state).await });
            }
        });
        Self {
            addr,
            state,
            accepting,
        }
    }

    /// Adds an account with an empty INBOX.
    pub fn add_account(&self, username: &str, password: &str) {
        let folders = BTreeMap::from([("INBOX".to_owned(), MailFolder::default())]);
        lock(&self.state)
            .accounts
            .insert(username.to_owned(), (password.to_owned(), folders));
    }

    pub fn set_password(&self, username: &str, password: &str) {
        let mut state = lock(&self.state);
        state.accounts.get_mut(username).expect("the account").0 = password.to_owned();
    }

    /// Changes a folder, which is made if there is none with this name.
    pub fn with_folder<T>(
        &self,
        username: &str,
        folder: &str,
        change: impl FnOnce(&mut MailFolder) -> T,
    ) -> T {
        let mut state = lock(&self.state);
        let account = state.accounts.get_mut(username).expect("the account");
        change(account.1.entry(folder.to_owned()).or_default())
    }

    pub fn remove_folder(&self, username: &str, folder: &str) {
        let mut state = lock(&self.state);
        let account = state.accounts.get_mut(username).expect("the account");
        account.1.remove(folder);
    }

    /// Puts a mail in a folder and returns its number.
    pub fn deliver(&self, username: &str, folder: &str, raw: &[u8], received_at: i64) -> u32 {
        self.with_folder(username, folder, |folder| {
            let uid = folder.next_uid;
            folder.next_uid += 1;
            folder.mails.push(StoredMail {
                uid,
                raw: raw.to_vec(),
                received_at,
                flags: BTreeSet::new(),
            });
            uid
        })
    }

    pub fn folder(&self, username: &str, folder: &str) -> MailFolder {
        self.with_folder(username, folder, |folder| folder.clone())
    }

    pub fn break_with(&self, faults: Faults) {
        lock(&self.state).faults = faults;
    }

    /// The commands since the last call.
    pub fn take_commands(&self) -> Vec<String> {
        std::mem::take(&mut lock(&self.state).commands)
    }

    pub fn connections(&self) -> usize {
        lock(&self.state).connections
    }
}

impl Drop for ImapServer {
    fn drop(&mut self) {
        self.accepting.abort();
    }
}

/// The words of a command. A quoted one may have spaces in it, and brackets and parentheses keep
/// together what is in them.
fn words(line: &str) -> Vec<String> {
    let (mut out, mut word) = (Vec::new(), String::new());
    let (mut quoted, mut depth, mut any) = (false, 0, false);
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' if quoted => word.extend(chars.next()),
            '"' => {
                quoted = !quoted;
                any = true;
            }
            ' ' if !quoted && depth == 0 => {
                if any || !word.is_empty() {
                    out.push(std::mem::take(&mut word));
                }
                any = false;
            }
            _ => {
                if !quoted {
                    depth += i32::from(matches!(c, '(' | '['));
                    depth -= i32::from(matches!(c, ')' | ']'));
                }
                word.push(c);
            }
        }
    }
    if any || !word.is_empty() {
        out.push(word);
    }
    out
}

fn in_set(set: &str, uid: u32, newest: u32) -> bool {
    let number = |text: &str| {
        if text == "*" {
            newest
        } else {
            text.parse().unwrap_or(0)
        }
    };
    set.split(',').any(|part| match part.split_once(':') {
        Some((from, to)) => {
            let (from, to) = (number(from), number(to));
            // RFC 3501: the order of the two does not matter.
            (from.min(to)..=from.max(to)).contains(&uid)
        }
        None => number(part) == uid,
    })
}

fn day_of(at: i64) -> jiff::civil::Date {
    jiff::tz::Offset::UTC
        .to_datetime(jiff::Timestamp::from_millisecond(at).expect("a time"))
        .date()
}

struct Opened {
    folder: String,
    read_only: bool,
}

struct Connection {
    stream: BufReader<TlsStream<TcpStream>>,
    state: Arc<Mutex<State>>,
    user: Option<String>,
    opened: Option<Opened>,
}

async fn serve(tcp: TcpStream, acceptor: TlsAcceptor, state: Arc<Mutex<State>>) {
    let Ok(stream) = acceptor.accept(tcp).await else {
        return;
    };
    let mut connection = Connection {
        stream: BufReader::new(stream),
        state,
        user: None,
        opened: None,
    };
    // A client that goes away in the middle is not a failure of this server.
    let _ = connection.run().await;
}

impl Connection {
    fn state(&self) -> MutexGuard<'_, State> {
        lock(&self.state)
    }

    async fn say(&mut self, line: &str) -> std::io::Result<()> {
        self.stream.write_all(line.as_bytes()).await?;
        self.stream.write_all(b"\r\n").await?;
        self.stream.flush().await
    }

    async fn run(&mut self) -> std::io::Result<()> {
        let greeting = self.state().faults.greeting;
        self.say(greeting.unwrap_or("* OK [CAPABILITY IMAP4rev1] ready"))
            .await?;
        loop {
            let mut line = String::new();
            if (&mut self.stream)
                .take(64 * 1024)
                .read_line(&mut line)
                .await?
                == 0
            {
                return Ok(());
            }
            let words = words(line.trim_end());
            let [tag, rest @ ..] = words.as_slice() else {
                return Ok(());
            };
            let verb = rest.first().map_or("", String::as_str).to_uppercase();
            let shown = if verb == "LOGIN" {
                "LOGIN"
            } else {
                line.trim_end().split_once(' ').map_or("", |(_, rest)| rest)
            };
            let delay = {
                let mut state = self.state();
                state.commands.push(shown.to_owned());
                state.faults.delay
            };
            tokio::time::sleep(delay).await;
            let done = self.answer(&verb, &rest[1.min(rest.len())..]).await?;
            let Some(done) = done else { return Ok(()) };
            self.say(&format!("{tag} {done}")).await?;
            if verb == "LOGOUT" {
                return self.stream.shutdown().await;
            }
        }
    }

    /// Sends what comes before the last line of the answer, and returns that line. `None` breaks
    /// the connection.
    async fn answer(&mut self, verb: &str, args: &[String]) -> std::io::Result<Option<String>> {
        let ok = |text: &str| Ok(Some(format!("OK {text}")));
        match (verb, args) {
            ("CAPABILITY", _) => {
                self.say("* CAPABILITY IMAP4rev1").await?;
                ok("done")
            }
            ("NOOP", _) => ok("done"),
            ("LOGOUT", _) => {
                self.say("* BYE see you").await?;
                ok("done")
            }
            ("LOGIN", [username, password]) => {
                let (fault, known) = {
                    let state = self.state();
                    let known = state
                        .accounts
                        .get(username)
                        .is_some_and(|(right, _)| right == password);
                    (state.faults.sign_in, known)
                };
                if let Some(fault) = fault {
                    return Ok(Some(fault.to_owned()));
                }
                if !known {
                    return Ok(Some(
                        "NO [AUTHENTICATIONFAILED] Invalid credentials (Failure)".to_owned(),
                    ));
                }
                self.user = Some(username.clone());
                ok("signed in")
            }
            _ if self.user.is_none() => Ok(Some("BAD sign in first".to_owned())),
            ("SELECT" | "EXAMINE", [name]) => self.open(name, verb == "EXAMINE").await,
            _ if self.opened.is_none() => Ok(Some("BAD no folder is open".to_owned())),
            ("UID", [verb, args @ ..]) => match (verb.to_uppercase().as_str(), args) {
                ("SEARCH", keys) => self.search(keys).await,
                ("FETCH", [set, items]) => self.fetch(set, items).await,
                ("STORE", [set, _, flags]) => self.store(set, flags).await,
                _ => Ok(Some("BAD unknown command".to_owned())),
            },
            ("EXPUNGE" | "CLOSE", _) => {
                self.change(|folder| {
                    folder
                        .mails
                        .retain(|mail| !mail.flags.contains("\\Deleted"));
                });
                ok("done")
            }
            _ => Ok(Some("BAD unknown command".to_owned())),
        }
    }

    /// What is in the open folder. Nothing before one is open.
    fn current(&self) -> MailFolder {
        let (Some(user), Some(opened)) = (&self.user, &self.opened) else {
            return MailFolder::default();
        };
        let state = self.state();
        state
            .accounts
            .get(user)
            .and_then(|(_, folders)| folders.get(&opened.folder).cloned())
            .unwrap_or_default()
    }

    /// Changes the open folder, unless it was opened for reading only.
    fn change(&self, change: impl FnOnce(&mut MailFolder)) {
        let (Some(user), Some(opened)) = (&self.user, &self.opened) else {
            return;
        };
        if opened.read_only {
            return;
        }
        let mut state = self.state();
        if let Some((_, folders)) = state.accounts.get_mut(user)
            && let Some(folder) = folders.get_mut(&opened.folder)
        {
            change(folder);
        }
    }

    async fn open(&mut self, name: &str, read_only: bool) -> std::io::Result<Option<String>> {
        let name = if name.eq_ignore_ascii_case("INBOX") {
            "INBOX"
        } else {
            name
        };
        self.opened = None;
        let known = {
            let state = self.state();
            let user = self.user.as_ref().expect("signed in");
            state.accounts[user].1.contains_key(name)
        };
        if !known {
            return Ok(Some(
                "NO [NONEXISTENT] Unknown Mailbox (Failure)".to_owned(),
            ));
        }
        self.opened = Some(Opened {
            folder: name.to_owned(),
            read_only,
        });
        let folder = self.current();
        self.say("* FLAGS (\\Answered \\Flagged \\Deleted \\Seen \\Draft)")
            .await?;
        self.say(&format!("* {} EXISTS", folder.mails.len()))
            .await?;
        self.say("* 0 RECENT").await?;
        self.say(&format!(
            "* OK [UIDVALIDITY {}] UIDs valid",
            folder.validity
        ))
        .await?;
        self.say(&format!("* OK [UIDNEXT {}] next", folder.next_uid))
            .await?;
        let access = if read_only { "READ-ONLY" } else { "READ-WRITE" };
        Ok(Some(format!("OK [{access}] open")))
    }

    async fn search(&mut self, keys: &[String]) -> std::io::Result<Option<String>> {
        let folder = self.current();
        let newest = folder.mails.last().map_or(0, |mail| mail.uid);
        let mut keys = keys.iter();
        let mut found: Vec<&StoredMail> = folder.mails.iter().collect();
        while let Some(key) = keys.next() {
            match key.to_uppercase().as_str() {
                "ALL" => {}
                "UID" => {
                    let set = keys.next().map_or("", String::as_str);
                    found.retain(|mail| in_set(set, mail.uid, newest));
                }
                "SINCE" => {
                    let day = keys.next().map_or("", String::as_str);
                    let Ok(day) = jiff::civil::Date::strptime("%d-%b-%Y", day) else {
                        return Ok(Some("BAD that is not a day".to_owned()));
                    };
                    found.retain(|mail| day_of(mail.received_at) >= day);
                }
                _ => return Ok(Some("BAD unknown search".to_owned())),
            }
        }
        let uids: Vec<String> = found.iter().map(|mail| mail.uid.to_string()).collect();
        self.say(format!("* SEARCH {}", uids.join(" ")).trim_end())
            .await?;
        Ok(Some("OK done".to_owned()))
    }

    async fn fetch(&mut self, set: &str, items: &str) -> std::io::Result<Option<String>> {
        let folder = self.current();
        let faults = self.state().faults.clone();
        let newest = folder.mails.last().map_or(0, |mail| mail.uid);
        let items = words(items.trim_start_matches('(').trim_end_matches(')'));
        for (index, mail) in folder.mails.iter().enumerate() {
            if !in_set(set, mail.uid, newest) {
                continue;
            }
            let mut parts = vec![format!("UID {}", mail.uid).into_bytes()];
            for item in &items {
                match item.to_uppercase().as_str() {
                    "UID" => {}
                    "FLAGS" => {
                        let flags: Vec<&str> = mail.flags.iter().map(String::as_str).collect();
                        parts.push(format!("FLAGS ({})", flags.join(" ")).into_bytes());
                    }
                    "RFC822.SIZE" => {
                        let size = u32::try_from(mail.raw.len()).unwrap_or(u32::MAX);
                        let size = faults.claimed_size.unwrap_or(size);
                        parts.push(format!("RFC822.SIZE {size}").into_bytes());
                    }
                    "INTERNALDATE" => {
                        let at = jiff::Timestamp::from_millisecond(mail.received_at)
                            .expect("a time")
                            .strftime("%e-%b-%Y %H:%M:%S +0000");
                        parts.push(format!("INTERNALDATE \"{at}\"").into_bytes());
                    }
                    name @ ("BODY[]" | "BODY.PEEK[]") => {
                        if faults.refuse.contains(&mail.uid) {
                            return Ok(Some("NO this one cannot be read".to_owned()));
                        }
                        let mut part = format!("BODY[] {{{}}}\r\n", mail.raw.len()).into_bytes();
                        if faults.break_at.contains(&mail.uid) {
                            part.extend(&mail.raw[..mail.raw.len() / 2]);
                            self.stream
                                .write_all(format!("* {} FETCH (", index + 1).as_bytes())
                                .await?;
                            self.stream.write_all(&part).await?;
                            self.stream.flush().await?;
                            return Ok(None);
                        }
                        part.extend(&mail.raw);
                        parts.push(part);
                        if name == "BODY[]" {
                            let uid = mail.uid;
                            self.change(|folder| {
                                for mail in &mut folder.mails {
                                    if mail.uid == uid {
                                        mail.flags.insert("\\Seen".to_owned());
                                    }
                                }
                            });
                        }
                    }
                    _ => return Ok(Some("BAD unknown item".to_owned())),
                }
            }
            let mut answer = format!("* {} FETCH (", index + 1).into_bytes();
            answer.extend(parts.join(&b' '));
            answer.extend(b")\r\n");
            self.stream.write_all(&answer).await?;
        }
        self.stream.flush().await?;
        Ok(Some("OK done".to_owned()))
    }

    async fn store(&mut self, set: &str, flags: &str) -> std::io::Result<Option<String>> {
        let newest = self.current().mails.last().map_or(0, |mail| mail.uid);
        let flags = words(flags.trim_start_matches('(').trim_end_matches(')'));
        self.change(|folder| {
            for mail in &mut folder.mails {
                if in_set(set, mail.uid, newest) {
                    mail.flags.extend(flags.iter().cloned());
                }
            }
        });
        Ok(Some("OK done".to_owned()))
    }
}
