-- A percentage-only update ends the run of precise bookmarks. Replays from
-- before that update cannot increase progress on a later reading.
ALTER TABLE documents ADD COLUMN position_since INTEGER;
