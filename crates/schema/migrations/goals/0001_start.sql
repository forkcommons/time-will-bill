CREATE TABLE weekly_time_goals (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id INTEGER NOT NULL REFERENCES users(id),
    target_hours INTEGER NOT NULL, -- dec4
    week_start_date TEXT NOT NULL, -- date
    week_end_date TEXT NOT NULL, -- date
    exclude_weekends INTEGER NOT NULL DEFAULT 0 CHECK (exclude_weekends IN (0,1)), -- bool
    status TEXT NOT NULL DEFAULT 'active',
    notes TEXT,
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL -- instant
) STRICT;
CREATE INDEX ix_weekly_time_goals_user_id ON weekly_time_goals (user_id);
CREATE INDEX ix_weekly_time_goals_week_start_date ON weekly_time_goals (week_start_date);
