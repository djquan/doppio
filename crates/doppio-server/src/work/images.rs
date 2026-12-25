//! The image proxy's fetching and its cache on disk.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use axum::body::Bytes;
use futures_util::FutureExt;
use futures_util::future::{BoxFuture, Shared};
use sha2::{Digest, Sha256};
use url::Url;

use super::limiter::Limiter;
use crate::error::{Error, Result};
use crate::fetch::{Conditional, FetchError, Fetcher, Kind, host_of};

#[derive(Clone, Debug)]
pub struct Image {
    pub content_type: &'static str,
    pub bytes: Bytes,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageError {
    /// Refused, missing, or not a raster image. Asking again will not help.
    Unavailable,
    /// The site failed. Asking again may help.
    Upstream,
}

/// Many more overall than for one host, so that a few hosts that never answer leave places for the
/// others. An image is 10 MB at most, which bounds the memory.
const PLACES: usize = 24;
const PLACES_PER_HOST: usize = 4;

type Pending = Shared<BoxFuture<'static, std::result::Result<Image, ImageError>>>;

struct Shelf {
    dir: PathBuf,
    cap: u64,
    total: Mutex<u64>,
    fetcher: Fetcher,
    limiter: Limiter,
    pending: Mutex<HashMap<String, Pending>>,
}

/// Takes a fetch off the pending list however it ends, a panic included.
struct Forget {
    cache: ImageCache,
    key: String,
}

impl Drop for Forget {
    fn drop(&mut self) {
        self.cache
            .0
            .pending
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&self.key);
    }
}

#[derive(Clone)]
pub struct ImageCache(Arc<Shelf>);

/// The type of a raster image by its first bytes, or `None` for anything else, SVG and HTML
/// included. The server's own word for the type is never taken from the site.
pub fn sniff(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        return Some("image/jpeg");
    }
    if bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]) {
        return Some("image/png");
    }
    if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        return Some("image/gif");
    }
    if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return Some("image/webp");
    }
    if bytes.len() >= 12 && &bytes[4..8] == b"ftyp" {
        let size = usize::try_from(u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
            .unwrap_or(0)
            .clamp(12, bytes.len().min(64));
        let brands = &bytes[8..size];
        if brands
            .chunks(4)
            .any(|brand| brand == b"avif" || brand == b"avis")
        {
            return Some("image/avif");
        }
    }
    None
}

