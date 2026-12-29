-- Acknowledging the same edit twice must not undo a later change. Keep no tag text.
CREATE TABLE tag_edits (
    user_id TEXT NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    target  TEXT NOT NULL,
    edit_id BLOB NOT NULL,
    PRIMARY KEY (user_id, target, edit_id)
) WITHOUT ROWID;
