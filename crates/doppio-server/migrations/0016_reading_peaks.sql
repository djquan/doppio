-- Only retain percentages that can become the furthest point after a delayed reset.
-- Positive values strictly decrease as timestamps increase. A NULL records a late
-- reset that left the visible percentage and passage unchanged.
CREATE TABLE reading_peaks (
    user_id TEXT NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    document_id TEXT NOT NULL REFERENCES documents (id) ON DELETE CASCADE,
    at INTEGER NOT NULL,
    progress REAL CHECK (progress > 0 AND progress <= 1),
    PRIMARY KEY (user_id, document_id, at)
) STRICT, WITHOUT ROWID;

INSERT INTO reading_peaks (user_id, document_id, at, progress)
SELECT user_id, id, progress_at, progress FROM documents
WHERE kind = 'article' AND position_content_id = content_id AND position_offset IS NOT NULL
  AND deleted_at IS NULL AND progress > 0;

CREATE TRIGGER forget_reading AFTER UPDATE OF content_id, deleted_at ON documents
WHEN NEW.content_id <> OLD.content_id OR NEW.deleted_at IS NOT NULL
BEGIN
    DELETE FROM reading_peaks WHERE user_id = OLD.user_id AND document_id = OLD.id;
END;
