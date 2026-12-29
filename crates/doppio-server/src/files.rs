//! The PDF and EPUB files people add, as they were sent.
//!
//! A file is stored under the hash of its bytes, so it never changes and is stored once, whoever
//! adds it. It is on disk before a row refers to it. Since when nobody needs a file is noted beside
//! the files and not in the database, because a database that was restored knows nothing about
//! what came after it.

use std::collections::HashSet;
use std::fs;
use std::io::{self, Read, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use doppio_ingest::article::BOOK_SCHEME;
use doppio_ingest::pdf::FigurePlace;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::io::AsyncWriteExt;
use url::Url;

use crate::api::types::Millis;
use crate::error::{Error, Result};

/// Enough of a file to tell what it is. A PDF may have some other bytes before its mark.
const HEAD: usize = 1024;
/// Holds a note for each file that nobody needs, with the time that was first seen.
const IDLE: &str = "idle";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum FileKind {
    Pdf,
    Epub,
}

impl FileKind {
    /// What a file is by its first bytes. Whether a ZIP file is a book shows when it is read. A web
    /// page may write about PDF files at its start.
    pub fn of(head: &[u8]) -> Option<Self> {
        let head = &head[..head.len().min(HEAD)];
        let text = head.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(head);
        if text.trim_ascii_start().starts_with(b"<") {
            None
        } else if head.windows(5).any(|window| window == b"%PDF-") {
            Some(Self::Pdf)
        } else if head.starts_with(b"PK\x03\x04") {
            Some(Self::Epub)
        } else {
            None
        }
    }

    pub fn content_type(self) -> &'static str {
        match self {
            Self::Pdf => "application/pdf",
            Self::Epub => "application/epub+zip",
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            Self::Pdf => "pdf",
            Self::Epub => "epub",
        }
    }
}

/// A file that is on the shelf.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeptFile {
    pub kind: FileKind,
    pub sha256: String,
    pub size: i64,
}

#[derive(Clone)]
pub struct FileShelf(Arc<Shelf>);

struct Shelf {
    dir: PathBuf,
    backups: PathBuf,
    /// Held while a file gets its name and while old ones are removed, so that a file that is
    /// added again just then is not lost.
    placing: Mutex<()>,
    /// What is known to have a copy, so that a backup disk that sleeps is left alone.
    copied: Mutex<HashSet<String>>,
}

/// The place of a file that is not on the shelf yet. Dropping it removes the file.
struct Arriving(PathBuf);

impl Drop for Arriving {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

/// A file on its way in.
pub struct Incoming {
    place: Arriving,
    file: tokio::fs::File,
    hash: Sha256,
    size: u64,
    head: Vec<u8>,
}

impl Incoming {
    pub async fn write(&mut self, chunk: &[u8]) -> Result<()> {
        let missing = HEAD.saturating_sub(self.head.len()).min(chunk.len());
        self.head.extend_from_slice(&chunk[..missing]);
        self.hash.update(chunk);
        self.size += chunk.len() as u64;
        self.file
            .write_all(chunk)
            .await
            .map_err(|err| io_error("store a file", &err))
    }

    pub fn size(&self) -> u64 {
        self.size
    }

    /// `None` while too little has arrived to tell.
    pub fn is_readable_kind(&self) -> Option<bool> {
        let known = FileKind::of(&self.head).is_some();
        (known || self.head.len() == HEAD).then_some(known)
    }

