-- no-transaction
PRAGMA foreign_keys = OFF;

BEGIN IMMEDIATE;

DELETE FROM rank_scan_cells WHERE scan IN (SELECT id FROM rank_scans WHERE gmb_id IS NULL);
DELETE FROM rank_scans WHERE gmb_id IS NULL;

CREATE TABLE rank_scans_old (
	id INTEGER PRIMARY KEY,
	gmb_id INTEGER NOT NULL REFERENCES gmbs (id),
	by BLOB NOT NULL REFERENCES users (user_id),
	setup TEXT NOT NULL CHECK (json_valid(setup)),
	setup_id TEXT NOT NULL CHECK (length(setup_id) = 64),
	started_at INTEGER NOT NULL,
	ended_at INTEGER,
	state TEXT NOT NULL CHECK (state IN ('queued', 'running', 'done', 'partial', 'cancelled', 'failed')),
	why TEXT,
	searches INTEGER NOT NULL CHECK (searches >= 0),
	rivals INTEGER NOT NULL CHECK (rivals >= 0),
	spent INTEGER NOT NULL CHECK (spent >= 0),
	schedule INTEGER REFERENCES rank_scan_schedules (id),
	dropped REAL,
	CHECK ((ended_at IS NULL) = (state IN ('queued', 'running'))),
	CHECK ((why IS NULL) = (state IN ('queued', 'running', 'done')))
) STRICT;

INSERT INTO rank_scans_old SELECT id, gmb_id, by, setup, setup_id, started_at, ended_at, state, why, searches, rivals, spent, schedule, dropped FROM rank_scans;
DROP TABLE rank_scans;
ALTER TABLE rank_scans_old RENAME TO rank_scans;
CREATE INDEX rank_scans_gmb ON rank_scans (gmb_id, started_at);
DROP TABLE rank_scan_batches;

COMMIT;

PRAGMA foreign_keys = ON;
