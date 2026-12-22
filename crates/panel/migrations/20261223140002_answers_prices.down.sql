-- answers.*'s unit costs stay in unit_costs, append-only
DELETE FROM token_multipliers WHERE item LIKE 'answers.%';
