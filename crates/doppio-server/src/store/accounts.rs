use rusqlite::{Connection, OptionalExtension, params};
use uuid::Uuid;

use super::tx::WriteTx;
use crate::api::types::{ApiToken, Millis, User};
use crate::error::{Error, Result};

pub type TokenHash = [u8; 32];

#[derive(Debug, Clone)]
pub struct UserRow {
    pub id: Uuid,
    pub username: String,
    pub password_hash: String,
    pub is_admin: bool,
}

impl UserRow {
    pub fn to_api(&self) -> User {
        User {
            id: self.id,
            username: self.username.clone(),
            is_admin: self.is_admin,
        }
    }
}

const USER_COLUMNS: &str = "id, username, password_hash, is_admin";

fn user_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<UserRow> {
    let id: String = row.get(0)?;
    Ok(UserRow {
        id: parse_uuid(&id)?,
        username: row.get(1)?,
        password_hash: row.get(2)?,
        is_admin: row.get(3)?,
    })
}

pub(super) fn parse_uuid(text: &str) -> rusqlite::Result<Uuid> {
    Uuid::parse_str(text).map_err(|err| {
        rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(err))
    })
}

pub fn user_count(conn: &Connection) -> Result<i64> {
    Ok(conn.query_row("SELECT count(*) FROM users", [], |row| row.get(0))?)
}

pub fn find_user_by_name(conn: &Connection, username: &str) -> Result<Option<UserRow>> {
    Ok(conn
        .query_row(
            &format!("SELECT {USER_COLUMNS} FROM users WHERE username = ?1"),
            [username],
            user_from_row,
        )
        .optional()?)
}

pub fn find_user(conn: &Connection, id: Uuid) -> Result<Option<UserRow>> {
    Ok(conn
        .query_row(
            &format!("SELECT {USER_COLUMNS} FROM users WHERE id = ?1"),
            [id.to_string()],
            user_from_row,
        )
        .optional()?)
}

/// A new account. `first_only` makes it fail unless there are no accounts yet, which is what
/// keeps two setup requests from both becoming the admin.
pub fn create_user(
    tx: &mut WriteTx<'_>,
    id: Uuid,
    username: &str,
    password_hash: &str,
    is_admin: bool,
    first_only: bool,
    now: Millis,
) -> Result<()> {
    if first_only && user_count(tx.conn())? > 0 {
        return Err(Error::conflict("setup is already done"));
    }
    let inserted = tx.conn().execute(
        "INSERT INTO users (id, username, password_hash, is_admin, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![id.to_string(), username, password_hash, is_admin, now],
    );
    match inserted {
        Ok(_) => Ok(()),
        Err(rusqlite::Error::SqliteFailure(err, _))
            if err.code == rusqlite::ErrorCode::ConstraintViolation =>
        {
            Err(Error::conflict("that username is taken"))
        }
        Err(err) => Err(err.into()),
    }
}

pub fn set_password(tx: &mut WriteTx<'_>, user_id: Uuid, password_hash: &str) -> Result<()> {
    tx.conn().execute(
        "UPDATE users SET password_hash = ?2 WHERE id = ?1",
        params![user_id.to_string(), password_hash],
    )?;
    Ok(())
}

// Sessions

#[derive(Debug, Clone)]
pub struct Principal {
    pub user: UserRow,
    pub session_expires_at: Option<Millis>,
    pub token_id: Option<Uuid>,
    pub token_last_used_at: Option<Millis>,
    /// Only a token can be. It reads everything the person has and writes nothing.
    pub read_only: bool,
}

pub fn create_session(
    tx: &mut WriteTx<'_>,
    hash: &TokenHash,
    user_id: Uuid,
    now: Millis,
    expires_at: Millis,
) -> Result<()> {
    tx.conn().execute(
        "DELETE FROM sessions WHERE user_id = ?1 AND expires_at <= ?2",
        params![user_id.to_string(), now],
    )?;
    tx.conn().execute(
        "INSERT INTO sessions (token_hash, user_id, created_at, expires_at) VALUES (?1, ?2, ?3, ?4)",
        params![hash.as_slice(), user_id.to_string(), now, expires_at],
    )?;
    Ok(())
}

pub fn find_session(conn: &Connection, hash: &TokenHash, now: Millis) -> Result<Option<Principal>> {
    Ok(conn
        .query_row(
            "SELECT u.id, u.username, u.password_hash, u.is_admin, s.expires_at
             FROM sessions s JOIN users u ON u.id = s.user_id
             WHERE s.token_hash = ?1 AND s.expires_at > ?2",
            params![hash.as_slice(), now],
            |row| {
                Ok(Principal {
                    user: user_from_row(row)?,
                    session_expires_at: Some(row.get(4)?),
                    token_id: None,
                    token_last_used_at: None,
                    read_only: false,
                })
            },
        )
        .optional()?)
}

