CREATE TABLE report_email_schedules (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    saved_view_id INTEGER NOT NULL REFERENCES saved_report_views(id),
    recipients TEXT NOT NULL,
    cadence TEXT NOT NULL,
    cron TEXT,
    timezone TEXT,
    next_run_at TEXT, -- instant
    last_run_at TEXT, -- instant
    active INTEGER NOT NULL DEFAULT 1 CHECK (active IN (0,1)), -- bool
    split_by_salesman INTEGER NOT NULL DEFAULT 0 CHECK (split_by_salesman IN (0,1)), -- bool
    salesman_field_name TEXT,
    email_distribution_mode TEXT,
    recipient_email_template TEXT,
    use_last_month_dates INTEGER NOT NULL DEFAULT 0 CHECK (use_last_month_dates IN (0,1)), -- bool
    created_by INTEGER NOT NULL REFERENCES users(id),
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL -- instant
) STRICT;
CREATE INDEX ix_report_email_schedules_saved_view_id ON report_email_schedules (saved_view_id);
