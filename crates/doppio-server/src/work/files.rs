//! Reading stored files, taking pictures out of them, and keeping copies of them.

use std::path::PathBuf;

use super::{DAY_MS, Image, ImageError, Work};
use crate::api::types::Millis;
use crate::error::{Error, Result};
use crate::extract::FileProblem;
use crate::files::{FileImage, FileShelf, KeptFile, title_from};
use crate::store::{self, FileBody};

/// As long as daily backups are kept. Until then an older database may need the file.
const KEPT_MS: Millis = 15 * DAY_MS;

/// Why a file did not become a document.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileFailure {
    Problem(FileProblem),
    /// The parser was stopped or could not start. That can be the file's fault or a busy machine's.
    NoAnswer,
}

impl Work {
    pub fn files(&self) -> &FileShelf {
        &self.0.files
    }

    pub async fn read_file(
        &self,
        path: PathBuf,
        file: KeptFile,
        name: Option<String>,
    ) -> std::result::Result<FileBody, FileFailure> {
        let read = self
            .extractor()
            .file(path, file.kind, file.sha256.clone())
            .await
            .ok_or(FileFailure::NoAnswer)?
            .map_err(FileFailure::Problem)?;
        let mut body = read.body;
        body.title = body.title.or_else(|| title_from(name.as_deref()?));
        Ok(FileBody {
            file,
            name,
            body,
            pages: read.pages,
        })
    }

    pub async fn file_image(&self, asked: FileImage) -> std::result::Result<Image, ImageError> {
        let path = self.files().path(&asked.sha256);
        let extractor = self.extractor().clone();
        self.images()
            .get_made(&asked.address(), async move {
                match extractor.picture(path, asked.shown).await {
                    Some(bytes) if !bytes.is_empty() => Ok(bytes),
                    Some(_) => Err(ImageError::Unavailable),
                    None => Err(ImageError::Upstream),
                }
            })
            .await
    }

    /// Removes files that no document has needed for a while. Returns how many.
    pub(super) async fn sweep_files(&self, now: Millis) -> usize {
        let files = self.files().clone();
        let swept = async {
            let needed = self.0.store.read(store::needed_files).await?;
            blocking(move || files.sweep(&needed, now, KEPT_MS)).await
        };
        swept.await.unwrap_or_else(|err| {
            tracing::error!(%err, "removing old files failed");
            0
        })
    }
}

async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T> + Send + 'static,
) -> Result<T> {
    tokio::task::spawn_blocking(work)
        .await
        .unwrap_or_else(|_| Err(Error::internal("work on the files panicked")))
}
