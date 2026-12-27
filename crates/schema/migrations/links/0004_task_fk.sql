-- Foreign keys to `tasks` take the action the old delete did by hand (tasks area, line 24:
-- no other area writes these tables). Table rebuild because SQLite keeps the action in the table.
CREATE TABLE activitywatch_rules__fknew (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id INTEGER NOT NULL REFERENCES users(id),
    name TEXT NOT NULL,
    pattern_type TEXT NOT NULL DEFAULT 'app',
    pattern_value TEXT NOT NULL,
    project_id INTEGER REFERENCES projects(id),
    task_id INTEGER REFERENCES tasks(id) ON DELETE SET NULL,
    tags TEXT, -- json
    billable INTEGER NOT NULL DEFAULT 1 CHECK (billable IN (0,1)), -- bool
    min_duration_seconds INTEGER,
    priority INTEGER NOT NULL DEFAULT 100,
    is_active INTEGER NOT NULL DEFAULT 1 CHECK (is_active IN (0,1)), -- bool
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL -- instant
) STRICT;
INSERT INTO activitywatch_rules__fknew SELECT * FROM activitywatch_rules;
DROP TABLE activitywatch_rules;
ALTER TABLE activitywatch_rules__fknew RENAME TO activitywatch_rules;
CREATE INDEX IF NOT EXISTS ix_activitywatch_rules_user_id ON activitywatch_rules (user_id);
