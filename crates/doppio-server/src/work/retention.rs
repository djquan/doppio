use std::sync::atomic::Ordering;

use super::{DAY_MS, Work};
use crate::error::Result;
use crate::store::{self, BATCH, WriteTx};

impl Work {
    /// Expires old feed documents, frees what nothing shows, and removes bodies and files nothing refers
    /// to. Each step is a short transaction, and a shutdown waits for one at most.
    pub async fn run_retention(&self) {
        let now = self.clock().now();
        *self
            .0
            .last_retention
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(now);
        let days = i64::from(self.0.retention_days);
        let cutoff = (days > 0).then(|| now - days * DAY_MS);
        let expired = match cutoff {
            Some(cutoff) => {
                self.in_batches("expiring old feed documents", move |tx| {
                    store::expire_feed_documents(tx, cutoff, now)
                })
                .await
            }
            None => 0,
        };
        let freed = self
            .in_batches("freeing old feed entries", move |tx| {
                store::compact_entries(tx, cutoff, now)
            })
            .await;
        let removed = self
            .in_batches(
                "removing unused bodies",
                store::delete_unreferenced_contents,
            )
            .await;
        let files = self.sweep_files(now).await;
        tracing::info!(expired, freed, removed, files, "retention");
    }

    /// Repeats `step` until it has nothing left to do, and returns how much it did.
    async fn in_batches<F>(&self, what: &str, step: F) -> usize
    where
        F: Fn(&mut WriteTx<'_>) -> Result<usize> + Copy + Send + 'static,
    {
        let mut done = 0;
        while !self.0.stopping.load(Ordering::SeqCst) {
            match self.0.store.write(step).await {
                Ok(count) => {
                    done += count;
                    if count < BATCH {
                        break;
                    }
                }
                Err(err) => {
                    tracing::error!(%err, "{what} failed");
                    break;
                }
            }
        }
        done
    }
}