    /// The whole file, or `None` if it is neither a PDF nor an EPUB.
    pub async fn finish(mut self) -> Result<Option<Arrived>> {
        let Some(kind) = FileKind::of(&self.head) else {
            return Ok(None);
        };
        let synced = async {
            self.file.flush().await?;
            self.file.sync_all().await
        };
        synced.await.map_err(|err| io_error("store a file", &err))?;
        Ok(Some(Arrived {
            file: KeptFile {
                kind,
                sha256: hex(&self.hash.finalize()),
                size: i64::try_from(self.size).unwrap_or(i64::MAX),
            },
            place: self.place,
        }))
    }
}

/// A file that is here as a whole and not on the shelf yet, because nobody has read it.
pub struct Arrived {
    pub file: KeptFile,
    place: Arriving,
}

impl Arrived {
    pub fn path(&self) -> &Path {
        &self.place.0
    }
}

impl FileShelf {
    pub fn open(dir: PathBuf, backups: PathBuf) -> Result<Self> {
        let arriving = dir.join("arriving");
        fs::remove_dir_all(&arriving).ok();
        for dir in [&arriving, &dir.join(IDLE)] {
            private_dir(dir).map_err(|err| io_error("prepare the files directory", &err))?;
        }
        Ok(Self(Arc::new(Shelf {
            dir,
            backups,
            placing: Mutex::new(()),
            copied: Mutex::new(HashSet::new()),
        })))
    }

    pub fn path(&self, sha256: &str) -> PathBuf {
        self.0.dir.join(sha256)
    }

    pub fn has(&self, sha256: &str) -> bool {
        self.path(sha256).is_file()
    }

    pub async fn incoming(&self) -> Result<Incoming> {
        let path = self
            .0
            .dir
            .join("arriving")
            .join(uuid::Uuid::now_v7().to_string());
        let file = tokio::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&path)
            .await
            .map_err(|err| io_error("store a file", &err))?;
        Ok(Incoming {
            place: Arriving(path),
            file,
            hash: Sha256::new(),
            size: 0,
            head: Vec::new(),
        })
    }

    /// Puts a file on the shelf.
    pub async fn keep(&self, arrived: Arrived) -> Result<KeptFile> {
        let shelf = Arc::clone(&self.0);
        let placed = tokio::task::spawn_blocking(move || {
            let _placing = shelf.placing.lock().unwrap_or_else(PoisonError::into_inner);
            // No row refers to it yet, so `sweep` must not count the days before.
            shelf.set_needed(&arrived.file.sha256)?;
            fs::rename(arrived.path(), shelf.dir.join(&arrived.file.sha256))?;
            fs::File::open(&shelf.dir)?.sync_all()?;
            Ok(arrived.file)
        });
        placed
            .await
            .map_err(io::Error::other)
            .flatten()
            .map_err(|err| io_error("store a file", &err))
    }

    /// Copies the files that have no copy yet to the backups. Returns how many. One that cannot
    /// be copied does not keep the others from it.
    pub fn back_up(&self, recheck: bool) -> Result<usize> {
        // A missing daily snapshot can mean the entire backup disk was replaced.
        if recheck {
            self.copied().clear();
        }
        let (mut made, mut failed) = (0, None);
        for name in names(&self.0.dir).map_err(|err| io_error("list the files", &err))? {
            if self.copied().contains(&name) {
                continue;
            }
            let to = self.0.backups.join(&name);
            match copy_if_needed(&self.path(&name), &to, &name) {
                Ok(copied) => {
                    made += usize::from(copied);
                    self.copied().insert(name);
                }
                Err(err) => failed = Some(io_error("back up a file", &err)),
            }
        }
        failed.map_or(Ok(made), Err)
    }

    /// Check the bytes on the backup disk, even when the size looked right. A bad source
    /// cannot replace the copy because the digest is checked before the atomic rename.
    pub(crate) fn check_backup(&self, name: &str, size: u64) -> Result<()> {
        let dir = &self.0.backups;
        if let Err(error) = verify_original(dir, name, size) {
            if !is_hash(name) || !dir.symlink_metadata().is_ok_and(|m| m.is_dir()) {
                return Err(error);
            }
            let source = self.path(name);
            if !source
                .symlink_metadata()
                .is_ok_and(|m| m.is_file() && m.len() == size)
            {
                return Err(error);
            }
            copy_original(&source, &dir.join(name), name)
                .map_err(|err| io_error("repair a backup file", &err))?;
            verify_original(dir, name, size)?;
            tracing::warn!("repaired a damaged backup file");
        }
        Ok(())
    }

