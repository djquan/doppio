use rusqlite::params;
use uuid::Uuid;

use super::WriteTx;
use super::documents::last_writer_wins;
use crate::api::types::{Millis, TagEdit};
use crate::api::validate;
use crate::error::{Error, Result};

#[derive(Debug, Clone)]
pub enum TagChange {
    Replace(Vec<String>),
    Merge {
        id: Uuid,
        add: Vec<String>,
        remove: Vec<String>,
    },
}

pub(super) enum Target {
    Document(Uuid),
    Highlight(Uuid),
}

impl TagChange {
    pub fn from_request(tags: Option<Vec<String>>, edit: Option<TagEdit>) -> Result<Option<Self>> {
        let tags = tags.map(validate::tags).transpose()?;
        let Some(edit) = edit else {
            return Ok(tags.map(Self::Replace));
        };
        let tags = tags.ok_or_else(|| Error::invalid("tag_edit requires tags"))?;
        validate::client_id(edit.id)?;
        let before = validate::tags(edit.before)?;
        let add = tags
            .iter()
            .filter(|t| !before.contains(t))
            .cloned()
            .collect();
        let remove = before.into_iter().filter(|t| !tags.contains(t)).collect();
        Ok(Some(Self::Merge {
            id: edit.id,
            add,
            remove,
        }))
    }

    /// Called only after reading the live, owned row, in the same write transaction.
    pub(super) fn apply(
        self,
        tx: &WriteTx<'_>,
        user: &str,
        target: Target,
        current: &mut Vec<String>,
        clock: &mut Millis,
        at: Millis,
    ) -> Result<bool> {
        let (id, add, remove) = match self {
            Self::Replace(tags) => return Ok(last_writer_wins(current, clock, Some(tags), at)),
            Self::Merge { id, add, remove } => (id, add, remove),
        };
        if add.is_empty() && remove.is_empty() {
            return Ok(false);
        }
        let target = match target {
            Target::Document(id) => format!("document/{id}"),
            Target::Highlight(id) => format!("highlight/{id}"),
        };
        // Record even a redundant addition. A retry after a removal must leave it removed.
        let first = tx
            .conn()
            .prepare_cached(
                "INSERT INTO tag_edits (user_id, target, edit_id) VALUES (?1, ?2, ?3)
             ON CONFLICT DO NOTHING",
            )?
            .execute(params![user, target, id.as_bytes()])?;
        if first == 0 {
            return Ok(false);
        }
        let kept = current.iter().filter(|tag| !remove.contains(tag));
        let merged = super::documents::add_tags(kept, &add)?;
        if *current == merged {
            return Ok(false);
        }
        *current = merged;
        *clock = at.max(*clock);
        Ok(true)
    }
}
