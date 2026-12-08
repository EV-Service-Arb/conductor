-- A person's own arrangement of a page's dock, per width band. No row: the page's seed.
CREATE TABLE dock_layouts (
	user_id BLOB NOT NULL REFERENCES users (user_id),
	dock TEXT NOT NULL,
	band TEXT NOT NULL CHECK (band IN ('sm', 'md', 'xl')),
	layout TEXT NOT NULL,
	saved_at INTEGER NOT NULL,
	PRIMARY KEY (user_id, dock, band)
) STRICT;
