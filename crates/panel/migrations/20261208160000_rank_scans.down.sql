-- places.ids and places.rival stay in unit_costs, append-only
DELETE FROM token_multipliers WHERE item IN ('places.ids', 'places.rival');
DROP TABLE rank_scan_cells;
DROP TABLE rank_scans;
