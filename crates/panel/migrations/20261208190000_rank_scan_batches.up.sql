-- no-transaction
-- Rank scans of many at once: a batch of a person's GBPs (their pins, or a category's), or one grid over
-- an area with no GBP of theirs in it, which ranks rivals alone. Such a scan follows no GBP, so
-- rank_scans.gmb_id becomes nullable: SQLite cannot alter a column, so the table is made again, every
-- row copied under its id (rank_scan_cells' references resolve to it), with foreign keys off outside
-- the copy's own transaction (PRAGMA foreign_keys is a no-op inside one).

PRAGMA foreign_keys = OFF;

BEGIN IMMEDIATE;

CREATE TABLE rank_scan_batches (
	id INTEGER PRIMARY KEY,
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

CREATE TABLE rank_scans_new (
	id INTEGER PRIMARY KEY,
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
	CHECK ((ended_at IS NULL) = (state IN ('queued', 'running'))),
	CHECK ((why IS NULL) = (state IN ('queued', 'running', 'done'))),
	CHECK ((gmb_id IS NULL) = (json_extract(setup, '$.target') IS NULL)),
	CHECK (gmb_id IS NOT NULL OR batch IS NOT NULL)
) STRICT;

INSERT INTO rank_scans_new (id, gmb_id, by, setup, setup_id, started_at, ended_at, state, why, searches, rivals, spent, schedule, dropped)
SELECT id, gmb_id, by, setup, setup_id, started_at, ended_at, state, why, searches, rivals, spent, schedule, dropped FROM rank_scans;

DROP TABLE rank_scans;
ALTER TABLE rank_scans_new RENAME TO rank_scans;
CREATE INDEX rank_scans_gmb ON rank_scans (gmb_id, started_at);
CREATE INDEX rank_scans_batch ON rank_scans (batch) WHERE batch IS NOT NULL;

COMMIT;

PRAGMA foreign_keys = ON;
