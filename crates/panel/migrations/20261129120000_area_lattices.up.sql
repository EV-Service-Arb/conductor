-- no-transaction
-- An area is a study's lattice (docs/ARCHITECTURE.md, Placement): a city's, the commune the grid
-- names `place`, framed by its people as `mode` (core or hull) says, `lat`, `lng` and `radius_m`
-- that frame; or a point's, its own circle. Every area was a circle on its own lattice: a point.
-- A study published on a circle is of that point, its margin in its radius; `sha` stays its
-- address. Study ids hashed the old areas, so placement_pulls' resume state is dropped.
-- areas is rebuilt with foreign keys off outside a transaction (kits and kit_tags reference it),
-- as 20261108100000_gbp_lifecycle.

PRAGMA foreign_keys = OFF;

BEGIN IMMEDIATE;

CREATE TABLE areas_new (
	slug TEXT PRIMARY KEY CHECK (slug GLOB '[a-z0-9]*' AND slug NOT GLOB '*[^a-z0-9-]*' AND length(slug) <= 64),
	name TEXT NOT NULL CHECK (name = trim(name) AND name != ''),
	country TEXT NOT NULL CHECK (country GLOB '[A-Z][A-Z]'),
	city TEXT,
	mode TEXT NOT NULL CHECK (mode IN ('core', 'hull', 'point')),
	place TEXT CHECK (place != '' AND place NOT GLOB '*[^0-9A-Za-z]*'),
	lat REAL NOT NULL CHECK (lat BETWEEN -90 AND 90),
	lng REAL NOT NULL CHECK (lng BETWEEN -180 AND 180),
	radius_m INTEGER NOT NULL CHECK (radius_m > 0),
	created_by BLOB NOT NULL REFERENCES users (user_id),
	created_at INTEGER NOT NULL,
	CHECK ((mode = 'point') = (place IS NULL)),
	CHECK (mode = 'point' OR city IS NOT NULL)
) STRICT;

INSERT INTO areas_new (slug, name, country, city, mode, place, lat, lng, radius_m, created_by, created_at)
SELECT slug, name, country, city, 'point', NULL, lat, lng, radius_m, created_by, created_at FROM areas;

DROP TABLE areas;
ALTER TABLE areas_new RENAME TO areas;

DROP TRIGGER published_studies_released;

UPDATE published_studies
SET definition = json_set(
	json_remove(definition, '$.area.margin_m'),
	'$.area.kind', 'point',
	'$.area.radius_m', json_extract(definition, '$.area.radius_m') + json_extract(definition, '$.area.margin_m'),
	'$.area.sampling', 'lattice',
	'$.target', json('null')
)
WHERE definition ->> '$.area.kind' = 'circle';

CREATE TRIGGER published_studies_released BEFORE UPDATE ON published_studies
WHEN NEW.sha IS NOT OLD.sha OR NEW.definition IS NOT OLD.definition OR NEW.listing_version IS NOT OLD.listing_version
	OR NEW.author IS NOT OLD.author OR NEW.title IS NOT OLD.title OR NEW.at IS NOT OLD.at OR OLD.withdrawn_at IS NOT NULL
BEGIN
	SELECT RAISE(ABORT, 'a published study is released for good, and withdrawn once: UPDATE refused');
END;

DELETE FROM placement_pulls;

COMMIT;

PRAGMA foreign_keys = ON;
