ALTER TABLE rank_scans DROP COLUMN dropped;
ALTER TABLE rank_scans DROP COLUMN schedule;
DROP INDEX rank_scan_schedules_due;
DROP TABLE rank_scan_schedules;
