use std::cell::LazyCell;

use rusqlite::{Connection, OptionalExtension, params};
use uuid::Uuid;

use super::feeds::PreparedEntry;
use super::text::uuid_col;
use super::{WriteTx, get_subscription};
use crate::api::types::{FeedRule, FeedRules, Location};
use crate::error::{Error, Result};

fn decode(text: &str) -> Result<Vec<FeedRule>> {
    serde_json::from_str(text).map_err(|_| Error::internal("could not read feed rules"))
}

pub fn feed_rules(conn: &Connection, user: Uuid) -> Result<FeedRules> {
    let row = conn
        .query_row(
            "SELECT version, rules FROM feed_rules WHERE user_id = ?1",
            [user.to_string()],
            |row| Ok((uuid_col(row, 0)?, row.get::<_, String>(1)?)),
        )
        .optional()?;
    let Some((version, text)) = row else {
        return Ok(FeedRules::default());
    };
    Ok(FeedRules {
        version: Some(version),
        rules: decode(&text)?,
    })
}

pub fn save_feed_rules(tx: &mut WriteTx<'_>, user: Uuid, request: FeedRules) -> Result<FeedRules> {
    let current = feed_rules(tx.conn(), user)?;
    if current.rules == request.rules {
        return Ok(current);
    }
    if current.version != request.version {
        return Err(Error::conflict(
            "Feed rules changed on another device. Reload the rules before saving.",
        ));
    }
    for rule in &request.rules {
        if let Some(id) = rule.subscription_id
            && !current.rules.contains(rule)
            && get_subscription(tx.conn(), user, id)?.is_none()
        {
            return Err(Error::not_found());
        }
    }
    let version = Uuid::now_v7();
    let text = serde_json::to_string(&request.rules)
        .map_err(|_| Error::internal("could not save feed rules"))?;
    tx.conn().execute(
        "INSERT INTO feed_rules (user_id, version, rules) VALUES (?1, ?2, ?3)
         ON CONFLICT(user_id) DO UPDATE SET version = excluded.version, rules = excluded.rules",
        params![user.to_string(), version.to_string(), text],
    )?;
    Ok(FeedRules {
        version: Some(version),
        rules: request.rules,
    })
}

#[derive(Default)]
pub(super) struct Actions {
    pub location: Option<Location>,
    pub seen: bool,
    pub tags: Vec<String>,
}

pub(super) fn actions(
    text: Option<&str>,
    subscription: Uuid,
    entry: &PreparedEntry,
) -> Result<Actions> {
    let mut actions = Actions::default();
    let Some(text) = text else { return Ok(actions) };
    let title = LazyCell::new(|| entry.title.to_lowercase());
    let excerpt = LazyCell::new(|| entry.excerpt.to_lowercase());
    let author = LazyCell::new(|| entry.author.as_deref().unwrap_or_default().to_lowercase());
    for rule in decode(text)? {
        if rule.subscription_id.is_some_and(|id| id != subscription) {
            continue;
        }
        if let Some(phrase) = rule.phrase {
            let phrase = phrase.to_lowercase();
            if !title.contains(&phrase) && !excerpt.contains(&phrase) {
                continue;
            }
        }
        if let Some(name) = rule.author
            && !author.contains(&name.to_lowercase())
        {
            continue;
        }
        actions.location = actions.location.or(rule.location);
        actions.seen |= rule.mark_seen;
        if let Some(tag) = rule.tag
            && !actions.tags.contains(&tag)
        {
            actions.tags.push(tag);
        }
    }
    Ok(actions)
}
