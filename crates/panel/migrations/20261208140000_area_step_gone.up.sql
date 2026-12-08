-- A lattice's step is a pull's (placement's Reach), never an area's.
ALTER TABLE areas DROP COLUMN step_m;
