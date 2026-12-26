-- One reminder to log time for each person, day and hour, so that a job that runs twice sends one mail.
CREATE TABLE remind_to_log_runs (
    user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    local_date TEXT NOT NULL, -- date
    hour INTEGER NOT NULL,
    sent_at TEXT NOT NULL, -- instant
    PRIMARY KEY (user_id, local_date, hour)
) STRICT;
