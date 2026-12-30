-- Deduplicate an edit even after another device has replaced or cleared its text.
CREATE TABLE note_edits (
    user_id TEXT NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    highlight_id TEXT NOT NULL REFERENCES highlights (id) ON DELETE CASCADE,
    edit_id BLOB NOT NULL CHECK (length(edit_id) = 32),
    PRIMARY KEY (user_id, highlight_id, edit_id)
) STRICT, WITHOUT ROWID;
