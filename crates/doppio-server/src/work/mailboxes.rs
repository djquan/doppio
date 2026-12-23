//! Checking mailboxes for new mails.

use std::sync::atomic::Ordering;

use uuid::Uuid;

use super::{DAY_MS, Work};
use crate::api::types::Millis;
use crate::error::{Error, Result};
use crate::extract::MailAnswer;
use crate::mail::{Folder, Listed, MailClient, MailError, Password, Passwords};
use crate::store::{self, CheckEnd, Cursor, DueMailbox, MailConnection, PreparedMail};

/// What the first check of a folder brings.
const FIRST_MAILS: usize = 50;
const FIRST_DAYS: i64 = 30;
/// The most one check goes through. The next one goes on at once.
const MAILS_PER_CHECK: usize = 200;
/// How many mails are listed with one command.
const LISTED_AT_ONCE: usize = 100;

const NO_PASSWORD: &str = "The app password is not on this server any more, which is normal after a backup was restored. Enter it again.";
const OWN_FAULT: &str = "Doppio could not read or store its own data. It will try again.";

/// Why a check ended before it had read everything.
enum Halt {
    Mail(MailError),
    NoPassword,
    Own,
    /// The server is stopping, or the person changed the connection.
    Moot,
}

impl From<MailError> for Halt {
    fn from(err: MailError) -> Self {
        Self::Mail(err)
    }
}

impl From<Error> for Halt {
    fn from(_: Error) -> Self {
        Self::Own
    }
}

#[derive(Default)]
struct Progress {
    passed: usize,
    /// The mail that is being fetched.
    at: Option<u32>,
}

impl Work {
    pub fn mail(&self) -> &MailClient {
        &self.0.mail
    }

