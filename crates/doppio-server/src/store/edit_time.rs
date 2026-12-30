use rusqlite::{OptionalExtension, params};

use super::WriteTx;
use crate::api::types::Millis;
use crate::api::validate;
use crate::error::Result;

/// A client timestamp may need capping. The cap belongs to the original edit, not each delivery.
#[derive(Debug, Clone, Copy)]
pub struct EditTime {
    pub(super) client: Option<Millis>,
    pub(super) capped: Millis,
}

impl EditTime {
    pub fn client(raw: Millis) -> Self {
        Self {
            client: Some(raw),
            capped: validate::clamp_at(raw),
        }
    }

    pub(super) fn server(at: Millis) -> Self {
        Self {
            client: None,
            capped: at,
        }
    }

    /// Called after checking ownership. The floor is the last timestamp that cannot affect
    /// this field again, even when an older progress report can raise the furthest percentage.
    pub(super) fn resolve(
        self,
        tx: &WriteTx<'_>,
        user: &str,
        id: &str,
        field: &str,
        floor: Millis,
    ) -> Result<Millis> {
        let Some(raw) = self.client.filter(|t| *t > floor) else {
            return Ok(self.capped);
        };
        let db = tx.conn();
        db.prepare_cached(
            "DELETE FROM early_edits
             WHERE user_id = ?1 AND row_id = ?2 AND field = ?3 AND client_at <= ?4",
        )?
        .execute(params![user, id, field, floor])?;
        if raw > self.capped {
            let inserted = db
                .prepare_cached(
                    "INSERT INTO early_edits (user_id, row_id, field, client_at, server_at)
                 VALUES (?1, ?2, ?3, ?4, ?5) ON CONFLICT DO NOTHING",
                )?
                .execute(params![user, id, field, raw, self.capped])?;
            if inserted != 0 {
                return Ok(self.capped);
            }
        }
        // The clock can have caught up since the first attempt.
        let first = db
            .prepare_cached(
                "SELECT server_at FROM early_edits
             WHERE user_id = ?1 AND row_id = ?2 AND field = ?3 AND client_at = ?4",
            )?
            .query_row(params![user, id, field, raw], |row| row.get(0))
            .optional()?;
        Ok(first.unwrap_or(self.capped))
    }
}
