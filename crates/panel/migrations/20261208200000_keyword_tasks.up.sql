-- Keyword ideas and volumes are DataForSEO's Google Ads tasks, each billed once whatever it holds. The admin's to change.
INSERT INTO unit_costs (item, usd_micros, set_by, set_at)
SELECT item, 75000, 'seed: DataForSEO, Google Ads live task', CAST(unixepoch('subsec') * 1000000 AS INTEGER)
FROM (SELECT 'dataforseo.keywords_for_keywords' AS item UNION ALL SELECT 'dataforseo.search_volume')
WHERE item NOT IN (SELECT item FROM unit_costs);
INSERT INTO token_multipliers (item, permille, set_by, set_at)
SELECT item, 1000, 'seed', CAST(unixepoch('subsec') * 1000000 AS INTEGER)
FROM (SELECT 'dataforseo.keywords_for_keywords' AS item UNION ALL SELECT 'dataforseo.search_volume')
WHERE item NOT IN (SELECT item FROM token_multipliers);