    /// Keeps the password, then lets `store` record the connection. What was there before goes.
    /// It runs to its end even if the person who asked is gone by then.
    pub async fn change_connection(
        &self,
        password: Option<(Uuid, Password)>,
        store: impl FnOnce(&mut store::WriteTx<'_>) -> Result<()> + Send + 'static,
    ) -> Result<()> {
        let work = self.clone();
        tokio::spawn(async move { work.change_connection_now(password, store).await })
            .await
            .map_err(|_| Error::internal("changing the mailbox was broken off"))?
    }

    async fn change_connection_now(
        &self,
        password: Option<(Uuid, Password)>,
        store: impl FnOnce(&mut store::WriteTx<'_>) -> Result<()> + Send + 'static,
    ) -> Result<()> {
        let _one_at_a_time = self.0.connecting.lock().await;
        let failed = |err: std::io::Error| {
            tracing::error!(kind = ?err.kind(), "a mailbox password could not be stored");
            Error::internal("the password could not be stored")
        };
        if let Some((id, password)) = password {
            self.passwords().put(id, password).await.map_err(failed)?;
        }
        let stored = self.0.store.write(store).await;
        self.sweep_passwords().await?;
        stored
    }

    pub fn passwords(&self) -> &Passwords {
        &self.0.passwords
    }

    /// Removes the passwords of connections that are gone.
    pub(super) async fn sweep_passwords(&self) -> Result<()> {
        let connections = self.0.store.read(store::mail_connections).await?;
        self.passwords()
            .keep_only(connections)
            .await
            .map_err(|err| {
                Error::internal(format!(
                    "an old mailbox password could not be removed: {}",
                    err.kind()
                ))
            })
    }

    /// Checks one mailbox and records how it went. False if that could not be recorded.
    pub(super) async fn check_mailbox(&self, due: DueMailbox) -> bool {
        let host = due.connection.account.host.clone();
        let Some(_places) = self.0.limiter.acquire(&host).await else {
            return false;
        };
        let mut progress = Progress::default();
        let read = tokio::time::timeout(
            self.tuning().mail_timeout,
            self.read_mailbox(&due, &mut progress),
        )
        .await
        .unwrap_or(Err(Halt::Mail(MailError::Timeout)));
        let now = self.clock().now();
        let retry = || {
            let interval = Self::ms(self.tuning().mail_interval);
            let failures = if progress.passed > 0 { 0 } else { due.failures };
            self.retry_at(interval, failures, now)
        };
        let end = match read {
            Err(Halt::Moot) => return true,
            Ok(true) => CheckEnd::Read { next_check_at: now },
            // A long list of mails takes more than one check. That is not a failure.
            Err(Halt::Mail(MailError::Timeout)) if progress.passed > 0 => {
                CheckEnd::Read { next_check_at: now }
            }
            Ok(false) => CheckEnd::Read {
                next_check_at: now.saturating_add(Self::ms(self.tuning().mail_interval)),
            },
            Err(Halt::Mail(MailError::Refused)) => CheckEnd::Refused {
                next_check_at: retry(),
            },
            Err(Halt::Mail(err)) => CheckEnd::Failed {
                message: err.describe(),
                next_check_at: retry(),
                at: progress.at,
                progressed: progress.passed > 0,
            },
            Err(Halt::NoPassword) => CheckEnd::Stopped {
                message: NO_PASSWORD,
            },
            Err(Halt::Own) => CheckEnd::Failed {
                message: OWN_FAULT,
                next_check_at: retry(),
                at: None,
                progressed: progress.passed > 0,
            },
        };
        if !matches!(end, CheckEnd::Read { .. }) {
            tracing::warn!(host, ?end, "a mailbox check failed");
        }
        let id = due.connection.id;
        self.0
            .store
            .write(move |tx| store::finish_check(tx, id, &end, now))
            .await
            .inspect_err(|err| tracing::error!(host, %err, "saving a mailbox check failed"))
            .is_ok()
    }

    /// Stores the mails that are new. True if there are more than one check goes through.
    async fn read_mailbox(
        &self,
        due: &DueMailbox,
        progress: &mut Progress,
    ) -> std::result::Result<bool, Halt> {
        let MailConnection { id, account } = &due.connection;
        let password = match self.passwords().get(*id).await {
            Ok(Some(password)) => password,
            Ok(None) => return Err(Halt::NoPassword),
            Err(err) => {
                tracing::error!(kind = ?err.kind(), "a mailbox password could not be read");
                return Err(Halt::Own);
            }
        };
        let mut folder = self.mail().open(account, &password).await?;
        let mut uids = self.new_mails(due, &mut folder).await?;
        let more = uids.len() > MAILS_PER_CHECK;
        uids.truncate(MAILS_PER_CHECK);
        let same_numbers = due
            .cursor
            .is_some_and(|had| had.validity == folder.validity);
        let at_fault = match due.stuck.filter(|_| same_numbers) {
            Some(stuck) if uids.first() == Some(&stuck) => {
                self.hands_over_one_of(&mut folder, &uids[1..]).await?
            }
            _ => false,
        };
        for uids in uids.chunks(LISTED_AT_ONCE) {
            let listed = folder.list(uids).await?;
            for uid in uids {
                if self.0.stopping.load(Ordering::SeqCst) {
                    return Err(Halt::Moot);
                }
                let found = listed.iter().find(|mail| mail.uid == *uid);
                let mail = match found {
                    None => None,
                    Some(listed) => {
                        progress.at = Some(*uid);
                        match self.fetch_mail(&mut folder, *listed).await {
                            Err(Halt::Mail(_)) if at_fault && due.stuck == Some(*uid) => {
                                tracing::warn!(
                                    "a mail that could not be read four times was left out"
                                );
                                let (id, uid, now) = (*id, *uid, self.clock().now());
                                self.0
                                    .store
                                    .write(move |tx| store::store_mail(tx, id, uid, None, now))
                                    .await?;
                                // The connection may be broken, so the rest needs a new one.
                                return Ok(true);
                            }
                            mail => mail?,
                        }
                    }
                };
                let (id, uid, now) = (*id, *uid, self.clock().now());
                let current = self
                    .0
                    .store
                    .write(move |tx| store::store_mail(tx, id, uid, mail.as_ref(), now))
                    .await?;
                if !current {
                    return Err(Halt::Moot);
                }
                progress.passed += 1;
                progress.at = None;
            }
        }
        folder.close().await;
        Ok(more)
    }

    /// Whether the server hands over the newest of these mails that is not too large. If it does,
    /// its trouble with another one is about that one, and not an outage.
    async fn hands_over_one_of(
        &self,
        folder: &mut Folder,
        uids: &[u32],
    ) -> std::result::Result<bool, Halt> {
        let newest = &uids[uids.len().saturating_sub(LISTED_AT_ONCE)..];
        if newest.is_empty() {
            return Ok(false);
        }
        let listed = folder.list(newest).await?;
        let fits = |mail: &Listed| {
            usize::try_from(mail.size).is_ok_and(|size| size <= self.mail().limits().mail_bytes)
        };
        match listed.into_iter().filter(fits).max_by_key(|mail| mail.uid) {
            Some(mail) => Ok(folder.mail(mail).await?.is_some()),
            None => Ok(false),
        }
    }

    /// The numbers of the mails to read, oldest first.
    async fn new_mails(
        &self,
        due: &DueMailbox,
        folder: &mut Folder,
    ) -> std::result::Result<Vec<u32>, Halt> {
        let validity = folder.validity;
        if let Some(Cursor { last_uid, .. }) = due.cursor.filter(|had| had.validity == validity) {
            let Some(next) = last_uid.checked_add(1) else {
                return Ok(Vec::new());
            };
            let mut found = folder.search(&format!("UID {next}:*")).await?;
            // The range always includes the newest mail, even if its number is lower.
            found.retain(|uid| *uid > last_uid);
            return Ok(found);
        }
        let since = self.clock().now() - FIRST_DAYS * DAY_MS;
        let mut found = folder.search(&format!("SINCE {}", imap_day(since))).await?;
        found.drain(..found.len().saturating_sub(FIRST_MAILS));
        let first = match (found.first(), folder.next_uid) {
            (Some(first), _) => *first,
            (None, Some(next)) => next,
            (None, None) => {
                let all = folder.search("ALL").await?;
                all.last().map_or(1, |last| last.saturating_add(1))
            }
        };
        let cursor = Cursor {
            validity,
            last_uid: first.saturating_sub(1),
        };
        let id = due.connection.id;
        self.0
            .store
            .write(move |tx| store::begin_folder(tx, id, cursor))
            .await?;
        Ok(found)
    }

    /// The mail, ready to be stored, or `None` if it is to be left out.
    async fn fetch_mail(
        &self,
        folder: &mut Folder,
        listed: Listed,
    ) -> std::result::Result<Option<PreparedMail>, Halt> {
        let size = usize::try_from(listed.size).unwrap_or(usize::MAX);
        if size > self.mail().limits().mail_bytes {
            tracing::info!(size, "a mail was too large and was left out");
            return Ok(None);
        }
        let Some(raw) = folder.mail(listed).await? else {
            return Ok(None);
        };
        match self.extractor().mail(&raw).await {
            MailAnswer::Mail(mut mail) => {
                // Nobody can have sent it after it arrived, whatever their clock says.
                let arrived = listed.received_at.unwrap_or_else(|| self.clock().now());
                let sent = mail.entry.published_at.unwrap_or(arrived);
                mail.entry.published_at = Some(sent.min(arrived));
                Ok(Some(*mail))
            }
            MailAnswer::Nothing => {
                tracing::info!(size, "a mail had nothing to read in it and was left out");
                Ok(None)
            }
            MailAnswer::NoAnswer => Err(Halt::Own),
        }
    }
}

/// `7-Jul-2026`, the way a search wants it.
fn imap_day(at: Millis) -> String {
    jiff::Timestamp::from_millisecond(at)
        .unwrap_or_default()
        .strftime("%-d-%b-%Y")
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_search_names_the_day_in_the_words_of_imap() {
        assert_eq!(imap_day(1_783_417_465_000), "7-Jul-2026");
    }
}
