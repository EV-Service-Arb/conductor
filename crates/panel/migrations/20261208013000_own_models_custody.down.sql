-- What is under a DEK no build before this opens: its person connects it again.
DELETE FROM user_claude WHERE dek_wrapped IS NOT NULL;
DELETE FROM user_openai WHERE dek_wrapped IS NOT NULL;
ALTER TABLE user_claude DROP COLUMN dek_wrapped;
ALTER TABLE user_openai DROP COLUMN dek_wrapped;
