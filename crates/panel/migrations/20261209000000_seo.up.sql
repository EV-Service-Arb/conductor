-- What Places does not give is priced by what is bought, whoever answers it: DataForSEO's tasks become the
-- seo items. A rename alone, so the append-only guards are lifted for it and nothing else.
DROP TRIGGER unit_costs_no_update;
DROP TRIGGER usage_no_update;
UPDATE unit_costs SET item = 'seo.maps_pack' WHERE item = 'dataforseo.maps_serp';
UPDATE unit_costs SET item = 'seo.keyword_ideas' WHERE item = 'dataforseo.keywords_for_keywords';
UPDATE unit_costs SET item = 'seo.keyword_volumes' WHERE item = 'dataforseo.search_volume';
UPDATE token_multipliers SET item = 'seo.maps_pack' WHERE item = 'dataforseo.maps_serp';
UPDATE token_multipliers SET item = 'seo.keyword_ideas' WHERE item = 'dataforseo.keywords_for_keywords';
UPDATE token_multipliers SET item = 'seo.keyword_volumes' WHERE item = 'dataforseo.search_volume';
UPDATE usage SET item = 'seo.maps_pack' WHERE item = 'dataforseo.maps_serp';
UPDATE usage SET item = 'seo.keyword_ideas' WHERE item = 'dataforseo.keywords_for_keywords';
UPDATE usage SET item = 'seo.keyword_volumes' WHERE item = 'dataforseo.search_volume';
CREATE TRIGGER unit_costs_no_update BEFORE UPDATE ON unit_costs
BEGIN
	SELECT RAISE(ABORT, 'unit costs are append-only: UPDATE refused');
END;

CREATE TRIGGER usage_no_update BEFORE UPDATE ON usage
BEGIN
	SELECT RAISE(ABORT, 'usage is append-only: UPDATE refused');
END;

-- Held answers to what Places does not give, kept under a source's own request, are rekeyed under the ask
-- they answer once, when the panel next opens (Store::open), which then drops this.
CREATE TABLE queries_cache_seo_rekey (pending INTEGER NOT NULL) STRICT;
