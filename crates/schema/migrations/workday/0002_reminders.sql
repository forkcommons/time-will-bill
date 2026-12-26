-- One missed clock-in mail per person and day, so that the clock job is safe to run twice.
CREATE TABLE workday_missed_clock_in_runs (
    user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    local_date TEXT NOT NULL, -- date
    sent_at TEXT NOT NULL, -- instant
    PRIMARY KEY (user_id, local_date)
) STRICT;
