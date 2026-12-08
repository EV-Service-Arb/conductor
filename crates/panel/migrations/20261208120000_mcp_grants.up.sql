-- docs/ARCHITECTURE.md, Agents over MCP: a grant is the conductor's own, outliving every sign-in;
-- what its user may do is read from concierge's scope events, not from a session.
CREATE TABLE mcp_grants (
	id BLOB PRIMARY KEY CHECK (length(id) = 16),
	user_id BLOB NOT NULL REFERENCES users (user_id),
	client_id TEXT NOT NULL REFERENCES oauth_clients (client_id),
	approval TEXT NOT NULL CHECK (approval IN ('ask', 'spend', 'act')),
	created_at INTEGER NOT NULL,
	-- The last refresh: a client refreshes at least hourly while it is used.
	used_at INTEGER NOT NULL,
	revoked_at INTEGER,
	revoked_why TEXT CHECK (revoked_why IN ('person', 'reused', 'code', 'sessions_revoked')),
	CHECK ((revoked_at IS NULL) = (revoked_why IS NULL))
) STRICT;

CREATE INDEX mcp_grants_by_user ON mcp_grants (user_id);

-- A code redeems once, within its minute; one presented wrong revokes its grant.
CREATE TABLE mcp_codes (
	code_hash BLOB PRIMARY KEY CHECK (length(code_hash) = 32),
	grant_id BLOB NOT NULL REFERENCES mcp_grants (id),
	redirect_uri TEXT NOT NULL,
	challenge TEXT NOT NULL,
	expires_at INTEGER NOT NULL
) STRICT;

CREATE INDEX mcp_codes_by_expiry ON mcp_codes (expires_at);

-- Hashes only. An access token lives until expires_at; a refresh token until spent, and a
-- spent one answers its successor again within the grace (sealed under PANEL_DATA_KEY, its hash
-- bound as associated data), then revokes its grant if presented once more.
CREATE TABLE mcp_tokens (
	hash BLOB PRIMARY KEY CHECK (length(hash) = 32),
	grant_id BLOB NOT NULL REFERENCES mcp_grants (id),
	kind TEXT NOT NULL CHECK (kind IN ('access', 'refresh')),
	expires_at INTEGER,
	spent_at INTEGER,
	successor_sealed BLOB,
	data_key_fp BLOB CHECK (length(data_key_fp) = 32),
	CHECK ((kind = 'access') = (expires_at IS NOT NULL)),
	CHECK (kind = 'refresh' OR spent_at IS NULL),
	CHECK ((spent_at IS NULL) = (successor_sealed IS NULL) AND (successor_sealed IS NULL) = (data_key_fp IS NULL))
) STRICT;

CREATE INDEX mcp_tokens_by_grant ON mcp_tokens (grant_id);

-- An MCP client's bearer was its session's id: it goes on as its grant's access token, until the
-- session's deadline, hashed as the session's id was (oauth::token_hash).
CREATE TEMP TABLE carried AS
	SELECT id_hash, randomblob(16) AS grant_id, user_id, client_id, approval, created_at, coalesce(last_seen_at, created_at) AS used_at, expires_at
	FROM sessions WHERE client_id IS NOT NULL AND expires_at > CAST(unixepoch('subsec') * 1000000 AS INTEGER);
INSERT INTO mcp_grants (id, user_id, client_id, approval, created_at, used_at) SELECT grant_id, user_id, client_id, approval, created_at, used_at FROM carried;
INSERT INTO mcp_tokens (hash, grant_id, kind, expires_at) SELECT id_hash, grant_id, 'access', expires_at FROM carried;
DROP TABLE carried;

DELETE FROM sessions WHERE client_id IS NOT NULL;
DROP TABLE oauth_codes;
ALTER TABLE sessions DROP COLUMN approval;
ALTER TABLE sessions DROP COLUMN client_id;

-- Each person of the sa scope as concierge's streams say (ScopeEvents, UserEvents), each part
-- applied only past the sequence it holds. NULL: not told yet, until a grant seeds it from the
-- consenting session's GetMe.
CREATE TABLE scope_users (
	user_id BLOB PRIMARY KEY CHECK (length(user_id) = 16),
	-- A JSON array of concrete sa permissions.
	permissions TEXT CHECK (permissions IS NULL OR (json_valid(permissions) AND json_type(permissions) = 'array')),
	email_verified INTEGER CHECK (email_verified IN (0, 1)),
	grants_sequence INTEGER NOT NULL,
	suspended INTEGER NOT NULL CHECK (suspended IN (0, 1)),
	lifecycle_sequence INTEGER NOT NULL
) STRICT;

CREATE TABLE concierge_cursors (
	stream TEXT PRIMARY KEY CHECK (stream IN ('scope_events', 'user_lifecycle')),
	position INTEGER NOT NULL
) STRICT;
