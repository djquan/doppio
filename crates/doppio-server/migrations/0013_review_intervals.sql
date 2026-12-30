ALTER TABLE highlights ADD COLUMN review_interval_days INTEGER
    CHECK (review_interval_days BETWEEN 1 AND 365 AND reviewed_at IS NOT NULL OR review_interval_days IS NULL);

-- A retry from a fast clock must not count as another review tomorrow.
CREATE TABLE early_reviews (
    user_id TEXT NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    highlight_id TEXT NOT NULL REFERENCES highlights (id) ON DELETE CASCADE,
    client_at INTEGER NOT NULL,
    PRIMARY KEY (user_id, highlight_id, client_at)
) STRICT, WITHOUT ROWID;
