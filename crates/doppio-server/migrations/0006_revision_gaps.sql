-- Revisions a user's counter skipped when the server started. A device with a cursor inside a
-- gap got it from a later state of the library than this one, which means that an older
-- backup was restored, and it has to load everything again.
CREATE TABLE revision_gaps (
    user_id TEXT NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    after   INTEGER NOT NULL,
    until   INTEGER NOT NULL CHECK (until > after),
    PRIMARY KEY (user_id, after)
) STRICT, WITHOUT ROWID;