fn key_of(address: &str) -> String {
    Sha256::digest(address.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

impl ImageCache {
    pub async fn open(dir: PathBuf, cap: u64, fetcher: Fetcher) -> Result<Self> {
        let scan = dir.clone();
        let total = tokio::task::spawn_blocking(move || {
            std::fs::create_dir_all(&scan)?;
            std::fs::remove_dir_all(scan.join("tmp")).ok();
            std::fs::create_dir_all(scan.join("tmp"))?;
            trim(&scan, cap, None)
        })
        .await
        .map_err(|_| Error::internal("scanning the image cache panicked"))?
        .map_err(|err| Error::internal(format!("cannot prepare the image cache: {err}")))?;
        Ok(Self(Arc::new(Shelf {
            dir,
            cap,
            total: Mutex::new(total),
            fetcher,
            limiter: Limiter::new(PLACES, PLACES_PER_HOST),
            pending: Mutex::new(HashMap::new()),
        })))
    }

    fn path(&self, key: &str) -> PathBuf {
        self.0.dir.join(&key[..2]).join(key)
    }

    /// The image at `address`, from disk if it is there, else fetched once however many ask.
    pub async fn get(&self, address: &str) -> std::result::Result<Image, ImageError> {
        let (cache, wanted) = (self.clone(), address.to_owned());
        self.get_made(address, async move { cache.fetch(&wanted).await })
            .await
    }

    /// The image known as `address`, from disk if it is there, else what `make` gives.
    pub async fn get_made(
        &self,
        address: &str,
        make: impl Future<Output = std::result::Result<Vec<u8>, ImageError>> + Send + 'static,
    ) -> std::result::Result<Image, ImageError> {
        let key = key_of(address);
        let shared = {
            let mut pending = self
                .0
                .pending
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            match pending.get(&key) {
                Some(shared) => shared.clone(),
                None => {
                    let cache = self.clone();
                    let owned = key.clone();
                    let task = tokio::spawn(async move {
                        let _forget = Forget {
                            cache: cache.clone(),
                            key: owned.clone(),
                        };
                        // Readers of a cached image can share the disk read as well as a fetch.
                        if let Ok(bytes) = tokio::fs::read(cache.path(&owned)).await
                            && let Some(content_type) = sniff(&bytes)
                        {
                            return Ok(Image {
                                content_type,
                                bytes: bytes.into(),
                            });
                        }
                        cache.keep(make.await?, &owned).await
                    });
                    let shared = async move { task.await.unwrap_or(Err(ImageError::Upstream)) }
                        .boxed()
                        .shared();
                    pending.insert(key.clone(), shared.clone());
                    shared
                }
            }
        };
        shared.await
    }

    async fn fetch(&self, address: &str) -> std::result::Result<Vec<u8>, ImageError> {
        let url = Url::parse(address).map_err(|_| ImageError::Unavailable)?;
        let host = host_of(&url);
        let _places = self
            .0
            .limiter
            .acquire(&host)
            .await
            .ok_or(ImageError::Upstream)?;
        let fetched = self
            .0
            .fetcher
            .get(&url, Kind::Image, Conditional::default())
            .await
            .map_err(|err| match err {
                FetchError::Timeout | FetchError::Connect | FetchError::Interrupted => {
                    ImageError::Upstream
                }
                _ => ImageError::Unavailable,
            })
            .inspect_err(|err| tracing::debug!(host, ?err, "an image could not be fetched"))?;
        match fetched.status {
            200..=299 => Ok(fetched.body),
            408 | 429 | 500..=599 => Err(ImageError::Upstream),
            _ => Err(ImageError::Unavailable),
        }
    }

    async fn keep(&self, bytes: Vec<u8>, key: &str) -> std::result::Result<Image, ImageError> {
        let content_type = sniff(&bytes).ok_or(ImageError::Unavailable)?;
        let bytes = Bytes::from(bytes);
        if bytes.len() as u64 <= self.0.cap {
            let shelf = Arc::clone(&self.0);
            let path = self.path(key);
            let copy = bytes.clone();
            let kept = tokio::task::spawn_blocking(move || shelf.store(&path, &copy)).await;
            if !matches!(kept, Ok(Ok(()))) {
                tracing::warn!("an image could not be written to the cache");
            }
        }
        Ok(Image {
            content_type,
            bytes,
        })
    }
}

impl Shelf {
    fn store(&self, path: &Path, bytes: &[u8]) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let tmp = self.dir.join("tmp").join(uuid::Uuid::now_v7().to_string());
        let written = std::fs::write(&tmp, bytes);
        // Only publication and eviction need to agree on the total. Stage large writes in parallel.
        let mut total = self.total.lock().unwrap_or_else(PoisonError::into_inner);
        if let Err(err) = written.and_then(|()| std::fs::rename(&tmp, path)) {
            let _ = std::fs::remove_file(tmp);
            return Err(err);
        }
        *total += bytes.len() as u64;
        if *total > self.cap {
            *total = trim(&self.dir, self.cap, Some(path))?;
        }
        Ok(())
    }
}

/// On startup keep everything that fits. During writes leave room for the next few images too.
fn trim(dir: &Path, cap: u64, published: Option<&Path>) -> std::io::Result<u64> {
    let mut files = listing(dir)?;
    let mut total: u64 = files.iter().map(|file| file.size).sum();
    if total > cap {
        // A smaller budget can leave files that will never fit, however new they are.
        files.sort_unstable_by_key(|file| (file.size <= cap, file.modified));
        let target = if published.is_some() {
            cap / 10 * 9
        } else {
            cap
        };
        for file in files {
            if total <= target {
                break;
            }
            if Some(file.path.as_path()) != published && std::fs::remove_file(&file.path).is_ok() {
                total -= file.size;
            }
        }
    }
    Ok(total)
}

struct CachedFile {
    path: PathBuf,
    size: u64,
    modified: std::time::SystemTime,
}

/// Every cached file, not counting the staging directory.
fn listing(dir: &Path) -> std::io::Result<Vec<CachedFile>> {
    let mut files = Vec::new();
    for shard in std::fs::read_dir(dir)? {
        let shard = shard?;
        let prefix = shard.file_name();
        if prefix.len() != 2 || !shard.file_type()?.is_dir() {
            continue;
        }
        for entry in std::fs::read_dir(shard.path())? {
            let entry = entry?;
            let name = entry.file_name();
            let key = name.as_encoded_bytes();
            if key.len() != 64
                || !key.starts_with(prefix.as_encoded_bytes())
                || !key.iter().all(u8::is_ascii_hexdigit)
            {
                continue;
            }
            let meta = entry.metadata()?;
            if meta.is_file() {
                files.push(CachedFile {
                    path: entry.path(),
                    size: meta.len(),
                    modified: meta.modified().unwrap_or(std::time::UNIX_EPOCH),
                });
            }
        }
    }
    Ok(files)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_raster_types_are_recognized_by_their_first_bytes() {
        assert_eq!(sniff(&[0xff, 0xd8, 0xff, 0xe0, 0]), Some("image/jpeg"));
        assert_eq!(
            sniff(&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0]),
            Some("image/png")
        );
        assert_eq!(sniff(b"GIF89a\x01\x00"), Some("image/gif"));
        assert_eq!(sniff(b"RIFF\x00\x00\x00\x00WEBPVP8 "), Some("image/webp"));
        assert_eq!(
            sniff(b"\x00\x00\x00\x1cftypavif\x00\x00\x00\x00mif1avif"),
            Some("image/avif")
        );
        assert_eq!(sniff(b"\x00\x00\x00\x18ftypmp42\x00\x00\x00\x00isom"), None);
        assert_eq!(sniff(b"<svg xmlns=\"http://www.w3.org/2000/svg\"/>"), None);
        assert_eq!(sniff(b"<!doctype html><html>"), None);
        assert_eq!(sniff(b"RIFF\x00\x00\x00\x00WAVEfmt "), None);
        assert_eq!(sniff(b""), None);
    }
}
