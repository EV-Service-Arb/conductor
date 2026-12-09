-- Every gop version held under a request of its own is moved aside, kept, and re-expressed under its ask's Key once,
-- when the panel next opens (the panel's …_listings.up.sql); one nothing explains is left here, `unread` its why.
CREATE TABLE queries_history_legacy (
	key BLOB NOT NULL,
	fetched_at INTEGER NOT NULL,
	answer TEXT NOT NULL,
	request TEXT NOT NULL,
	unread TEXT,
	PRIMARY KEY (key, fetched_at)
) STRICT;
INSERT INTO queries_history_legacy (key, fetched_at, answer, request)
SELECT key, fetched_at, answer, request FROM queries_history WHERE scheme = 'gop' AND request NOT LIKE '{%';
DROP TRIGGER queries_history_no_delete;
DELETE FROM queries_history WHERE scheme = 'gop' AND request NOT LIKE '{%';
CREATE TRIGGER queries_history_no_delete BEFORE DELETE ON queries_history
BEGIN
	SELECT RAISE(ABORT, 'a version of an answer is never dropped: DELETE refused');
END;
