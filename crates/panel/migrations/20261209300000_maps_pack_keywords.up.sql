-- The Maps pack and keyword data are two things bought, of two sources: the seo items become maps.pack and
-- keywords.*. A rename alone, so the append-only guards are lifted for it and nothing else.
DROP TRIGGER unit_costs_no_update;
DROP TRIGGER usage_no_update;
UPDATE unit_costs SET item = 'maps.pack' WHERE item = 'seo.maps_pack';
UPDATE unit_costs SET item = 'keywords.ideas' WHERE item = 'seo.keyword_ideas';
UPDATE unit_costs SET item = 'keywords.volumes' WHERE item = 'seo.keyword_volumes';
UPDATE token_multipliers SET item = 'maps.pack' WHERE item = 'seo.maps_pack';
UPDATE token_multipliers SET item = 'keywords.ideas' WHERE item = 'seo.keyword_ideas';
UPDATE token_multipliers SET item = 'keywords.volumes' WHERE item = 'seo.keyword_volumes';
UPDATE usage SET item = 'maps.pack' WHERE item = 'seo.maps_pack';
UPDATE usage SET item = 'keywords.ideas' WHERE item = 'seo.keyword_ideas';
UPDATE usage SET item = 'keywords.volumes' WHERE item = 'seo.keyword_volumes';
CREATE TRIGGER unit_costs_no_update BEFORE UPDATE ON unit_costs
BEGIN
	SELECT RAISE(ABORT, 'unit costs are append-only: UPDATE refused');
END;

CREATE TRIGGER usage_no_update BEFORE UPDATE ON usage
BEGIN
	SELECT RAISE(ABORT, 'usage is append-only: UPDATE refused');
END;

-- Held packs and keyword data are rekeyed under their own asks once, when the panel next opens
-- (Store::open), which then drops this; a rekey still pending under its earlier name is this one.
DROP TABLE IF EXISTS queries_cache_seo_rekey;
CREATE TABLE queries_cache_rekey (pending INTEGER NOT NULL) STRICT;
