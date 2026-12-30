-- Reuse the first server time for a retry from a device whose clock was ahead.
-- The field name includes the row kind. No article, note or tag text is kept.
CREATE TABLE early_edits (
    user_id TEXT NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    row_id TEXT NOT NULL,
    field TEXT NOT NULL,
    client_at INTEGER NOT NULL,
    server_at INTEGER NOT NULL CHECK (server_at < client_at),
    PRIMARY KEY (user_id, row_id, field, client_at)
) STRICT, WITHOUT ROWID;
