-- An AI answer's cell keeps the sources it cites, in its order; NULL for one citing nothing (Maps' orderings).
ALTER TABLE rank_scan_cells ADD COLUMN cited TEXT CHECK (cited IS NULL OR (json_valid(cited) AND json_array_length(cited) > 0));
