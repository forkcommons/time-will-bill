CREATE TABLE backup_job_state (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    last_run_date TEXT -- YYYY-MM-DD in the office time zone
) STRICT;
