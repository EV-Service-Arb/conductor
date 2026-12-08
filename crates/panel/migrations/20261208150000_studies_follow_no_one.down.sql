DROP TRIGGER published_studies_released;

UPDATE published_studies SET definition = json_set(definition, '$.target', json('null'));

CREATE TRIGGER published_studies_released BEFORE UPDATE ON published_studies
WHEN NEW.sha IS NOT OLD.sha OR NEW.definition IS NOT OLD.definition OR NEW.listing_version IS NOT OLD.listing_version
	OR NEW.author IS NOT OLD.author OR NEW.title IS NOT OLD.title OR NEW.at IS NOT OLD.at OR OLD.withdrawn_at IS NOT NULL
BEGIN
	SELECT RAISE(ABORT, 'a published study is released for good, and withdrawn once: UPDATE refused');
END;
