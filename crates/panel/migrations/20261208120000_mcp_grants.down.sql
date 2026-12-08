DROP TABLE concierge_cursors;
DROP TABLE scope_users;
DROP TABLE mcp_tokens;
DROP TABLE mcp_codes;
DROP TABLE mcp_grants;
ALTER TABLE sessions ADD COLUMN client_id TEXT;
ALTER TABLE sessions ADD COLUMN approval TEXT CHECK (approval IN ('ask', 'spend', 'act'));
CREATE TABLE oauth_codes (
	code_hash BLOB PRIMARY KEY CHECK (length(code_hash) = 32),
	session BLOB NOT NULL REFERENCES sessions (id_hash) ON DELETE CASCADE,
	redirect_uri TEXT NOT NULL,
	challenge TEXT NOT NULL,
	bearer_sealed BLOB NOT NULL,
	data_key_fp BLOB NOT NULL CHECK (length(data_key_fp) = 32),
	expires_at INTEGER NOT NULL
) STRICT;
CREATE INDEX oauth_codes_by_expiry ON oauth_codes (expires_at);
