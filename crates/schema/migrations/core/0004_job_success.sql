-- A daily job is due until it succeeded once on the day.
ALTER TABLE core_job_runs ADD COLUMN last_success_at TEXT; -- instant
UPDATE core_job_runs SET last_success_at = last_finished_at WHERE ok = 1;