    fn copied(&self) -> std::sync::MutexGuard<'_, HashSet<String>> {
        self.0.copied.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Notes which files are not `needed`, and removes those that were not for `keep_ms`, with
    /// their copies. A copy whose file is gone for another reason stays. It may be all there is.
    pub fn sweep(&self, needed: &HashSet<String>, now: Millis, keep_ms: Millis) -> Result<usize> {
        let _placing = self
            .0
            .placing
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let mut removed = 0;
        for name in names(&self.0.dir).map_err(|err| io_error("list the files", &err))? {
            if needed.contains(&name) {
                self.0
                    .set_needed(&name)
                    .map_err(|err| io_error("note that a file is needed", &err))?;
                continue;
            }
            let since = self
                .0
                .idle_since(&name, now)
                .map_err(|err| io_error("note that a file is not needed", &err))?;
            if now - since < keep_ms {
                continue;
            }
            fs::remove_file(self.path(&name))
                .map_err(|err| io_error("remove an old file", &err))?;
            match fs::remove_file(self.0.backups.join(&name)) {
                Err(err) if err.kind() != io::ErrorKind::NotFound => {
                    tracing::warn!(%err, "the copy of an old file could not be removed");
                }
                _ => {}
            }
            self.copied().remove(&name);
            let _ = self.0.set_needed(&name);
            removed += 1;
        }
        Ok(removed)
    }
}

impl Shelf {
    fn note(&self, sha256: &str) -> PathBuf {
        self.dir.join(IDLE).join(sha256)
    }

    fn set_needed(&self, sha256: &str) -> io::Result<()> {
        match fs::remove_file(self.note(sha256)) {
            Err(err) if err.kind() != io::ErrorKind::NotFound => Err(err),
            _ => Ok(()),
        }
    }

    /// Since when nobody needs this file, which is `now` if it was not noted before.
    fn idle_since(&self, sha256: &str, now: Millis) -> io::Result<Millis> {
        let note = self.note(sha256);
        let timestamp = now.to_string();
        // An interrupted write can leave a shorter number that looks decades old.
        if let Ok(text) = fs::read_to_string(&note)
            && text.len() == timestamp.len()
            && let Ok(since) = text.parse::<Millis>()
            && (0..=now).contains(&since)
            && text == since.to_string()
        {
            return Ok(since);
        }
        fs::write(note, timestamp)?;
        Ok(now)
    }
}

fn private_dir(dir: &Path) -> io::Result<()> {
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(dir)
}

fn names(dir: &Path) -> io::Result<Vec<String>> {
    let mut names = Vec::new();
    for entry in fs::read_dir(dir)? {
        let name = entry?.file_name();
        if let Some(name) = name.to_str()
            && is_hash(name)
        {
            names.push(name.to_owned());
        }
    }
    Ok(names)
}

/// A damaged original must never replace a good backup.
fn copy_if_needed(from: &Path, to: &Path, name: &str) -> io::Result<bool> {
    let size = from.metadata()?.len();
    if to
        .symlink_metadata()
        .is_ok_and(|meta| meta.is_file() && meta.len() == size && size > 0)
    {
        return Ok(false);
    }
    copy_original(from, to, name)?;
    Ok(true)
}

fn copy_original(from: &Path, to: &Path, name: &str) -> io::Result<()> {
    let dir = to.parent().ok_or(io::ErrorKind::NotFound)?;
    private_dir(dir)?;
    if !dir.symlink_metadata()?.is_dir() {
        return Err(io::Error::other("the backup files need a directory"));
    }
    let part = to.with_extension("part");
    if let Err(err) = fs::remove_file(&part)
        && err.kind() != io::ErrorKind::NotFound
    {
        return Err(err);
    }
    let target = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&part)?;
    let copied = copy_verified(from, target, name)
        .and_then(|()| fs::rename(&part, to))
        .and_then(|()| fs::File::open(dir)?.sync_all());
    if copied.is_err() {
        let _ = fs::remove_file(&part);
    }
    copied
}

