use super::{DAY_MS, Work};
use crate::store::{self, BATCH};

impl Work {
    /// Expires old feed documents, frees what nothing shows, and removes bodies nothing refers
    /// to. Each step is a short transaction.
    pub async fn run_retention(&self) {
        let now = self.clock().now();
        *self
            .0
            .last_retention
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(now);
        let days = i64::from(self.0.retention_days);
        let cutoff = (days > 0).then(|| now - days * DAY_MS);
        let mut expired = 0;
        if let Some(cutoff) = cutoff {
            loop {
                let done = self
                    .0
                    .store
                    .write(move |tx| store::expire_feed_documents(tx, cutoff, now))
                    .await;
                match done {
                    Ok(count) => {
                        expired += count;
                        if count < BATCH {
                            break;
                        }
                    }
                    Err(err) => {
                        tracing::error!(%err, "expiring old feed documents failed");
                        break;
                    }
                }
            }
        }
        let mut freed = 0;
        loop {
            match self
                .0
                .store
                .write(move |tx| store::compact_entries(tx, cutoff, now))
                .await
            {
                Ok(count) => {
                    freed += count;
                    if count < BATCH {
                        break;
                    }
                }
                Err(err) => {
                    tracing::error!(%err, "freeing old feed entries failed");
                    break;
                }
            }
        }
        let mut removed = 0;
        loop {
            match self
                .0
                .store
                .write(store::delete_unreferenced_contents)
                .await
            {
                Ok(count) => {
                    removed += count;
                    if count < BATCH {
                        break;
                    }
                }
                Err(err) => {
                    tracing::error!(%err, "removing unused bodies failed");
                    break;
                }
            }
        }
        tracing::info!(expired, freed, removed, "retention");
    }
}
