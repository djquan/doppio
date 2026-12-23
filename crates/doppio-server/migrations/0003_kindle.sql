-- The note and color that Kindle had when they were last read. A person's own change is what differs
-- from them, so Kindle's next change can arrive without overwriting it. NULL is not known.
ALTER TABLE highlights ADD COLUMN kindle_note TEXT;
ALTER TABLE highlights ADD COLUMN kindle_color TEXT REFERENCES highlight_colors (name);

-- How far each Kindle book was read, for the client that reads them. No device syncs this.
CREATE TABLE kindle_books (
    user_id TEXT NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    asin    TEXT NOT NULL,
    -- What the client recorded when it last read every highlight of the book.
    marker  TEXT NOT NULL,
    read_at INTEGER NOT NULL,
    PRIMARY KEY (user_id, asin)
) STRICT, WITHOUT ROWID;
