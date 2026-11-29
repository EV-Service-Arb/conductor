-- no-transaction
-- A city keeps the circle it was framed as; a published point study is a circle again, margin 0.

PRAGMA foreign_keys = OFF;

BEGIN IMMEDIATE;

CREATE TABLE areas_old (
	slug TEXT PRIMARY KEY CHECK (slug GLOB '[a-z0-9]*' AND slug NOT GLOB '*[^a-z0-9-]*' AND length(slug) <= 64),
	name TEXT NOT NULL CHECK (name = trim(name) AND name != ''),
	country TEXT NOT NULL CHECK (country GLOB '[A-Z][A-Z]'),
	city TEXT,
	lat REAL NOT NULL CHECK (lat BETWEEN -90 AND 90),
	lng REAL NOT NULL CHECK (lng BETWEEN -180 AND 180),
	radius_m INTEGER NOT NULL CHECK (radius_m > 0),
	created_by BLOB NOT NULL REFERENCES users (user_id),
	created_at INTEGER NOT NULL
) STRICT;

INSERT INTO areas_old (slug, name, country, city, lat, lng, radius_m, created_by, created_at)
SELECT slug, name, country, city, lat, lng, radius_m, created_by, created_at FROM areas;

DROP TABLE areas;
ALTER TABLE areas_old RENAME TO areas;

DROP TRIGGER published_studies_released;

UPDATE published_studies
SET definition = json_set(json_remove(definition, '$.area.sampling', '$.target'), '$.area.kind', 'circle', '$.area.margin_m', 0.0)
WHERE definition ->> '$.area.kind' = 'point';

CREATE TRIGGER published_studies_released BEFORE UPDATE ON published_studies
WHEN NEW.sha IS NOT OLD.sha OR NEW.definition IS NOT OLD.definition OR NEW.listing_version IS NOT OLD.listing_version
	OR NEW.author IS NOT OLD.author OR NEW.title IS NOT OLD.title OR NEW.at IS NOT OLD.at OR OLD.withdrawn_at IS NOT NULL
BEGIN
	SELECT RAISE(ABORT, 'a published study is released for good, and withdrawn once: UPDATE refused');
END;

DELETE FROM placement_pulls;

COMMIT;

PRAGMA foreign_keys = ON;
