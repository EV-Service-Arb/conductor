DROP TABLE IF EXISTS queries_cache_seo_rekey;
DROP TRIGGER unit_costs_no_update;
DROP TRIGGER usage_no_update;
UPDATE unit_costs SET item = 'dataforseo.maps_serp' WHERE item = 'seo.maps_pack';
UPDATE unit_costs SET item = 'dataforseo.keywords_for_keywords' WHERE item = 'seo.keyword_ideas';
UPDATE unit_costs SET item = 'dataforseo.search_volume' WHERE item = 'seo.keyword_volumes';
UPDATE token_multipliers SET item = 'dataforseo.maps_serp' WHERE item = 'seo.maps_pack';
UPDATE token_multipliers SET item = 'dataforseo.keywords_for_keywords' WHERE item = 'seo.keyword_ideas';
UPDATE token_multipliers SET item = 'dataforseo.search_volume' WHERE item = 'seo.keyword_volumes';
UPDATE usage SET item = 'dataforseo.maps_serp' WHERE item = 'seo.maps_pack';
UPDATE usage SET item = 'dataforseo.keywords_for_keywords' WHERE item = 'seo.keyword_ideas';
UPDATE usage SET item = 'dataforseo.search_volume' WHERE item = 'seo.keyword_volumes';
CREATE TRIGGER unit_costs_no_update BEFORE UPDATE ON unit_costs
BEGIN
	SELECT RAISE(ABORT, 'unit costs are append-only: UPDATE refused');
END;

CREATE TRIGGER usage_no_update BEFORE UPDATE ON usage
BEGIN
	SELECT RAISE(ABORT, 'usage is append-only: UPDATE refused');
END;
