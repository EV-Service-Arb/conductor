-- An AI answer is one DataForSEO live task: ChatGPT's and Gemini's scrapers and AI Mode $0.004, the organic SERP
-- with its AI Overview $0.002 + $0.002, Perplexity's at most ($0.0006 + sonar's $0.005 a request + 2048 answer tokens
-- at $1/M, its prompt's beside them). The admin's to change.
INSERT INTO unit_costs (item, usd_micros, set_by, set_at) VALUES
	('answers.chat_gpt', 4000, 'seed: DataForSEO, ChatGPT LLM scraper live advanced', CAST(unixepoch('subsec') * 1000000 AS INTEGER)),
	('answers.gemini', 4000, 'seed: DataForSEO, Gemini LLM scraper live advanced', CAST(unixepoch('subsec') * 1000000 AS INTEGER)),
	('answers.perplexity', 8000, 'seed: DataForSEO, Perplexity LLM responses live, sonar, at most', CAST(unixepoch('subsec') * 1000000 AS INTEGER)),
	('answers.ai_mode', 4000, 'seed: DataForSEO, Google AI Mode live advanced', CAST(unixepoch('subsec') * 1000000 AS INTEGER)),
	('answers.ai_overview', 4000, 'seed: DataForSEO, Google organic live advanced with its AI Overview', CAST(unixepoch('subsec') * 1000000 AS INTEGER));
INSERT INTO token_multipliers (item, permille, set_by, set_at) VALUES
	('answers.chat_gpt', 1000, 'seed', CAST(unixepoch('subsec') * 1000000 AS INTEGER)),
	('answers.gemini', 1000, 'seed', CAST(unixepoch('subsec') * 1000000 AS INTEGER)),
	('answers.perplexity', 1000, 'seed', CAST(unixepoch('subsec') * 1000000 AS INTEGER)),
	('answers.ai_mode', 1000, 'seed', CAST(unixepoch('subsec') * 1000000 AS INTEGER)),
	('answers.ai_overview', 1000, 'seed', CAST(unixepoch('subsec') * 1000000 AS INTEGER));
