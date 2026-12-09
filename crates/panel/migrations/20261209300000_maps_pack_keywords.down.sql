DROP TABLE IF EXISTS queries_cache_rekey;
DROP TRIGGER unit_costs_no_update;
DROP TRIGGER usage_no_update;
UPDATE unit_costs SET item = 'seo.maps_pack' WHERE item = 'maps.pack';
UPDATE unit_costs SET item = 'seo.keyword_ideas' WHERE item = 'keywords.ideas';
UPDATE unit_costs SET item = 'seo.keyword_volumes' WHERE item = 'keywords.volumes';
UPDATE token_multipliers SET item = 'seo.maps_pack' WHERE item = 'maps.pack';
UPDATE token_multipliers SET item = 'seo.keyword_ideas' WHERE item = 'keywords.ideas';
UPDATE token_multipliers SET item = 'seo.keyword_volumes' WHERE item = 'keywords.volumes';
UPDATE usage SET item = 'seo.maps_pack' WHERE item = 'maps.pack';
UPDATE usage SET item = 'seo.keyword_ideas' WHERE item = 'keywords.ideas';
UPDATE usage SET item = 'seo.keyword_volumes' WHERE item = 'keywords.volumes';
CREATE TRIGGER unit_costs_no_update BEFORE UPDATE ON unit_costs
BEGIN
	SELECT RAISE(ABORT, 'unit costs are append-only: UPDATE refused');
END;

CREATE TRIGGER usage_no_update BEFORE UPDATE ON usage
BEGIN
	SELECT RAISE(ABORT, 'usage is append-only: UPDATE refused');
END;
