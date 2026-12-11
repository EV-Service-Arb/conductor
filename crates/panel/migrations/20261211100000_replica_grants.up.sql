-- A replica grant's subject (docs/ARCHITECTURE.md, Profile replica): the account its tokens act in, lending the
-- grant's user's permissions when another's; NULL: an MCP client's grant, its user's own.
ALTER TABLE mcp_grants ADD COLUMN acting_as BLOB REFERENCES users (user_id);
