-- 1 on a tombstone made by unfollowing. Following the feed again may then make the document
-- anew, which it may not when the person deleted it themselves. The tombstone keeps its entry
-- and address, so a highlight that arrives late can bring the document back.
ALTER TABLE documents ADD COLUMN released INTEGER NOT NULL DEFAULT 0 CHECK (released IN (0, 1));
DROP INDEX documents_entry;
CREATE UNIQUE INDEX documents_entry ON documents (user_id, feed_entry_id)
    WHERE feed_entry_id IS NOT NULL AND released = 0;

-- Removing a feed entry clears feed_entry_id on its tombstones. No device sees that column, so
-- that change alone needs no revision. Without the exception, retention could never finish.
DROP TRIGGER documents_rev_update;
CREATE TRIGGER documents_rev_update BEFORE UPDATE ON documents
WHEN (new.rev IS NOT (SELECT rev FROM users WHERE id = new.user_id) OR new.rev = old.rev)
    AND NOT (new.rev = old.rev AND old.deleted_at IS NOT NULL AND new.deleted_at IS old.deleted_at
             AND old.feed_entry_id IS NOT NULL AND new.feed_entry_id IS NULL)
BEGIN
    SELECT RAISE(ABORT, 'rev must be the user''s current revision');
END;
