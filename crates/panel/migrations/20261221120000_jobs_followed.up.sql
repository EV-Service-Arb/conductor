-- sites' jobs (feeds::JOBS), each at its latest. tag: what its review link carries, minted here
-- once and kept.
CREATE TABLE jobs_followed (
	brand_id TEXT NOT NULL,
	lead_id TEXT NOT NULL,
	gmb_id INTEGER,
	worker_sub BLOB CHECK (length(worker_sub) = 16),
	status TEXT NOT NULL CHECK (status IN ('none', 'requested', 'held', 'booked', 'canceled', 'done', 'no_show')),
	done_at INTEGER,
	tag TEXT NOT NULL UNIQUE,
	PRIMARY KEY (brand_id, lead_id)
) STRICT;
CREATE INDEX jobs_followed_gmb ON jobs_followed (gmb_id, done_at);

CREATE TABLE jobs_cursor (
	id INTEGER PRIMARY KEY CHECK (id = 1),
	after INTEGER NOT NULL CHECK (after >= 0)
) STRICT;
INSERT INTO jobs_cursor (id, after) VALUES (1, 0);
CREATE TRIGGER jobs_cursor_forward BEFORE UPDATE ON jobs_cursor
WHEN NEW.after < OLD.after
BEGIN
	SELECT RAISE(ABORT, 'the jobs cursor only moves forward: UPDATE refused');
END;

-- The job whose link the view was opened from.
ALTER TABLE kit_views ADD COLUMN job_tag TEXT REFERENCES jobs_followed (tag);
