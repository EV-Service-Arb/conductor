-- their unit costs stay in unit_costs, append-only
DELETE FROM token_multipliers WHERE item IN ('dataforseo.keywords_for_keywords', 'dataforseo.search_volume') AND set_by = 'seed';
