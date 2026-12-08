-- A person's premises: a unit on a street where a GBP of any trade could sit. An area's are those in
-- its circle; nothing stores a premises' id, so one is deleted outright.
CREATE TABLE premises (
	id INTEGER PRIMARY KEY AUTOINCREMENT,
	owner BLOB NOT NULL REFERENCES users (user_id),
	name TEXT NOT NULL CHECK (name = trim(name) AND name != '' AND length(name) <= 100),
	lat REAL NOT NULL CHECK (lat BETWEEN -90 AND 90),
	lng REAL NOT NULL CHECK (lng BETWEEN -180 AND 180),
	note TEXT CHECK (note = trim(note) AND note != '' AND length(note) <= 1000),
	created_at INTEGER NOT NULL
) STRICT;

CREATE INDEX premises_owner ON premises (owner);
