-- The ledger and what is owed in millionths of a dollar (a token was 1 000 of them until the admin set its rate):
-- a person's house credits, spent before their wallet (docs/ARCHITECTURE.md, Tokens and GBPs).
DROP TRIGGER token_ledger_no_update;
UPDATE token_ledger SET delta = delta * 1000;
CREATE TRIGGER token_ledger_no_update BEFORE UPDATE ON token_ledger
BEGIN
	SELECT RAISE(ABORT, 'the token ledger is append-only: UPDATE refused');
END;

DROP TRIGGER token_kickbacks_only_claimed;
UPDATE token_kickbacks SET amount = amount * 1000;
CREATE TRIGGER token_kickbacks_only_claimed BEFORE UPDATE ON token_kickbacks
WHEN NEW.id IS NOT OLD.id OR NEW.user_id IS NOT OLD.user_id OR NEW.service IS NOT OLD.service OR NEW.key IS NOT OLD.key
	OR NEW.label IS NOT OLD.label OR NEW.amount IS NOT OLD.amount OR NEW.at IS NOT OLD.at OR NEW.by_email IS NOT OLD.by_email
	OR NEW.note IS NOT OLD.note OR OLD.claimed_at IS NOT NULL
BEGIN
	SELECT RAISE(ABORT, 'a kick-back is only claimed, once: UPDATE refused');
END;

UPDATE user_settings SET confirm_above = confirm_above * 1000;

-- What a token is worth, the admin's, dated: the latest is the rate.
CREATE TABLE token_rates (
	id INTEGER PRIMARY KEY AUTOINCREMENT,
	usd_micros INTEGER NOT NULL CHECK (usd_micros > 0),
	set_by TEXT NOT NULL,
	set_at INTEGER NOT NULL
) STRICT;

CREATE TRIGGER token_rates_append_only BEFORE UPDATE ON token_rates
BEGIN
	SELECT RAISE(ABORT, 'a token rate is only ever added: UPDATE refused');
END;

CREATE TRIGGER token_rates_no_delete BEFORE DELETE ON token_rates
BEGIN
	SELECT RAISE(ABORT, 'a token rate is only ever added: DELETE refused');
END;

INSERT INTO token_rates (usd_micros, set_by, set_at) VALUES (1000, 'init', CAST(unixepoch('subsec') * 1000000 AS INTEGER));

-- What of a charge falls on the person's wallet: in the write of its ledger row, then sent to banking's Charge
-- under its id until banking answers. One owed back (`refund`) is then refunded by banking's Payout, once.
CREATE TABLE debits (
	id BLOB PRIMARY KEY CHECK (length(id) = 16),
	user_id BLOB NOT NULL REFERENCES users (user_id),
	ledger_id INTEGER NOT NULL UNIQUE REFERENCES token_ledger (id),
	usd_micros INTEGER NOT NULL CHECK (usd_micros > 0),
	by_person INTEGER NOT NULL CHECK (by_person IN (0, 1)),
	memo TEXT NOT NULL CHECK (length(memo) BETWEEN 1 AND 140),
	at INTEGER NOT NULL,
	answered_at INTEGER,
	charge_id TEXT,
	spilled INTEGER CHECK (spilled >= 0),
	refused TEXT,
	refund INTEGER NOT NULL CHECK (refund IN (0, 1)),
	refunded_at INTEGER,
	payout_id TEXT,
	CHECK ((refunded_at IS NULL) = (payout_id IS NULL)),
	CHECK (refunded_at IS NULL OR (refund AND charge_id IS NOT NULL)),
	CHECK ((answered_at IS NULL) = (charge_id IS NULL AND refused IS NULL)),
	CHECK ((charge_id IS NULL) = (spilled IS NULL)),
	CHECK (charge_id IS NULL OR refused IS NULL)
) STRICT;

CREATE INDEX debits_unanswered ON debits (user_id) WHERE answered_at IS NULL;
CREATE INDEX debits_unrefunded ON debits (at) WHERE refund AND charge_id IS NOT NULL AND refunded_at IS NULL;

CREATE TRIGGER debits_answered_once BEFORE UPDATE ON debits
WHEN NEW.id IS NOT OLD.id OR NEW.user_id IS NOT OLD.user_id OR NEW.ledger_id IS NOT OLD.ledger_id OR NEW.usd_micros IS NOT OLD.usd_micros
	OR NEW.by_person IS NOT OLD.by_person OR NEW.memo IS NOT OLD.memo OR NEW.at IS NOT OLD.at OR NEW.refund IS NOT OLD.refund
	OR (OLD.answered_at IS NOT NULL AND (NEW.answered_at IS NOT OLD.answered_at OR NEW.charge_id IS NOT OLD.charge_id
		OR NEW.spilled IS NOT OLD.spilled OR NEW.refused IS NOT OLD.refused))
	OR OLD.refunded_at IS NOT NULL
BEGIN
	SELECT RAISE(ABORT, 'a debit is only answered, then refunded, once each: UPDATE refused');
END;

CREATE TRIGGER debits_no_delete BEFORE DELETE ON debits
BEGIN
	SELECT RAISE(ABORT, 'debits are never deleted: DELETE refused');
END;

-- The person's key on banking's plane, as concierge's scope stream says it, set once; the stream read again
-- from its start to say it of everyone already here.
ALTER TABLE scope_users ADD COLUMN auth_subject TEXT CHECK (auth_subject IS NULL OR length(auth_subject) > 0);
CREATE UNIQUE INDEX scope_users_auth_subject ON scope_users (auth_subject);
UPDATE concierge_cursors SET position = 0 WHERE stream = 'scope_events';

-- Who started a scan: a person's own request, or not (a schedule's run, an agent's).
ALTER TABLE rank_scans ADD COLUMN by_person INTEGER NOT NULL DEFAULT 0 CHECK (by_person IN (0, 1));
UPDATE rank_scans SET by_person = (schedule IS NULL);
