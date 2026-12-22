-- 1 when the person sent the page themselves, so nothing fetched for the feed replaces it.
ALTER TABLE documents ADD COLUMN own_body INTEGER NOT NULL DEFAULT 0 CHECK (own_body IN (0, 1));

-- An id is never used twice. A fetch that ends after its row is gone finds nothing, where it
-- could have found the next page's row.
CREATE TABLE page_jobs (
    id              INTEGER PRIMARY KEY AUTOINCREMENT,
    document_id     TEXT UNIQUE REFERENCES documents (id) ON DELETE CASCADE,
    feed_entry_id   INTEGER UNIQUE REFERENCES feed_entries (id) ON DELETE CASCADE,
    url             TEXT NOT NULL,
    attempts        INTEGER NOT NULL DEFAULT 0,
    next_attempt_at INTEGER NOT NULL,
    CHECK ((document_id IS NULL) <> (feed_entry_id IS NULL))
) STRICT;
INSERT INTO page_jobs SELECT * FROM page_fetches;
DROP TABLE page_fetches;
ALTER TABLE page_jobs RENAME TO page_fetches;
CREATE INDEX page_fetches_due ON page_fetches (next_attempt_at);
