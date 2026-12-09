DROP TABLE IF EXISTS queries_cache_neutral;
DELETE FROM queries_cache WHERE scheme = 'gop';
INSERT INTO queries_cache (scheme, key, answer, request, fetched_at)
SELECT 'gop', key, answer, request, fetched_at FROM queries_cache_legacy l
WHERE fetched_at = (SELECT max(fetched_at) FROM queries_cache_legacy WHERE key = l.key);
DROP TABLE queries_cache_legacy;
ALTER TABLE queries_cache_nodes ADD COLUMN mask TEXT NOT NULL DEFAULT '';
ALTER TABLE rank_scan_schedules DROP COLUMN via;
ALTER TABLE rank_scans DROP COLUMN via;
DELETE FROM token_multipliers WHERE item IN ('listing.data_for_seo');
DROP TRIGGER unit_costs_no_update;
DROP TRIGGER unit_costs_no_delete;
DROP TRIGGER usage_no_update;
DELETE FROM unit_costs WHERE item = 'listing.data_for_seo';
UPDATE unit_costs SET item = 'placement.search' WHERE item = 'listing.places';
UPDATE unit_costs SET item = 'places.ids' WHERE item = 'listing.places_ids';
UPDATE unit_costs SET item = 'places.rival' WHERE item = 'place.places';
UPDATE token_multipliers SET item = 'placement.search' WHERE item = 'listing.places';
UPDATE token_multipliers SET item = 'places.ids' WHERE item = 'listing.places_ids';
UPDATE token_multipliers SET item = 'places.rival' WHERE item = 'place.places';
UPDATE usage SET item = 'placement.search' WHERE item = 'listing.places';
UPDATE usage SET item = 'places.ids' WHERE item = 'listing.places_ids';
UPDATE usage SET item = 'places.rival' WHERE item = 'place.places';
CREATE TRIGGER unit_costs_no_update BEFORE UPDATE ON unit_costs
BEGIN
	SELECT RAISE(ABORT, 'unit costs are append-only: UPDATE refused');
END;

CREATE TRIGGER unit_costs_no_delete BEFORE DELETE ON unit_costs
BEGIN
	SELECT RAISE(ABORT, 'unit costs are append-only: DELETE refused');
END;

CREATE TRIGGER usage_no_update BEFORE UPDATE ON usage
BEGIN
	SELECT RAISE(ABORT, 'usage is append-only: UPDATE refused');
END;
