-- A single conditional write keeps the order and destinations together across devices.
CREATE TABLE feed_rules (
    user_id TEXT PRIMARY KEY REFERENCES users (id) ON DELETE CASCADE,
    version TEXT NOT NULL,
    rules   TEXT NOT NULL CHECK (json_valid(rules) AND json_type(rules) = 'array')
) WITHOUT ROWID;
