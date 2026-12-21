-- The step of sa_alerts::LEAD_STEPS from which a person is told of a lead still waiting; no row: from
-- its first note, new_lead.
CREATE TABLE alert_lead_steps (
	user_id BLOB PRIMARY KEY CHECK (length(user_id) = 16),
	step INTEGER NOT NULL CHECK (step BETWEEN 1 AND 4)
) STRICT;
