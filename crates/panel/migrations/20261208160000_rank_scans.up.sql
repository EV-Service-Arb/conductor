-- A rank scan of a GBP (gmaps_scan's scan): its setup as asked, its run, and what each point answered.
-- `started_at` is what it reads from: an answer fetched before it is asked again.
CREATE TABLE rank_scans (
	id INTEGER PRIMARY KEY,
	gmb_id INTEGER NOT NULL REFERENCES gmbs (id),
	by BLOB NOT NULL REFERENCES users (user_id),
	setup TEXT NOT NULL CHECK (json_valid(setup)),
	-- gmaps_scan's Setup::id: two scans of one are comparable point by point
	setup_id TEXT NOT NULL CHECK (length(setup_id) = 64),
	started_at INTEGER NOT NULL,
	ended_at INTEGER,
	state TEXT NOT NULL CHECK (state IN ('queued', 'running', 'done', 'partial', 'cancelled', 'failed')),
	why TEXT,
	-- bought on the rotation, each charged at the buy
	searches INTEGER NOT NULL CHECK (searches >= 0),
	rivals INTEGER NOT NULL CHECK (rivals >= 0),
	spent INTEGER NOT NULL CHECK (spent >= 0),
	CHECK ((ended_at IS NULL) = (state IN ('queued', 'running'))),
	CHECK ((why IS NULL) = (state IN ('queued', 'running', 'done')))
) STRICT;

CREATE INDEX rank_scans_gmb ON rank_scans (gmb_id, started_at);

-- One point's ordering for one term: Places' ids to the scan's depth, or why Google gave none.
CREATE TABLE rank_scan_cells (
	scan INTEGER NOT NULL REFERENCES rank_scans (id),
	term INTEGER NOT NULL CHECK (term >= 0),
	point INTEGER NOT NULL CHECK (point >= 0),
	ids TEXT CHECK (ids IS NULL OR json_valid(ids)),
	fetched_at INTEGER,
	refused TEXT,
	CHECK ((ids IS NULL) = (fetched_at IS NULL) AND (ids IS NULL) = (refused IS NOT NULL)),
	PRIMARY KEY (scan, term, point)
) STRICT;

-- A scan's searches bill nothing at Google (Text Search Essentials, IDs only); a rival's details are
-- Place Details Enterprise, as a Sync's profile. The admin's to change.
INSERT INTO unit_costs (item, usd_micros, set_by, set_at)
VALUES ('places.ids', 0, 'seed: Google bills an IDs-only text search nothing', CAST(unixepoch('subsec') * 1000000 AS INTEGER));
INSERT INTO token_multipliers (item, permille, set_by, set_at)
VALUES ('places.ids', 1000, 'seed', CAST(unixepoch('subsec') * 1000000 AS INTEGER));
INSERT INTO unit_costs (item, usd_micros, set_by, set_at)
SELECT 'places.rival', usd_micros, 'seed: Place Details Enterprise, as places.profile', CAST(unixepoch('subsec') * 1000000 AS INTEGER)
FROM unit_costs WHERE item = 'places.profile' ORDER BY id DESC LIMIT 1;
INSERT INTO token_multipliers (item, permille, set_by, set_at)
SELECT 'places.rival', permille, 'seed: as places.profile', CAST(unixepoch('subsec') * 1000000 AS INTEGER)
FROM token_multipliers WHERE item = 'places.profile';
