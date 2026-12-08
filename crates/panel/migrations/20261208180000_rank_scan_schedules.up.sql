-- A setup of a GBP's, scanned again every few days: created by its person, its cost shown, never by a
-- default. Its setup is locked, so its runs compare point by point: another setup is another schedule.
CREATE TABLE rank_scan_schedules (
	id INTEGER PRIMARY KEY,
	gmb_id INTEGER NOT NULL REFERENCES gmbs (id),
	by BLOB NOT NULL REFERENCES users (user_id),
	setup TEXT NOT NULL CHECK (json_valid(setup)),
	setup_id TEXT NOT NULL CHECK (length(setup_id) = 64),
	every_days INTEGER NOT NULL CHECK (every_days IN (1, 7, 14, 30)),
	-- a run whose ATRP is this much worse than the run before raises rank_drop; NULL: none, as its person chose
	drop_by REAL CHECK (drop_by IS NULL OR drop_by > 0),
	created_at INTEGER NOT NULL,
	next_at INTEGER NOT NULL,
	stopped_at INTEGER,
	why TEXT,
	CHECK ((stopped_at IS NULL) = (why IS NULL))
) STRICT;

CREATE INDEX rank_scan_schedules_due ON rank_scan_schedules (next_at) WHERE stopped_at IS NULL;

ALTER TABLE rank_scans ADD COLUMN schedule INTEGER REFERENCES rank_scan_schedules (id);
-- how much worse its ATRP read than its schedule's run before, once that crossed the schedule's drop_by
ALTER TABLE rank_scans ADD COLUMN dropped REAL;