pub fn extend_session(tx: &mut WriteTx<'_>, hash: &TokenHash, expires_at: Millis) -> Result<()> {
    tx.conn().execute(
        "UPDATE sessions SET expires_at = ?2 WHERE token_hash = ?1",
        params![hash.as_slice(), expires_at],
    )?;
    Ok(())
}

pub fn delete_session(tx: &mut WriteTx<'_>, hash: &TokenHash) -> Result<()> {
    tx.conn().execute(
        "DELETE FROM sessions WHERE token_hash = ?1",
        [hash.as_slice()],
    )?;
    Ok(())
}

/// Ends every session of the user except `keep`.
pub fn delete_other_sessions(
    tx: &mut WriteTx<'_>,
    user_id: Uuid,
    keep: Option<&TokenHash>,
) -> Result<()> {
    tx.conn().execute(
        "DELETE FROM sessions WHERE user_id = ?1 AND token_hash IS NOT ?2",
        params![user_id.to_string(), keep.map(|hash| hash.as_slice())],
    )?;
    Ok(())
}

// API tokens

pub fn create_token(
    tx: &mut WriteTx<'_>,
    id: Uuid,
    user_id: Uuid,
    name: &str,
    read_only: bool,
    hash: &TokenHash,
    now: Millis,
) -> Result<ApiToken> {
    tx.conn().execute(
        "INSERT INTO api_tokens (id, user_id, name, read_only, token_hash, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![
            id.to_string(),
            user_id.to_string(),
            name,
            read_only,
            hash.as_slice(),
            now
        ],
    )?;
    Ok(ApiToken {
        id,
        name: name.to_owned(),
        read_only,
        created_at: now,
        last_used_at: None,
    })
}

fn token_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<ApiToken> {
    let id: String = row.get(0)?;
    Ok(ApiToken {
        id: parse_uuid(&id)?,
        name: row.get(1)?,
        read_only: row.get(2)?,
        created_at: row.get(3)?,
        last_used_at: row.get(4)?,
    })
}

pub fn list_tokens(conn: &Connection, user_id: Uuid) -> Result<Vec<ApiToken>> {
    let mut stmt = conn.prepare(
        "SELECT id, name, read_only, created_at, last_used_at FROM api_tokens
         WHERE user_id = ?1 ORDER BY created_at, id",
    )?;
    let rows = stmt.query_map([user_id.to_string()], token_from_row)?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

pub fn find_token(conn: &Connection, hash: &TokenHash) -> Result<Option<Principal>> {
    Ok(conn
        .query_row(
            "SELECT u.id, u.username, u.password_hash, u.is_admin, t.id, t.last_used_at, t.read_only
             FROM api_tokens t JOIN users u ON u.id = t.user_id
             WHERE t.token_hash = ?1",
            [hash.as_slice()],
            |row| {
                let token_id: String = row.get(4)?;
                Ok(Principal {
                    user: user_from_row(row)?,
                    session_expires_at: None,
                    token_id: Some(parse_uuid(&token_id)?),
                    token_last_used_at: row.get(5)?,
                    read_only: row.get(6)?,
                })
            },
        )
        .optional()?)
}

pub fn touch_token(tx: &mut WriteTx<'_>, id: Uuid, now: Millis) -> Result<()> {
    tx.conn().execute(
        "UPDATE api_tokens SET last_used_at = ?2 WHERE id = ?1",
        params![id.to_string(), now],
    )?;
    Ok(())
}

pub fn delete_token(tx: &mut WriteTx<'_>, user_id: Uuid, id: Uuid) -> Result<()> {
    let deleted = tx.conn().execute(
        "DELETE FROM api_tokens WHERE id = ?1 AND user_id = ?2",
        params![id.to_string(), user_id.to_string()],
    )?;
    if deleted == 0 {
        return Err(Error::not_found());
    }
    Ok(())
}

// Invites

pub fn create_invite(
    tx: &mut WriteTx<'_>,
    hash: &TokenHash,
    created_by: Uuid,
    now: Millis,
    expires_at: Millis,
) -> Result<()> {
    tx.conn()
        .execute("DELETE FROM invites WHERE expires_at <= ?1", [now])?;
    tx.conn().execute(
        "INSERT INTO invites (code_hash, created_by, expires_at) VALUES (?1, ?2, ?3)",
        params![hash.as_slice(), created_by.to_string(), expires_at],
    )?;
    Ok(())
}

/// Uses up the invite. `NotFound` for a code that never existed, was used, or has expired.
pub fn consume_invite(tx: &mut WriteTx<'_>, hash: &TokenHash, now: Millis) -> Result<()> {
    let used = tx.conn().execute(
        "DELETE FROM invites WHERE code_hash = ?1 AND expires_at > ?2",
        params![hash.as_slice(), now],
    )?;
    if used == 0 {
        return Err(Error::not_found());
    }
    Ok(())
}
