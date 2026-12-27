CREATE TABLE IF NOT EXISTS focus_sessions (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id INTEGER NOT NULL REFERENCES users(id),
    project_id INTEGER REFERENCES projects(id),
    task_id INTEGER REFERENCES tasks(id),
    time_entry_id INTEGER REFERENCES time_entries(id),
    started_at TEXT NOT NULL, -- instant
    ended_at TEXT, -- instant
    pomodoro_length INTEGER NOT NULL DEFAULT 25,
    short_break_length INTEGER NOT NULL DEFAULT 5,
    long_break_length INTEGER NOT NULL DEFAULT 15,
    long_break_interval INTEGER NOT NULL DEFAULT 4,
    cycles_completed INTEGER NOT NULL DEFAULT 0,
    interruptions INTEGER NOT NULL DEFAULT 0,
    notes TEXT,
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL -- instant
) STRICT;
CREATE INDEX IF NOT EXISTS ix_focus_sessions_project_id ON focus_sessions (project_id);
CREATE INDEX IF NOT EXISTS ix_focus_sessions_task_id ON focus_sessions (task_id);
CREATE INDEX IF NOT EXISTS ix_focus_sessions_time_entry_id ON focus_sessions (time_entry_id);
CREATE INDEX IF NOT EXISTS ix_focus_sessions_user_id ON focus_sessions (user_id);
