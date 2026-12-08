-- A person's Claude token and OpenAI key each under a key of its own (a DEK), wrapped by custody: what custody
-- answered. NULL: still under PANEL_DATA_KEY alone, until serve wraps it (docs/ARCHITECTURE.md, Custody).
ALTER TABLE user_claude ADD COLUMN dek_wrapped BLOB;
ALTER TABLE user_openai ADD COLUMN dek_wrapped BLOB;
