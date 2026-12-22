use rusqlite::{Connection, Transaction};

use crate::error::Result;

/// The next revision of one user's counter. Every write to a synced row needs one, it is spent
/// by the write, and only `WriteTx::bump` makes it. Migration 0002 makes the database refuse a
/// row stamped with anything else.
#[derive(Debug)]
#[must_use = "a revision that no row carries is a gap in the user's counter"]
pub struct Rev(i64);

impl Rev {
    pub(super) fn get(self) -> i64 {
        self.0
    }
}

/// The single writer's transaction. Callers outside `store` cannot reach the connection.
pub struct WriteTx<'a> {
    tx: Transaction<'a>,
}

impl<'a> WriteTx<'a> {
    pub(super) fn new(tx: Transaction<'a>) -> Self {
        Self { tx }
    }

    pub(super) fn into_inner(self) -> Transaction<'a> {
        self.tx
    }

    pub(super) fn conn(&self) -> &Connection {
        &self.tx
    }

    /// Takes the user's next revision. It lives and dies with this transaction, so a rollback
    /// leaves no gap.
    pub fn bump(&mut self, user_id: &str) -> Result<Rev> {
        let rev = self.tx.query_row(
            "UPDATE users SET rev = rev + 1 WHERE id = ?1 RETURNING rev",
            [user_id],
            |row| row.get(0),
        )?;
        Ok(Rev(rev))
    }
}
