-- A profile replica's own state (docs/ARCHITECTURE.md, Profile replica); upstream they stay empty.

-- Each row as last agreed with upstream, by its table and its primary key (each column's quote(), comma-joined;
-- its rowid without one): the base a pushed row is checked against.
CREATE TABLE replica_base (
	tbl TEXT NOT NULL,
	pk TEXT NOT NULL,
	hash BLOB NOT NULL CHECK (length(hash) = 32),
	PRIMARY KEY (tbl, pk)
) STRICT;

-- A row written here and not yet upstream's, written by the capture triggers in the write's transaction; one per
-- row however often it is written: `n` counts the writes, so a flush drops only what it sent.
CREATE TABLE upstream_outbox (
	tbl TEXT NOT NULL,
	pk TEXT NOT NULL,
	first_at INTEGER NOT NULL,
	last_at INTEGER NOT NULL,
	n INTEGER NOT NULL,
	-- upstream did not take it: its row there had changed since the base (theirs: that row's hash, NULL gone), or
	-- it refused the row (why)
	conflict_at INTEGER,
	theirs BLOB CHECK (length(theirs) = 32),
	why TEXT,
	PRIMARY KEY (tbl, pk),
	CHECK (conflict_at IS NOT NULL OR (theirs IS NULL AND why IS NULL))
) STRICT;

-- The tables a migration of one side alone names: their writes stay here.
CREATE TABLE replica_unsynced (
	tbl TEXT PRIMARY KEY
) STRICT;

-- The ids upstream reserved for this replica when it was pulled: each AUTOINCREMENT table's from its sequence here
-- through `last`.
CREATE TABLE replica_blocks (
	tbl TEXT PRIMARY KEY,
	last INTEGER NOT NULL
) STRICT;

-- Unsynced tables the person agreed to write anyway.
CREATE TABLE replica_accepted (
	tbl TEXT PRIMARY KEY
) STRICT;

-- Upstream as last seen: the commit it was built from (NULL: outside Nix) and its head (store::replica::Head).
CREATE TABLE replica_upstream (
	id INTEGER PRIMARY KEY CHECK (id = 1),
	head TEXT NOT NULL CHECK (json_valid(head)),
	seen_at INTEGER NOT NULL
) STRICT;
