-- A person's own Multilogin: its automation token, sealed; `workspace` what the token names it by.
-- `adopted`: a phone of theirs taken as the gmail's, left in their workspace when it is removed.

CREATE TABLE user_multilogin (
	user_id BLOB PRIMARY KEY REFERENCES users (user_id),
	token_sealed BLOB NOT NULL,
	data_key_fp BLOB NOT NULL CHECK (length(data_key_fp) = 32),
	workspace TEXT NOT NULL CHECK (workspace != ''),
	set_at INTEGER NOT NULL
) STRICT;

ALTER TABLE gmail_browsers ADD COLUMN adopted INTEGER NOT NULL DEFAULT 0 CHECK (adopted IN (0, 1));
CREATE UNIQUE INDEX gmail_browsers_profile ON gmail_browsers (provider_profile);
