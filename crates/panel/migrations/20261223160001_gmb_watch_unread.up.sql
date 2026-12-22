CREATE TABLE gmb_watch_new (
	gmb_id INTEGER NOT NULL REFERENCES gmbs (id),
	via TEXT NOT NULL CHECK (via IN ('walk', 'business')),
	-- sa_panel::store::watch::Seen: each field as Google shows it; business: those Google holds against ours
	seen TEXT NOT NULL CHECK (json_valid(seen)),
	-- the walk's page language `seen` is in; '' for business
	lang TEXT NOT NULL,
	-- NULL: no walk has shown its place yet
	standing TEXT CHECK (standing IN ('live', 'pending', 'unverified', 'conflict', 'suspended', 'disabled', 'unlisted', 'off_maps', 'closed_temporarily', 'closed_permanently')),
	-- walks running that showed no place
	misses INTEGER NOT NULL CHECK (misses >= 0),
	read_at INTEGER NOT NULL,
	PRIMARY KEY (gmb_id, via)
) STRICT;
INSERT INTO gmb_watch_new SELECT gmb_id, via, seen, lang, standing, misses, read_at FROM gmb_watch;
DROP TABLE gmb_watch;
ALTER TABLE gmb_watch_new RENAME TO gmb_watch;
