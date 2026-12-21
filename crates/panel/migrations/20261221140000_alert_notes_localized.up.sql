-- A note keeps its texts in every locale; one sealed in a single locale cannot be read in another.
DELETE FROM alert_outbox;
DELETE FROM alert_inbox;
DELETE FROM alert_notes;
