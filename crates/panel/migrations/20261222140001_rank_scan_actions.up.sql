-- What the model read off a scan of a GBP: one a scan, its latest.
CREATE TABLE rank_scan_actions (
	scan INTEGER PRIMARY KEY REFERENCES rank_scans (id),
	body TEXT NOT NULL CHECK (json_valid(body)),
	written_at INTEGER NOT NULL
) STRICT;
