use std::sync::PoisonError;

use super::{DAY_MS, Work, has_passed};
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
            if tried.is_some_and(|at| {
                at.div_euclid(DAY_MS) == now.div_euclid(DAY_MS) && !has_passed(at, RETRY_MS, now)
            }) {
                return;
            }
            *tried = Some(now);
        }
        let database = self.0.store.path().to_owned();
        let copied = tokio::task::spawn_blocking(move || {
            store::daily_backup_is_due(&dir, now)
                .then(|| store::back_up_daily(&database, &dir, now))
        })
        .await
        .unwrap_or_else(|_| Some(Err(Error::internal("the backup panicked"))));
        match copied {
            Some(Ok(())) => tracing::info!("the database was backed up"),
            Some(Err(err)) => tracing::error!(%err, "the daily backup failed"),
            None => {}
        }
    }
}
