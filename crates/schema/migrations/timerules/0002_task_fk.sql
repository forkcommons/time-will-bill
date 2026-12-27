-- Foreign keys to `tasks` take the action the old delete did by hand (tasks area, line 24:
-- no other area writes these tables). Table rebuild because SQLite keeps the action in the table.
CREATE TABLE recurring_blocks__fknew (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id INTEGER NOT NULL REFERENCES users(id),
    project_id INTEGER NOT NULL REFERENCES projects(id),
    task_id INTEGER REFERENCES tasks(id) ON DELETE SET NULL,
    name TEXT NOT NULL,
    recurrence TEXT NOT NULL DEFAULT 'weekly',
    weekdays TEXT,
    start_time_local TEXT NOT NULL,
    end_time_local TEXT NOT NULL,
    starts_on TEXT, -- date
    ends_on TEXT, -- date
    is_active INTEGER NOT NULL DEFAULT 1 CHECK (is_active IN (0,1)), -- bool
    notes TEXT,
    tags TEXT,
    billable INTEGER NOT NULL DEFAULT 1 CHECK (billable IN (0,1)), -- bool
    last_generated_at TEXT, -- instant
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL -- instant
) STRICT;
INSERT INTO recurring_blocks__fknew SELECT * FROM recurring_blocks;
DROP TABLE recurring_blocks;
ALTER TABLE recurring_blocks__fknew RENAME TO recurring_blocks;
CREATE INDEX IF NOT EXISTS ix_recurring_blocks_project_id ON recurring_blocks (project_id);
CREATE INDEX IF NOT EXISTS ix_recurring_blocks_task_id ON recurring_blocks (task_id);
CREATE INDEX IF NOT EXISTS ix_recurring_blocks_user_id ON recurring_blocks (user_id);
