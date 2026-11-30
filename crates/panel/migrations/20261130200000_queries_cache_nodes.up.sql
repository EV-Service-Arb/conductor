-- Where each gop answer was asked from and with which field mask, noted the first time placement is
-- served it (gmaps_optimal_placement's docs/ARCHITECTURE.md, Held, and a pull). Not in the key.
CREATE TABLE queries_cache_nodes (
	key BLOB PRIMARY KEY CHECK (length(key) = 32),
	mask TEXT NOT NULL,
	lat REAL NOT NULL,
	lng REAL NOT NULL,
	node TEXT NOT NULL CHECK (json_valid(node))
) STRICT;

CREATE INDEX queries_cache_nodes_at ON queries_cache_nodes (lat, lng);
