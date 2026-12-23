//! The PDF and EPUB files people add, as they were sent.
//!
//! A file is stored under the hash of its bytes, so it never changes and is stored once, whoever
//! adds it. It is on disk before a row refers to it, and it goes some time after the last row
//! that did.

use std::collections::HashSet;
use std::fs;
use std::io;
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime};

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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum FileKind {
    Pdf,
    Epub,
}

impl FileKind {
    /// What a file is by its first bytes. Whether a ZIP file is a book shows when it is read.
    pub fn of(head: &[u8]) -> Option<Self> {
        let head = &head[..head.len().min(HEAD)];
        if head.windows(5).any(|window| window == b"%PDF-") {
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

/// A file on its way in. Dropping it removes what has arrived.
pub struct Incoming {
    path: PathBuf,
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
}

impl Drop for Incoming {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

impl FileShelf {
    pub fn open(dir: PathBuf, backups: PathBuf) -> Result<Self> {
        let arriving = dir.join("arriving");
        fs::remove_dir_all(&arriving).ok();
        private_dir(&arriving).map_err(|err| io_error("prepare the files directory", &err))?;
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
            path,
            file,
            hash: Sha256::new(),
            size: 0,
            head: Vec::new(),
        })
    }

    /// Gives the file its name, or `None` if it is neither a PDF nor an EPUB.
    pub async fn keep(&self, mut incoming: Incoming) -> Result<Option<KeptFile>> {
        let Some(kind) = FileKind::of(&incoming.head) else {
            return Ok(None);
        };
        let kept = KeptFile {
            kind,
            sha256: hex(&incoming.hash.finalize_reset()),
            size: i64::try_from(incoming.size).unwrap_or(i64::MAX),
        };
        let to = self.path(&kept.sha256);
        let shelf = Arc::clone(&self.0);
        let placed = async {
            incoming.file.flush().await?;
            incoming.file.sync_all().await?;
            tokio::task::spawn_blocking(move || {
                let _placing = shelf.placing.lock().unwrap_or_else(PoisonError::into_inner);
                // A copy that is here already is replaced too, which makes it new to `sweep`.
                fs::rename(&incoming.path, &to)?;
                fs::File::open(&shelf.dir)?.sync_all()
            })
            .await
            .map_err(io::Error::other)?
        };
        placed.await.map_err(|err| io_error("store a file", &err))?;
        Ok(Some(kept))
    }

    /// Copies the files that have no copy yet to the backups. Returns how many.
    pub fn back_up(&self) -> Result<usize> {
        let mut made = 0;
        for name in names(&self.0.dir).map_err(|err| io_error("list the files", &err))? {
            if self.copied().contains(&name) {
                continue;
            }
            let to = self.0.backups.join(&name);
            if !to.is_file() {
                copy(&self.path(&name), &to).map_err(|err| io_error("back up a file", &err))?;
                made += 1;
            }
            self.copied().insert(name);
        }
        Ok(made)
    }

    fn copied(&self) -> std::sync::MutexGuard<'_, HashSet<String>> {
        self.0.copied.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Removes the files that are not `wanted` and were there before `before`, with their copies.
    /// A copy whose file is gone for another reason stays. It may be all there is.
    pub fn sweep(&self, wanted: &HashSet<String>, before: Millis) -> Result<usize> {
        let before = SystemTime::UNIX_EPOCH
            + Duration::from_millis(u64::try_from(before).unwrap_or_default());
        let _placing = self
            .0
            .placing
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let mut removed = 0;
        for name in names(&self.0.dir).map_err(|err| io_error("list the files", &err))? {
            let path = self.path(&name);
            let old = path
                .metadata()
                .and_then(|meta| meta.modified())
                .is_ok_and(|modified| modified < before);
            if wanted.contains(&name) || !old {
                continue;
            }
            fs::remove_file(&path).map_err(|err| io_error("remove an old file", &err))?;
            match fs::remove_file(self.0.backups.join(&name)) {
                Err(err) if err.kind() != io::ErrorKind::NotFound => {
                    tracing::warn!(%err, "the copy of an old file could not be removed");
                }
                _ => {}
            }
            self.copied().remove(&name);
            removed += 1;
        }
        Ok(removed)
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

/// A file with its final name is always whole.
fn copy(from: &Path, to: &Path) -> io::Result<()> {
    let dir = to.parent().ok_or(io::ErrorKind::NotFound)?;
    private_dir(dir)?;
    let part = to.with_extension("part");
    let copied = fs::copy(from, &part)
        .and_then(|_| fs::set_permissions(&part, fs::Permissions::from_mode(0o600)))
        .and_then(|()| fs::File::open(&part)?.sync_all())
        .and_then(|()| fs::rename(&part, to))
        .and_then(|()| fs::File::open(dir)?.sync_all());
    if copied.is_err() {
        let _ = fs::remove_file(&part);
    }
    copied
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
        assert_eq!(FileKind::of(b"<!doctype html>%PDF"), None);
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
