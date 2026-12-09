DROP TRIGGER queries_history_no_delete;
DELETE FROM queries_history WHERE scheme = 'gop';
INSERT INTO queries_history (scheme, key, fetched_at, answer, request)
SELECT 'gop', key, fetched_at, answer, request FROM queries_history_legacy;
DROP TABLE queries_history_legacy;
CREATE TRIGGER queries_history_no_delete BEFORE DELETE ON queries_history
BEGIN
	SELECT RAISE(ABORT, 'a version of an answer is never dropped: DELETE refused');
END;
