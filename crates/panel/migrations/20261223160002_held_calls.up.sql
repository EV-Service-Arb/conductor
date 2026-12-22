-- A bearer's call its level held (docs/ARCHITECTURE.md, Held calls): its person runs or refuses it from
-- the alert it is told in; the same request, sent again with its id by the same bearer, then runs once.
CREATE TABLE held_calls (
	id BLOB PRIMARY KEY CHECK (length(id) = 16),
	user_id BLOB NOT NULL REFERENCES users (user_id),
	-- The API key's id, or the MCP grant's.
	bearer BLOB NOT NULL CHECK (length(bearer) = 16),
	-- SHA-256 of its method, path and query, and body.
	binding BLOB NOT NULL CHECK (length(binding) = 32),
	created_at INTEGER NOT NULL,
	expires_at INTEGER NOT NULL,
	run INTEGER CHECK (run IN (0, 1)), -- NULL: not decided
	decided_at INTEGER,
	used_at INTEGER,
	CHECK ((run IS NULL) = (decided_at IS NULL)),
	CHECK (used_at IS NULL OR run = 1)
) STRICT;

CREATE INDEX held_calls_pending ON held_calls (user_id, bearer, binding) WHERE run IS NULL;
