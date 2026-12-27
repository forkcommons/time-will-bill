-- Foreign keys to `tasks` take the action the old delete did by hand (tasks area, line 24:
-- no other area writes these tables). Table rebuild because SQLite keeps the action in the table.
CREATE TABLE time_entry_templates__fknew (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id INTEGER NOT NULL REFERENCES users(id),
    name TEXT NOT NULL,
    description TEXT,
    project_id INTEGER REFERENCES projects(id),
    task_id INTEGER REFERENCES tasks(id) ON DELETE SET NULL,
    default_duration_minutes INTEGER,
    default_notes TEXT,
    tags TEXT,
    billable INTEGER NOT NULL DEFAULT 1 CHECK (billable IN (0,1)), -- bool
    usage_count INTEGER NOT NULL DEFAULT 0,
    last_used_at TEXT, -- instant
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL -- instant
) STRICT;
INSERT INTO time_entry_templates__fknew SELECT * FROM time_entry_templates;
DROP TABLE time_entry_templates;
ALTER TABLE time_entry_templates__fknew RENAME TO time_entry_templates;
CREATE INDEX IF NOT EXISTS ix_time_entry_templates_project_id ON time_entry_templates (project_id);
CREATE INDEX IF NOT EXISTS ix_time_entry_templates_task_id ON time_entry_templates (task_id);
CREATE INDEX IF NOT EXISTS ix_time_entry_templates_user_id ON time_entry_templates (user_id);
