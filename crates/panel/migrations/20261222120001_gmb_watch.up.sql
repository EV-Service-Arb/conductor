-- no-transaction
-- A GBP's watch (docs/ARCHITECTURE.md, Tokens and GBPs): what Google shows of it, per source that reads it, the
-- baseline its next read is compared with. The log takes two kinds, so it is made again, every row under its id,
-- foreign keys off outside the transaction as SQLite's table rebuild asks.
PRAGMA foreign_keys = OFF;

BEGIN IMMEDIATE;

CREATE TABLE gmb_events_new (
	id INTEGER PRIMARY KEY AUTOINCREMENT,
	gmb_id INTEGER REFERENCES gmbs (id),
	-- the gmail it was under when it happened, before the change
	gmail_id INTEGER REFERENCES gmails (id),
	at INTEGER NOT NULL,
	-- none: Google, or a run
	by BLOB REFERENCES users (user_id),
	-- sa_panel::store::gmbs::Event's tag
	kind TEXT NOT NULL CHECK (kind IN ('added', 'state', 'edited', 'synced', 'gmail', 'trade', 'brand', 'film', 'switched', 'removed', 'restored', 'launched', 'stopped', 'email', 'google_changed', 'standing')),
	-- the Event, its kind among it
	data TEXT NOT NULL CHECK (json_valid(data) AND data ->> 'kind' = kind),
	CHECK (gmb_id IS NOT NULL OR gmail_id IS NOT NULL)
) STRICT;
INSERT INTO gmb_events_new (id, gmb_id, gmail_id, at, by, kind, data) SELECT id, gmb_id, gmail_id, at, by, kind, data FROM gmb_events;
DROP TABLE gmb_events;
ALTER TABLE gmb_events_new RENAME TO gmb_events;
CREATE INDEX gmb_events_gmb ON gmb_events (gmb_id, id);
CREATE INDEX gmb_events_gmail ON gmb_events (gmail_id, id) WHERE gmb_id IS NULL;
CREATE INDEX gmb_events_email ON gmb_events (gmail_id, data ->> 'message') WHERE kind = 'email';

CREATE TRIGGER gmb_events_no_delete BEFORE DELETE ON gmb_events
BEGIN
	SELECT RAISE(ABORT, 'a GBP''s log is append-only: DELETE refused');
END;

CREATE TRIGGER gmb_events_no_update BEFORE UPDATE ON gmb_events
BEGIN
	SELECT RAISE(ABORT, 'a GBP''s log is append-only: UPDATE refused');
END;

CREATE TABLE gmb_watch (
	gmb_id INTEGER NOT NULL REFERENCES gmbs (id),
	via TEXT NOT NULL CHECK (via IN ('walk', 'business')),
	-- sa_panel::store::watch::Seen: each field as Google shows it; business: those Google holds against ours
	seen TEXT NOT NULL CHECK (json_valid(seen)),
	-- the walk's page language `seen` is in; '' for business
	lang TEXT NOT NULL,
	standing TEXT NOT NULL CHECK (standing IN ('live', 'pending', 'unverified', 'conflict', 'suspended', 'disabled', 'unlisted', 'off_maps')),
	-- walks running that showed no place
	misses INTEGER NOT NULL CHECK (misses >= 0),
	read_at INTEGER NOT NULL,
	PRIMARY KEY (gmb_id, via)
) STRICT;

-- a gmail's last Business Profile pass: what Google refused it, if it did
CREATE TABLE gmail_watch (
	gmail_id INTEGER PRIMARY KEY REFERENCES gmails (id),
	read_at INTEGER NOT NULL,
	error TEXT
) STRICT;

-- how far review_archive's profile feed is taken
CREATE TABLE gmb_watch_cursor (
	id INTEGER PRIMARY KEY CHECK (id = 1),
	after INTEGER NOT NULL
) STRICT;
INSERT INTO gmb_watch_cursor (id, after) VALUES (1, 0);

COMMIT;

PRAGMA foreign_keys = ON;
