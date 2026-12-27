-- The weekly and monthly reports run once for their day or month, also when the job is tried twice.
CREATE TABLE timed_report_job_runs (
    job TEXT NOT NULL,
    marker TEXT NOT NULL,
    ran_at TEXT NOT NULL, -- instant
    PRIMARY KEY (job, marker)
) STRICT;
