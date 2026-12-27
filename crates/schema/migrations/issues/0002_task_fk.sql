-- Foreign keys to `tasks` take the action the old delete did by hand (tasks area, line 24:
-- no other area writes these tables). Table rebuild because SQLite keeps the action in the table.
CREATE TABLE issues__fknew (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    client_id INTEGER NOT NULL REFERENCES clients(id),
    project_id INTEGER REFERENCES projects(id),
    task_id INTEGER REFERENCES tasks(id) ON DELETE SET NULL,
    title TEXT NOT NULL,
    description TEXT,
    status TEXT NOT NULL DEFAULT 'open',
    priority TEXT NOT NULL DEFAULT 'medium',
    submitted_by_client INTEGER NOT NULL DEFAULT 1 CHECK (submitted_by_client IN (0,1)), -- bool
    client_submitter_name TEXT,
    client_submitter_email TEXT,
    assigned_to INTEGER REFERENCES users(id),
    created_by INTEGER REFERENCES users(id),
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL, -- instant
    resolved_at TEXT, -- instant
    closed_at TEXT -- instant
) STRICT;
INSERT INTO issues__fknew SELECT * FROM issues;
DROP TABLE issues;
ALTER TABLE issues__fknew RENAME TO issues;
CREATE INDEX IF NOT EXISTS ix_issues_assigned_to ON issues (assigned_to);
CREATE INDEX IF NOT EXISTS ix_issues_client_id ON issues (client_id);
CREATE INDEX IF NOT EXISTS ix_issues_created_by ON issues (created_by);
CREATE INDEX IF NOT EXISTS ix_issues_project_id ON issues (project_id);
CREATE INDEX IF NOT EXISTS ix_issues_status ON issues (status);
CREATE INDEX IF NOT EXISTS ix_issues_task_id ON issues (task_id);
CREATE INDEX IF NOT EXISTS ix_issues_title ON issues (title);
