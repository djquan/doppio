-- When the person last looked at the highlight in a review. It only ever moves forward.
ALTER TABLE highlights ADD COLUMN reviewed_at INTEGER;
