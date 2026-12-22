CREATE TABLE placement_pulls (
	study TEXT PRIMARY KEY CHECK (length(study) = 64),
	since INTEGER NOT NULL
) STRICT;
