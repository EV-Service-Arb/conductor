-- docs/ARCHITECTURE.md, Agents over MCP: a person's own key, their bearer until they revoke it or concierge ends
-- every session of theirs; who they are and may do read from concierge's scope events, as a grant's caller.
CREATE TABLE api_keys (
	id BLOB PRIMARY KEY CHECK (length(id) = 16),
	user_id BLOB NOT NULL REFERENCES users (user_id),
	name TEXT NOT NULL CHECK (length(name) BETWEEN 1 AND 100),
	hash BLOB NOT NULL UNIQUE CHECK (length(hash) = 32),
	-- The key's last four characters, to tell keys apart by.
	tail TEXT NOT NULL CHECK (length(tail) = 4),
	approval TEXT NOT NULL CHECK (approval IN ('ask', 'spend', 'act')),
	created_at INTEGER NOT NULL,
	used_at INTEGER,
	revoked_at INTEGER,
	revoked_why TEXT CHECK (revoked_why IN ('person', 'sessions_revoked')),
	CHECK ((revoked_at IS NULL) = (revoked_why IS NULL))
) STRICT;

CREATE INDEX api_keys_by_user ON api_keys (user_id);
