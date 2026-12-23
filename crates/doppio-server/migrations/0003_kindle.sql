-- The note that Kindle had when it was last read. A person's own change is what differs from it, so
-- Kindle's next change can arrive without overwriting it. NULL is not known.
ALTER TABLE highlights ADD COLUMN kindle_note TEXT;

-- How far each Kindle book was read, for the client that reads them. No device syncs this.
CREATE TABLE kindle_books (
    user_id TEXT NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    asin    TEXT NOT NULL,
    -- What the client recorded when it last read every highlight of the book.
    marker  TEXT NOT NULL,
    read_at INTEGER NOT NULL,
    PRIMARY KEY (user_id, asin)
) STRICT, WITHOUT ROWID;
