-- Times are Unix milliseconds. Ids named `id` with type TEXT are UUIDv7 and appear in the API.

CREATE TABLE meta (
    key   TEXT PRIMARY KEY,
    value BLOB NOT NULL
) STRICT, WITHOUT ROWID;

-- The values a column may hold. A new one is a row here, added by a migration, so no table has to
-- be rebuilt and a server that does not know the value refuses to open the database.
CREATE TABLE document_kinds (name TEXT PRIMARY KEY) STRICT, WITHOUT ROWID;
INSERT INTO document_kinds VALUES ('article'), ('book');
CREATE TABLE document_sources (name TEXT PRIMARY KEY) STRICT, WITHOUT ROWID;
INSERT INTO document_sources VALUES ('feed'), ('saved'), ('kindle');
CREATE TABLE content_states (name TEXT PRIMARY KEY) STRICT, WITHOUT ROWID;
INSERT INTO content_states VALUES ('pending'), ('ready'), ('failed'), ('none');
CREATE TABLE locations (name TEXT PRIMARY KEY) STRICT, WITHOUT ROWID;
INSERT INTO locations VALUES ('feed'), ('inbox'), ('later'), ('archive');
CREATE TABLE highlight_sources (name TEXT PRIMARY KEY) STRICT, WITHOUT ROWID;
INSERT INTO highlight_sources VALUES ('doppio'), ('kindle');
CREATE TABLE highlight_colors (name TEXT PRIMARY KEY) STRICT, WITHOUT ROWID;
INSERT INTO highlight_colors VALUES ('yellow'), ('green'), ('blue'), ('pink');

CREATE TABLE users (
    id            TEXT PRIMARY KEY,
    username      TEXT NOT NULL UNIQUE COLLATE NOCASE,
    password_hash TEXT NOT NULL,
    is_admin      INTEGER NOT NULL CHECK (is_admin IN (0, 1)),
    rev           INTEGER NOT NULL DEFAULT 0,
    created_at    INTEGER NOT NULL
) STRICT;

CREATE TABLE sessions (
    token_hash   BLOB PRIMARY KEY,
    user_id      TEXT NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    created_at   INTEGER NOT NULL,
    expires_at   INTEGER NOT NULL
) STRICT, WITHOUT ROWID;
CREATE INDEX sessions_by_user ON sessions (user_id);

CREATE TABLE api_tokens (
    id           TEXT PRIMARY KEY,
    user_id      TEXT NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    name         TEXT NOT NULL,
    token_hash   BLOB NOT NULL UNIQUE,
    created_at   INTEGER NOT NULL,
    last_used_at INTEGER
) STRICT;
CREATE INDEX api_tokens_by_user ON api_tokens (user_id);

CREATE TABLE invites (
    code_hash  BLOB PRIMARY KEY,
    created_by TEXT NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    expires_at INTEGER NOT NULL
) STRICT, WITHOUT ROWID;

-- Never updated. A better extraction is a new row.
CREATE TABLE contents (
    id         INTEGER PRIMARY KEY,
    title      TEXT NOT NULL,
    html       TEXT NOT NULL,
    text       TEXT NOT NULL,
    word_count INTEGER NOT NULL,
    created_at INTEGER NOT NULL
) STRICT;

CREATE VIRTUAL TABLE contents_fts USING fts5 (
    title, text,
    content = 'contents', content_rowid = 'id',
    tokenize = "porter unicode61 remove_diacritics 2",
    -- A prefix query on the last word, as typed so far, reads one list instead of every longer word.
    prefix = '2 3'
);
CREATE TRIGGER contents_fts_insert AFTER INSERT ON contents BEGIN
    INSERT INTO contents_fts (rowid, title, text) VALUES (new.id, new.title, new.text);
END;
CREATE TRIGGER contents_fts_delete AFTER DELETE ON contents BEGIN
    INSERT INTO contents_fts (contents_fts, rowid, title, text) VALUES ('delete', old.id, old.title, old.text);
END;
CREATE TRIGGER contents_immutable BEFORE UPDATE ON contents BEGIN
    SELECT RAISE(ABORT, 'contents rows are immutable');
END;

