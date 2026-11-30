-- An area's own lattice step, in metres; NULL: placement reads it off the people under the area.
-- A study of an area at a step of its own shares no search with another, and is sold at the
-- unshared premium.
ALTER TABLE areas ADD COLUMN step_m INTEGER CHECK (step_m IS NULL OR (step_m BETWEEN 100 AND 10000 AND step_m % 100 = 0));
