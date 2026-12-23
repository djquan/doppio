use std::sync::PoisonError;

use super::{Work, has_passed};
use crate::api::types::Millis;
use crate::error::Error;
use crate::store;

const RETRY_MS: Millis = 60 * 60 * 1000;

impl Work {
    /// Copies the database once a day. It comes before retention, which deletes.
    pub(super) async fn back_up_if_due(&self) {
        let now = self.clock().now();
        let dir = self.0.backup_dir.clone();
        {
            let mut tried = self
                .0
                .last_backup
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            if tried.is_some_and(|at| !has_passed(at, RETRY_MS, now))
                || !store::daily_backup_is_due(&dir, now)
            {
                return;
            }
            *tried = Some(now);
        }
        let database = self.0.store.path().to_owned();
        let copied =
            tokio::task::spawn_blocking(move || store::back_up_daily(&database, &dir, now))
                .await
                .unwrap_or_else(|_| Err(Error::internal("the backup panicked")));
        match copied {
            Ok(()) => tracing::info!("the database was backed up"),
            Err(err) => tracing::error!(%err, "the daily backup failed"),
        }
    }
}