CREATE TABLE feeds (
    id             INTEGER PRIMARY KEY,
    url            TEXT NOT NULL UNIQUE,
    title          TEXT NOT NULL,
    site_url       TEXT,
    etag           TEXT,
    last_modified  TEXT,
    next_poll_at   INTEGER NOT NULL,
    last_polled_at INTEGER,
    failures       INTEGER NOT NULL DEFAULT 0,
    last_error     TEXT
) STRICT;
CREATE INDEX feeds_due ON feeds (next_poll_at);

CREATE TABLE feed_entries (
    id           INTEGER PRIMARY KEY,
    feed_id      INTEGER NOT NULL REFERENCES feeds (id) ON DELETE CASCADE,
    guid         TEXT NOT NULL,
    -- Of what the feed sent, so an unchanged entry costs no write.
    fingerprint  BLOB NOT NULL,
    url          TEXT,
    title        TEXT NOT NULL,
    author       TEXT,
    image_url    TEXT,
    excerpt      TEXT NOT NULL,
    published_at INTEGER,
    content_id   INTEGER NOT NULL REFERENCES contents (id),
    created_at   INTEGER NOT NULL,
    UNIQUE (feed_id, guid)
) STRICT;
CREATE INDEX feed_entries_by_content ON feed_entries (content_id);

CREATE TABLE subscriptions (
    id         TEXT PRIMARY KEY,
    user_id    TEXT NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    feed_id    INTEGER NOT NULL REFERENCES feeds (id),
    title      TEXT,
    folder     TEXT,
    created_at INTEGER NOT NULL,
    deleted_at INTEGER,
    rev        INTEGER NOT NULL
) STRICT;
CREATE UNIQUE INDEX subscriptions_live ON subscriptions (user_id, feed_id) WHERE deleted_at IS NULL;
CREATE INDEX subscriptions_by_feed ON subscriptions (feed_id) WHERE deleted_at IS NULL;
CREATE UNIQUE INDEX subscriptions_sync ON subscriptions (user_id, rev);

-- Someone who followed since the feed was last read, and how many of its older entries they are
-- still owed. The next successful poll settles that and removes the row.
CREATE TABLE new_followers (
    subscription_id TEXT PRIMARY KEY REFERENCES subscriptions (id) ON DELETE CASCADE,
    room            INTEGER NOT NULL
) STRICT, WITHOUT ROWID;

CREATE TABLE documents (
    id              TEXT PRIMARY KEY,
    user_id         TEXT NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    kind            TEXT NOT NULL REFERENCES document_kinds (name),
    source          TEXT NOT NULL REFERENCES document_sources (name),
    external_id     TEXT,
    subscription_id TEXT REFERENCES subscriptions (id),
    feed_entry_id   INTEGER REFERENCES feed_entries (id) ON DELETE SET NULL,
    url             TEXT,
    title           TEXT NOT NULL,
    author          TEXT,
    site_name       TEXT,
    image_url       TEXT,
    excerpt         TEXT NOT NULL,
    word_count      INTEGER NOT NULL,
    published_at    INTEGER,
    content_id      INTEGER NOT NULL REFERENCES contents (id),
    content_state   TEXT NOT NULL REFERENCES content_states (name),
    location        TEXT NOT NULL REFERENCES locations (name),
    location_at     INTEGER NOT NULL,
    seen            INTEGER NOT NULL CHECK (seen IN (0, 1)),
    seen_at         INTEGER NOT NULL,
    progress        REAL NOT NULL CHECK (progress BETWEEN 0 AND 1),
    progress_at     INTEGER NOT NULL,
    tags            TEXT NOT NULL CHECK (json_valid(tags)),
    tags_at         INTEGER NOT NULL,
    -- When it reached this person: the publish date for a feed entry, the save time otherwise.
    sort_at         INTEGER NOT NULL,
    created_at      INTEGER NOT NULL,
    -- 1 when the person sent the page themselves, so nothing fetched for the feed replaces it.
    own_body        INTEGER NOT NULL DEFAULT 0 CHECK (own_body IN (0, 1)),
    deleted_at      INTEGER,
    -- 1 on a tombstone made by unfollowing. Following the feed again may then make the document
    -- anew, which it may not when the person deleted it themselves. The tombstone keeps its entry
    -- and address, so a highlight that arrives late can bring the document back.
    released        INTEGER NOT NULL DEFAULT 0 CHECK (released IN (0, 1)),
    rev             INTEGER NOT NULL
) STRICT;
CREATE UNIQUE INDEX documents_sync ON documents (user_id, rev);
CREATE INDEX documents_list ON documents (user_id, location, sort_at DESC, id DESC) WHERE deleted_at IS NULL;
CREATE INDEX documents_all ON documents (user_id, sort_at DESC, id DESC) WHERE deleted_at IS NULL;
CREATE INDEX documents_by_subscription ON documents (subscription_id, sort_at DESC, id DESC) WHERE deleted_at IS NULL;
CREATE INDEX documents_by_content ON documents (content_id);
CREATE UNIQUE INDEX documents_entry ON documents (user_id, feed_entry_id)
    WHERE feed_entry_id IS NOT NULL AND released = 0;
