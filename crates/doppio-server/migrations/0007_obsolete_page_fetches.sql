-- A document keeps its row when deleted, so the foreign key cannot cancel the fetch.
-- A feed can also correct an address while a refetch of the old one is waiting.
CREATE TRIGGER cancel_document_fetch AFTER UPDATE OF deleted_at, url ON documents
WHEN new.deleted_at IS NOT NULL OR new.url IS NOT old.url BEGIN
    DELETE FROM page_fetches WHERE document_id = new.id;
END;

DELETE FROM page_fetches
WHERE EXISTS (
    SELECT 1 FROM documents d WHERE d.id = page_fetches.document_id
      AND (d.deleted_at IS NOT NULL
           OR (d.source = 'feed' AND page_fetches.url LIKE 'http%' AND page_fetches.url IS NOT d.url))
);
