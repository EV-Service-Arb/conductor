-- no-transaction
-- A profile replica allocates its rows' ids in a block upstream reserved for it (docs/ARCHITECTURE.md, Profile
-- replica): that holds only where an id is never below one an AUTOINCREMENT sequence gave. The rank scans' three
-- tables took max(id) + 1, so each is made again with AUTOINCREMENT, every row under its id, foreign keys off outside
-- the transaction as SQLite's table rebuild asks.
PRAGMA foreign_keys = OFF;

BEGIN IMMEDIATE;

CREATE TABLE rank_scan_batches_new (
	id INTEGER PRIMARY KEY AUTOINCREMENT,
	by BLOB NOT NULL REFERENCES users (user_id),
	kind TEXT NOT NULL CHECK (kind IN ('pins', 'area', 'category')),
	title TEXT NOT NULL CHECK (length(title) > 0),
	-- a category's: its trade (gcid) and country
	trade TEXT,
	country TEXT,
	created_at INTEGER NOT NULL,
	-- what its person's launcher left out, each GBP with why: [{gmb, name, why}]
	cut TEXT NOT NULL CHECK (json_valid(cut)),
	CHECK ((trade IS NULL) = (country IS NULL) AND (trade IS NULL) = (kind <> 'category'))
) STRICT;
INSERT INTO rank_scan_batches_new (id, by, kind, title, trade, country, created_at, cut)
SELECT id, by, kind, title, trade, country, created_at, cut FROM rank_scan_batches;
DROP TABLE rank_scan_batches;
ALTER TABLE rank_scan_batches_new RENAME TO rank_scan_batches;

CREATE TABLE rank_scan_schedules_new (
	id INTEGER PRIMARY KEY AUTOINCREMENT,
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
	via TEXT CHECK (via IN ('places', 'data_for_seo')),
	CHECK ((stopped_at IS NULL) = (why IS NULL))
) STRICT;
INSERT INTO rank_scan_schedules_new (id, gmb_id, by, setup, setup_id, every_days, drop_by, created_at, next_at, stopped_at, why, via)
SELECT id, gmb_id, by, setup, setup_id, every_days, drop_by, created_at, next_at, stopped_at, why, via FROM rank_scan_schedules;
DROP TABLE rank_scan_schedules;
ALTER TABLE rank_scan_schedules_new RENAME TO rank_scan_schedules;
CREATE INDEX rank_scan_schedules_due ON rank_scan_schedules (next_at) WHERE stopped_at IS NULL;

CREATE TABLE rank_scans_new (
	id INTEGER PRIMARY KEY AUTOINCREMENT,
	-- none: a scan of an area, which follows no GBP
	gmb_id INTEGER REFERENCES gmbs (id),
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
	batch INTEGER REFERENCES rank_scan_batches (id),
	via TEXT CHECK (via IN ('places', 'data_for_seo')),
	CHECK ((ended_at IS NULL) = (state IN ('queued', 'running'))),
	CHECK ((why IS NULL) = (state IN ('queued', 'running', 'done'))),
	CHECK ((gmb_id IS NULL) = (json_extract(setup, '$.target') IS NULL)),
	CHECK (gmb_id IS NOT NULL OR batch IS NOT NULL)
) STRICT;
INSERT INTO rank_scans_new (id, gmb_id, by, setup, setup_id, started_at, ended_at, state, why, searches, rivals, spent, schedule, dropped, batch, via)
SELECT id, gmb_id, by, setup, setup_id, started_at, ended_at, state, why, searches, rivals, spent, schedule, dropped, batch, via FROM rank_scans;
DROP TABLE rank_scans;
ALTER TABLE rank_scans_new RENAME TO rank_scans;
CREATE INDEX rank_scans_gmb ON rank_scans (gmb_id, started_at);
CREATE INDEX rank_scans_batch ON rank_scans (batch) WHERE batch IS NOT NULL;

COMMIT;

PRAGMA foreign_keys = ON;