CREATE INDEX documents_by_entry ON documents (feed_entry_id) WHERE feed_entry_id IS NOT NULL;
-- Deleted rows count, so an import does not bring back what someone removed.
CREATE UNIQUE INDEX documents_external ON documents (user_id, source, external_id) WHERE external_id IS NOT NULL;
-- Deleted rows count, so a deleted feed entry is not made again.
CREATE INDEX documents_by_url ON documents (user_id, url) WHERE url IS NOT NULL;

CREATE TABLE highlights (
    seq            INTEGER PRIMARY KEY,
    id             TEXT NOT NULL UNIQUE,
    user_id        TEXT NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    document_id    TEXT NOT NULL REFERENCES documents (id),
    source         TEXT NOT NULL REFERENCES highlight_sources (name),
    external_id    TEXT,
    quote          TEXT NOT NULL,
    note           TEXT NOT NULL,
    color          TEXT NOT NULL REFERENCES highlight_colors (name),
    tags           TEXT NOT NULL CHECK (json_valid(tags)),
    content_id     INTEGER REFERENCES contents (id),
    anchor_start   INTEGER,
    anchor_end     INTEGER,
    -- The text around the quote. Kept without a position too, to place the highlight when a body arrives.
    anchor_prefix  TEXT,
    anchor_suffix  TEXT,
    -- Position in a source without a body, such as a Kindle location. Orders highlights in a book.
    position       INTEGER,
    highlighted_at INTEGER NOT NULL,
    -- Last change of each field group, so an offline edit of one does not lose to a later edit of another.
    note_at        INTEGER NOT NULL,
    color_at       INTEGER NOT NULL,
    tags_at        INTEGER NOT NULL,
    deleted_at     INTEGER,
    rev            INTEGER NOT NULL,
    CHECK ((anchor_start IS NULL) = (anchor_end IS NULL)),
    CHECK ((anchor_start IS NULL) = (content_id IS NULL)),
    CHECK (anchor_start IS NULL OR (anchor_start >= 0 AND anchor_start < anchor_end))
) STRICT;
CREATE UNIQUE INDEX highlights_sync ON highlights (user_id, rev);
CREATE INDEX highlights_list ON highlights (user_id, highlighted_at DESC, id DESC) WHERE deleted_at IS NULL;
CREATE INDEX highlights_by_document ON highlights (document_id) WHERE deleted_at IS NULL;
CREATE INDEX highlights_by_content ON highlights (content_id) WHERE content_id IS NOT NULL;
CREATE UNIQUE INDEX highlights_external ON highlights (user_id, source, external_id) WHERE external_id IS NOT NULL;

CREATE VIRTUAL TABLE highlights_fts USING fts5 (
    quote, note,
    content = 'highlights', content_rowid = 'seq',
    tokenize = "porter unicode61 remove_diacritics 2",
    prefix = '2 3'
);
CREATE TRIGGER highlights_fts_insert AFTER INSERT ON highlights BEGIN
    INSERT INTO highlights_fts (rowid, quote, note) VALUES (new.seq, new.quote, new.note);
