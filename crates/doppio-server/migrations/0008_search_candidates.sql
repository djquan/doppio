DROP INDEX documents_by_content;
CREATE INDEX documents_by_content ON documents (content_id, user_id, deleted_at);