fn copy_verified(from: &Path, mut target: fs::File, name: &str) -> io::Result<()> {
    check_bytes(from, &mut target, name)?;
    target.sync_all()
}

fn original_file(dir: &Path, name: &str, size: u64) -> Result<PathBuf> {
    if !is_hash(name) {
        return Err(Error::internal("an original has an invalid file name"));
    }
    if !dir.symlink_metadata().is_ok_and(|m| m.is_dir()) {
        return Err(Error::internal("expected a directory of original files"));
    }
    let from = dir.join(name);
    let metadata = from
        .symlink_metadata()
        .map_err(|err| io_error(&format!("inspect original {name}"), &err))?;
    if !metadata.is_file() || metadata.len() != size || size == 0 {
        return Err(Error::internal(format!(
            "expected a regular file of {size} bytes for {name}"
        )));
    }
    Ok(from)
}

pub(crate) fn stage_original(dir: &Path, destination: &Path, name: &str, size: u64) -> Result<()> {
    let from = original_file(dir, name, size)?;
    copy_original(&from, &destination.join(name), name)
        .map_err(|err| io_error("stage an original", &err))
}

pub(crate) fn verify_original(dir: &Path, name: &str, size: u64) -> Result<()> {
    let from = original_file(dir, name, size)?;
    check_bytes(&from, io::sink(), name)
        .map_err(|err| io_error(&format!("verify original {name}"), &err))
}