END;
CREATE TRIGGER highlights_fts_delete AFTER DELETE ON highlights BEGIN
    INSERT INTO highlights_fts (highlights_fts, rowid, quote, note) VALUES ('delete', old.seq, old.quote, old.note);
END;
CREATE TRIGGER highlights_fts_update AFTER UPDATE OF quote, note ON highlights BEGIN
    INSERT INTO highlights_fts (highlights_fts, rowid, quote, note) VALUES ('delete', old.seq, old.quote, old.note);
    INSERT INTO highlights_fts (rowid, quote, note) VALUES (new.seq, new.quote, new.note);
END;

-- One row per page still to fetch, for exactly one of a saved document or a shared feed entry.
CREATE TABLE page_fetches (
    -- Never used twice. A fetch that ends after its row is gone finds nothing, where it could
    -- have found the next page's row.
    id              INTEGER PRIMARY KEY AUTOINCREMENT,
    document_id     TEXT UNIQUE REFERENCES documents (id) ON DELETE CASCADE,
    feed_entry_id   INTEGER UNIQUE REFERENCES feed_entries (id) ON DELETE CASCADE,
    url             TEXT NOT NULL,
    attempts        INTEGER NOT NULL DEFAULT 0,
    next_attempt_at INTEGER NOT NULL,
    CHECK ((document_id IS NULL) <> (feed_entry_id IS NULL))
) STRICT;
CREATE INDEX page_fetches_due ON page_fetches (next_attempt_at);

-- Revisions a user's counter skipped when the server started. A device with a cursor inside a
-- gap got it from a later state of the library than this one, which means that an older
-- backup was restored, and it has to load everything again.
CREATE TABLE revision_gaps (
    user_id TEXT NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    after   INTEGER NOT NULL,
    until   INTEGER NOT NULL CHECK (until > after),
    PRIMARY KEY (user_id, after)
) STRICT, WITHOUT ROWID;

-- A synced row can only be written with the revision its user's counter has just reached.
-- The store hands that revision out in the same transaction, so a write that skips the
-- store's helper aborts here instead of never reaching a phone.

CREATE TRIGGER documents_rev_insert BEFORE INSERT ON documents
WHEN new.rev IS NOT (SELECT rev FROM users WHERE id = new.user_id) BEGIN
    SELECT RAISE(ABORT, 'rev must be the user''s current revision');
END;
-- Removing a feed entry clears feed_entry_id on its tombstones. No device sees that column, so
-- that change alone needs no revision. Without the exception, retention could never finish.
CREATE TRIGGER documents_rev_update BEFORE UPDATE ON documents
WHEN (new.rev IS NOT (SELECT rev FROM users WHERE id = new.user_id) OR new.rev = old.rev)
    AND NOT (new.rev = old.rev AND old.deleted_at IS NOT NULL AND new.deleted_at IS old.deleted_at
             AND old.feed_entry_id IS NOT NULL AND new.feed_entry_id IS NULL)
BEGIN
    SELECT RAISE(ABORT, 'rev must be the user''s current revision');
END;

CREATE TRIGGER highlights_rev_insert BEFORE INSERT ON highlights
WHEN new.rev IS NOT (SELECT rev FROM users WHERE id = new.user_id) BEGIN
    SELECT RAISE(ABORT, 'rev must be the user''s current revision');
END;
CREATE TRIGGER highlights_rev_update BEFORE UPDATE ON highlights
WHEN new.rev IS NOT (SELECT rev FROM users WHERE id = new.user_id) OR new.rev = old.rev BEGIN
    SELECT RAISE(ABORT, 'rev must be the user''s current revision');
END;

CREATE TRIGGER subscriptions_rev_insert BEFORE INSERT ON subscriptions
WHEN new.rev IS NOT (SELECT rev FROM users WHERE id = new.user_id) BEGIN
    SELECT RAISE(ABORT, 'rev must be the user''s current revision');
END;
CREATE TRIGGER subscriptions_rev_update BEFORE UPDATE ON subscriptions
WHEN new.rev IS NOT (SELECT rev FROM users WHERE id = new.user_id) OR new.rev = old.rev BEGIN
    SELECT RAISE(ABORT, 'rev must be the user''s current revision');
END;
