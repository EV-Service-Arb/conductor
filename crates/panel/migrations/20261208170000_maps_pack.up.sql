-- A Maps pack rank scan's point is DataForSEO's live Google Maps SERP, billed per 100 places. The admin's to change.
INSERT INTO unit_costs (item, usd_micros, set_by, set_at)
VALUES ('dataforseo.maps_serp', 2000, 'seed: DataForSEO, Google Maps SERP live advanced', CAST(unixepoch('subsec') * 1000000 AS INTEGER));
INSERT INTO token_multipliers (item, permille, set_by, set_at)
VALUES ('dataforseo.maps_serp', 1000, 'seed', CAST(unixepoch('subsec') * 1000000 AS INTEGER));
