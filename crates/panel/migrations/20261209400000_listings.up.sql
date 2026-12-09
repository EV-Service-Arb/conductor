-- A listing and a place are bought of the Via a person picks per run (gmaps_scan_listing), each held under its ask's
-- Key, and priced per unit of each Via's: a study's search (placement.search), a scan's ordering (places.ids) and a
-- rival's details (places.rival) become listing.places, listing.places_ids and place.places. A rename alone, so the
-- append-only guards are lifted for it and nothing else.
DROP TRIGGER unit_costs_no_update;
DROP TRIGGER usage_no_update;
UPDATE unit_costs SET item = 'listing.places' WHERE item = 'placement.search';
UPDATE unit_costs SET item = 'listing.places_ids' WHERE item = 'places.ids';
UPDATE unit_costs SET item = 'place.places' WHERE item = 'places.rival';
UPDATE token_multipliers SET item = 'listing.places' WHERE item = 'placement.search';
UPDATE token_multipliers SET item = 'listing.places_ids' WHERE item = 'places.ids';
UPDATE token_multipliers SET item = 'place.places' WHERE item = 'places.rival';
UPDATE usage SET item = 'listing.places' WHERE item = 'placement.search';
UPDATE usage SET item = 'listing.places_ids' WHERE item = 'places.ids';
UPDATE usage SET item = 'place.places' WHERE item = 'places.rival';
CREATE TRIGGER unit_costs_no_update BEFORE UPDATE ON unit_costs
BEGIN
	SELECT RAISE(ABORT, 'unit costs are append-only: UPDATE refused');
END;

CREATE TRIGGER usage_no_update BEFORE UPDATE ON usage
BEGIN
	SELECT RAISE(ABORT, 'usage is append-only: UPDATE refused');
END;

-- DataForSEO's listing is the live Maps SERP a Maps pack is: priced as it until the admin says otherwise.
INSERT INTO unit_costs (item, usd_micros, set_by, set_at)
SELECT 'listing.data_for_seo', usd_micros, 'seed: DataForSEO Maps SERP, as maps.pack', CAST(unixepoch('subsec') * 1000000 AS INTEGER)
FROM unit_costs WHERE item = 'maps.pack' ORDER BY id DESC LIMIT 1;
INSERT INTO token_multipliers (item, permille, set_by, set_at)
SELECT 'listing.data_for_seo', permille, 'seed: as maps.pack', CAST(unixepoch('subsec') * 1000000 AS INTEGER)
FROM token_multipliers WHERE item = 'maps.pack';

-- A scan of a listing, and a schedule's, names the Via its runs are bought of; a Maps pack's none.
ALTER TABLE rank_scans ADD COLUMN via TEXT CHECK (via IN ('places', 'data_for_seo'));
ALTER TABLE rank_scan_schedules ADD COLUMN via TEXT CHECK (via IN ('places', 'data_for_seo'));
UPDATE rank_scans SET via = 'places' WHERE json_extract(setup, '$.source.kind') = 'places';
UPDATE rank_scan_schedules SET via = 'places' WHERE json_extract(setup, '$.source.kind') = 'places';

-- How fully a listing describes is in its answer, not beside its key.
ALTER TABLE queries_cache_nodes DROP COLUMN mask;

-- Every gop answer held under a request of its own is moved aside, kept, and re-expressed under its ask's Key once,
-- when the panel next opens (Store::open, store/neutral.rs), which then drops queries_cache_neutral; one nothing
-- explains is left there, `unread` its why. The setups of scans and schedules move to the Setup they are now then too.
CREATE TABLE queries_cache_legacy (
	key BLOB NOT NULL,
	fetched_at INTEGER NOT NULL,
	answer TEXT NOT NULL,
	request TEXT NOT NULL,
	unread TEXT,
	PRIMARY KEY (key, fetched_at)
) STRICT;
INSERT INTO queries_cache_legacy (key, fetched_at, answer, request)
SELECT key, fetched_at, answer, request FROM queries_cache WHERE scheme = 'gop' AND request NOT LIKE '{%';
DELETE FROM queries_cache WHERE scheme = 'gop' AND request NOT LIKE '{%';
DROP TABLE IF EXISTS queries_cache_rekey;
CREATE TABLE queries_cache_neutral (pending INTEGER NOT NULL) STRICT;
