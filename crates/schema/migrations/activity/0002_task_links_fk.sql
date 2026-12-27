-- Foreign keys to `tasks` take the action the old delete did by hand (tasks area, line 24:
-- no other area writes these tables). Table rebuild because SQLite keeps the action in the table.
CREATE TABLE pending_activities__fknew (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id INTEGER NOT NULL REFERENCES users(id),
    aw_bucket TEXT,
    app_name TEXT,
    title TEXT,
    url TEXT,
    started_at TEXT NOT NULL, -- instant
    duration_seconds INTEGER NOT NULL DEFAULT 0,
    matched_rule_id INTEGER REFERENCES activitywatch_rules(id),
    suggested_project_id INTEGER REFERENCES projects(id),
    suggested_task_id INTEGER REFERENCES tasks(id) ON DELETE SET NULL,
    suggested_billable INTEGER NOT NULL DEFAULT 1 CHECK (suggested_billable IN (0,1)), -- bool
    external_uid TEXT,
    status TEXT NOT NULL DEFAULT 'pending',
    notes TEXT,
    created_at TEXT NOT NULL -- instant
) STRICT;
INSERT INTO pending_activities__fknew SELECT * FROM pending_activities;
DROP TABLE pending_activities;
ALTER TABLE pending_activities__fknew RENAME TO pending_activities;
CREATE INDEX IF NOT EXISTS ix_pending_activities_external_uid ON pending_activities (external_uid);
CREATE INDEX IF NOT EXISTS ix_pending_activities_status ON pending_activities (status);
CREATE INDEX IF NOT EXISTS ix_pending_activities_user_id ON pending_activities (user_id);

CREATE TABLE task_activities__fknew (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    task_id INTEGER NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
    user_id INTEGER REFERENCES users(id),
    event TEXT NOT NULL,
    details TEXT,
    created_at TEXT NOT NULL -- instant
) STRICT;
INSERT INTO task_activities__fknew SELECT * FROM task_activities;
DROP TABLE task_activities;
ALTER TABLE task_activities__fknew RENAME TO task_activities;
CREATE INDEX IF NOT EXISTS ix_task_activities_created_at ON task_activities (created_at);
CREATE INDEX IF NOT EXISTS ix_task_activities_event ON task_activities (event);
CREATE INDEX IF NOT EXISTS ix_task_activities_task_id ON task_activities (task_id);
CREATE INDEX IF NOT EXISTS ix_task_activities_user_id ON task_activities (user_id);
