-- Finds a person's document by address whether or not it was deleted, so a deleted feed
-- entry is not made again. Replaces the index that covered live documents only.
DROP INDEX documents_by_url;
CREATE INDEX documents_by_url ON documents (user_id, url) WHERE url IS NOT NULL;

-- Finds the documents made from one feed entry.
CREATE INDEX documents_by_entry ON documents (feed_entry_id) WHERE feed_entry_id IS NOT NULL;