fn check_bytes(from: &Path, mut target: impl Write, name: &str) -> io::Result<()> {
    let mut source = fs::File::open(from)?;
    let mut digest = Sha256::new();
    let mut buf = [0; 64 * 1024];
    loop {
        let n = source.read(&mut buf)?;
        if n == 0 {
            break;
        }
        digest.update(&buf[..n]);
        target.write_all(&buf[..n])?;
    }
    if hex(&digest.finalize()) != name {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "the original does not match its name",
        ));
    }
    Ok(())
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn is_hash(text: &str) -> bool {
    text.len() == 64
        && text
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

fn io_error(what: &str, err: &io::Error) -> Error {
    Error::internal(format!("cannot {what}: {err}"))
}

const SCHEME: &str = "doppio:/files/";

/// Stands for a stored file where a page to fetch has its address.
pub fn original_address(sha256: &str) -> String {
    format!("{SCHEME}{sha256}")
}

pub fn original_at(address: &str) -> Option<&str> {
    address.strip_prefix(SCHEME).filter(|rest| is_hash(rest))
}

/// A picture that comes out of a stored file. Its address goes through the same signed route as
/// those of pictures on the web.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FileImage {
    pub sha256: String,
    pub shown: Shown,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Shown {
    /// A page of a PDF or a part of one, drawn this many pixels wide.
    Page { place: FigurePlace, pixels: u16 },
    /// A picture in a book, by its place in the book.
    Picture(Url),
}

impl FileImage {
    pub fn page(sha256: &str, page: usize, pixels: u16) -> Self {
        Self::part(
            sha256,
            FigurePlace {
                page,
                x: 0.0,
                y: 0.0,
                width: 1.0,
                height: 1.0,
            },
            pixels,
        )
    }

    pub fn part(sha256: &str, place: FigurePlace, pixels: u16) -> Self {
        Self {
            sha256: sha256.to_owned(),
            shown: Shown::Page { place, pixels },
        }
    }

    pub fn address(&self) -> String {
        let start = original_address(&self.sha256);
        match &self.shown {
            Shown::Page { place, pixels } => {
                let FigurePlace {
                    page,
                    x,
                    y,
                    width,
                    height,
                } = *place;
                format!("{start}/page/{page}/{pixels}/{x:.4}/{y:.4}/{width:.4}/{height:.4}")
            }
            Shown::Picture(url) => format!("{start}/picture{}", url.path()),
        }
    }

    pub fn at(address: &str) -> Option<Self> {
        let (sha256, rest) = address.strip_prefix(SCHEME)?.split_once('/')?;
        if !is_hash(sha256) {
            return None;
        }
        let shown = if let Some(path) = rest.strip_prefix("picture/") {
            Shown::Picture(Url::parse(&format!("{BOOK_SCHEME}:/{path}")).ok()?)
        } else {
            let mut parts = rest.strip_prefix("page/")?.split('/');
            let page = parts.next()?.parse().ok()?;
            let pixels = parts.next()?.parse().ok()?;
            let mut part = || parts.next()?.parse::<f64>().ok();
            Shown::Page {
                place: FigurePlace {
                    page,
                    x: part()?,
                    y: part()?,
                    width: part()?,
                    height: part()?,
                },
                pixels,
            }
        };
        Some(Self {
            sha256: sha256.to_owned(),
            shown,
        })
    }
}

/// A title for a file that has none in it.
pub fn title_from(name: &str) -> Option<String> {
    let stem = [".pdf", ".epub"]
        .iter()
        .find_map(|end| {
            let at = name.len().checked_sub(end.len())?;
            (name.is_char_boundary(at) && name[at..].eq_ignore_ascii_case(end)).then(|| &name[..at])
        })
        .unwrap_or(name);
    let title = stem.replace('_', " ");
    let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
    (!title.is_empty()).then_some(title)
}

#[cfg(test)]
mod tests {
    use super::*;

    const HASH: &str = "9062ed9b53e969c613b590142e30c40b325d299eca9ceef0b352130a8ac22d9d";

    #[test]
    fn a_file_is_known_by_its_first_bytes() {
        assert_eq!(FileKind::of(b"%PDF-1.7\n"), Some(FileKind::Pdf));
        assert_eq!(FileKind::of(b"\x00\x00junk%PDF-1.4"), Some(FileKind::Pdf));
        assert_eq!(FileKind::of(b"PK\x03\x04rest"), Some(FileKind::Epub));
        assert_eq!(
            FileKind::of(b"\xEF\xBB\xBF\n<title>The %PDF-1.7 mark"),
            None
        );
        assert_eq!(FileKind::of(b""), None);
    }

    #[test]
    fn the_address_of_a_picture_in_a_file_reads_back() {
        let part = FigurePlace {
            page: 12,
            x: 0.125,
            y: 0.25,
            width: 0.5,
            height: 0.0625,
        };
        let picture = Url::parse("epub:/OEBPS/a%20b/%C3%A9.jpg").expect("an address");
        for image in [
            FileImage::page(HASH, 3, 1600),
            FileImage::part(HASH, part, 900),
            FileImage {
                sha256: HASH.to_owned(),
                shown: Shown::Picture(picture),
            },
        ] {
            assert_eq!(FileImage::at(&image.address()), Some(image));
        }
    }

    #[test]
    fn an_address_that_names_no_stored_file_is_refused() {
        for address in [
            "https://a.test/i.png",
            "doppio:/files/../doppio.db/page/1/900/0/0/1/1",
            "doppio:/files/9062/picture/a.png",
            &format!("doppio:/files/{HASH}/page/1"),
            &format!("doppio:/files/{HASH}/page/1/70000/0/0/1/1"),
            &format!("doppio:/files/{HASH}"),
        ] {
            assert_eq!(FileImage::at(address), None, "{address}");
        }
        assert_eq!(original_at(&original_address(HASH)), Some(HASH));
        assert_eq!(original_at("doppio:/files/../doppio.db"), None);
    }

    #[test]
    fn a_file_name_makes_a_title() {
        assert_eq!(
            title_from("Moby_Dick  or The Whale.EPUB").as_deref(),
            Some("Moby Dick or The Whale")
        );
        assert_eq!(title_from("v1.2 notes").as_deref(), Some("v1.2 notes"));
        assert_eq!(title_from(".pdf"), None);
        assert_eq!(title_from("\u{e9}").as_deref(), Some("\u{e9}"));
    }
}
