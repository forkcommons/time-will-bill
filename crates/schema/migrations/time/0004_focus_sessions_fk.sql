-- Foreign keys to `tasks` take the action the old delete did by hand (tasks area, line 24:
-- no other area writes these tables). Table rebuild because SQLite keeps the action in the table.
CREATE TABLE focus_sessions__fknew (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id INTEGER NOT NULL REFERENCES users(id),
    project_id INTEGER REFERENCES projects(id),
    task_id INTEGER REFERENCES tasks(id) ON DELETE SET NULL,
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
INSERT INTO focus_sessions__fknew SELECT * FROM focus_sessions;
DROP TABLE focus_sessions;
ALTER TABLE focus_sessions__fknew RENAME TO focus_sessions;
CREATE INDEX IF NOT EXISTS ix_focus_sessions_project_id ON focus_sessions (project_id);
CREATE INDEX IF NOT EXISTS ix_focus_sessions_task_id ON focus_sessions (task_id);
CREATE INDEX IF NOT EXISTS ix_focus_sessions_time_entry_id ON focus_sessions (time_entry_id);
CREATE INDEX IF NOT EXISTS ix_focus_sessions_user_id ON focus_sessions (user_id);
