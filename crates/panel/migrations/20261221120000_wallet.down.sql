ALTER TABLE rank_scans DROP COLUMN by_person;
DROP INDEX scope_users_auth_subject;
ALTER TABLE scope_users DROP COLUMN auth_subject;
DROP TABLE debits;
DROP TABLE token_rates;
UPDATE user_settings SET confirm_above = confirm_above / 1000;

DROP TRIGGER token_kickbacks_only_claimed;
UPDATE token_kickbacks SET amount = MAX(1, amount / 1000);
CREATE TRIGGER token_kickbacks_only_claimed BEFORE UPDATE ON token_kickbacks
WHEN NEW.id IS NOT OLD.id OR NEW.user_id IS NOT OLD.user_id OR NEW.service IS NOT OLD.service OR NEW.key IS NOT OLD.key
	OR NEW.label IS NOT OLD.label OR NEW.amount IS NOT OLD.amount OR NEW.at IS NOT OLD.at OR NEW.by_email IS NOT OLD.by_email
	OR NEW.note IS NOT OLD.note OR OLD.claimed_at IS NOT NULL
BEGIN
	SELECT RAISE(ABORT, 'a kick-back is only claimed, once: UPDATE refused');
END;

DROP TRIGGER token_ledger_no_update;
UPDATE token_ledger SET delta = delta / 1000;
CREATE TRIGGER token_ledger_no_update BEFORE UPDATE ON token_ledger
BEGIN
	SELECT RAISE(ABORT, 'the token ledger is append-only: UPDATE refused');
END;
