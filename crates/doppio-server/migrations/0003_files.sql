INSERT INTO document_kinds VALUES ('pdf');
INSERT INTO document_sources VALUES ('file');

-- The PDF or EPUB that a document was read from. The file itself is in the data directory, under
-- its hash, so two people who add the same file share it.
CREATE TABLE files (
    document_id TEXT PRIMARY KEY REFERENCES documents (id) ON DELETE CASCADE,
    kind        TEXT NOT NULL CHECK (kind IN ('pdf', 'epub')),
    sha256      TEXT NOT NULL,
    size        INTEGER NOT NULL,
    name        TEXT
) STRICT;
CREATE INDEX files_by_hash ON files (sha256);

-- Where the lines of a PDF's text are on its pages. It holds for that one body only.
CREATE TABLE page_layouts (
    content_id INTEGER PRIMARY KEY REFERENCES contents (id) ON DELETE CASCADE,
    pages      TEXT NOT NULL
) STRICT;
