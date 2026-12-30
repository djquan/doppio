-- A replacement body must not inherit an offset into the previous text.
ALTER TABLE documents ADD COLUMN position_content_id INTEGER;
ALTER TABLE documents ADD COLUMN position_offset INTEGER
    CHECK (position_offset >= 0 AND (position_offset IS NULL) = (position_content_id IS NULL));
