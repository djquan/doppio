-- A synced row can only be written with the revision its user's counter has just reached.
-- The store hands that revision out in the same transaction, so a write that skips the
-- store's helper aborts here instead of never reaching a phone.

CREATE TRIGGER documents_rev_insert BEFORE INSERT ON documents
WHEN new.rev IS NOT (SELECT rev FROM users WHERE id = new.user_id) BEGIN
    SELECT RAISE(ABORT, 'rev must be the user''s current revision');
END;
CREATE TRIGGER documents_rev_update BEFORE UPDATE ON documents
WHEN new.rev IS NOT (SELECT rev FROM users WHERE id = new.user_id) OR new.rev = old.rev BEGIN
    SELECT RAISE(ABORT, 'rev must be the user''s current revision');
END;

CREATE TRIGGER highlights_rev_insert BEFORE INSERT ON highlights
WHEN new.rev IS NOT (SELECT rev FROM users WHERE id = new.user_id) BEGIN
    SELECT RAISE(ABORT, 'rev must be the user''s current revision');
END;
CREATE TRIGGER highlights_rev_update BEFORE UPDATE ON highlights
WHEN new.rev IS NOT (SELECT rev FROM users WHERE id = new.user_id) OR new.rev = old.rev BEGIN
    SELECT RAISE(ABORT, 'rev must be the user''s current revision');
END;

CREATE TRIGGER subscriptions_rev_insert BEFORE INSERT ON subscriptions
WHEN new.rev IS NOT (SELECT rev FROM users WHERE id = new.user_id) BEGIN
    SELECT RAISE(ABORT, 'rev must be the user''s current revision');
END;
CREATE TRIGGER subscriptions_rev_update BEFORE UPDATE ON subscriptions
WHEN new.rev IS NOT (SELECT rev FROM users WHERE id = new.user_id) OR new.rev = old.rev BEGIN
    SELECT RAISE(ABORT, 'rev must be the user''s current revision');
END;
