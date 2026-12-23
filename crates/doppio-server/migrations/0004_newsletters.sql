INSERT INTO document_sources VALUES ('newsletter');

-- Where one person's newsletters arrive. While it is not connected, what names the connection is
-- NULL. The row stays, because its senders belong to it.
CREATE TABLE mailboxes (
    id              TEXT PRIMARY KEY,
    user_id         TEXT NOT NULL UNIQUE REFERENCES users (id) ON DELETE CASCADE,
    -- New each time the person connects. It names the file that holds the password, and a check
    -- that began before then stores nothing more.
    connection_id   TEXT UNIQUE,
    host            TEXT,
    port            INTEGER,
    username        TEXT,
    folder          TEXT,
    -- The server numbers the mails of a folder, and says with this when it has numbered them anew.
    uid_validity    INTEGER,
    last_uid        INTEGER,
    -- A mail that a check could not get, and how many checks in a row.
    stuck_uid       INTEGER,
    stuck_count     INTEGER NOT NULL DEFAULT 0,
    next_check_at   INTEGER NOT NULL,
    last_checked_at INTEGER,
    failures        INTEGER NOT NULL DEFAULT 0,
    -- Sign-ins refused in a row.
    refusals        INTEGER NOT NULL DEFAULT 0,
    last_error      TEXT,
    created_at      INTEGER NOT NULL,
    CHECK ((connection_id IS NULL) = (host IS NULL)
       AND (connection_id IS NULL) = (port IS NULL)
       AND (connection_id IS NULL) = (username IS NULL)
       AND (connection_id IS NULL) = (folder IS NULL)),
    CHECK ((uid_validity IS NULL) = (last_uid IS NULL))
) STRICT;
CREATE INDEX mailboxes_due ON mailboxes (next_check_at) WHERE connection_id IS NOT NULL;

-- Set for a feed that is one sender of a mailbox. Such a feed is never polled.
ALTER TABLE feeds ADD COLUMN mailbox_id TEXT REFERENCES mailboxes (id) ON DELETE CASCADE
    CHECK (mailbox_id IS NULL OR (next_poll_at = 9223372036854775807 AND url LIKE 'mail:%'));
CREATE INDEX feeds_by_mailbox ON feeds (mailbox_id) WHERE mailbox_id IS NOT NULL;
