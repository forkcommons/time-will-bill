CREATE TABLE recurring_tasks (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL,
    project_id INTEGER NOT NULL REFERENCES projects(id),
    frequency TEXT NOT NULL,
    interval INTEGER NOT NULL DEFAULT 1,
    next_run_date TEXT NOT NULL, -- date
    end_date TEXT, -- date
    task_name_template TEXT NOT NULL,
    description TEXT,
    priority TEXT NOT NULL DEFAULT 'medium',
    estimated_hours INTEGER, -- dec4
    is_active INTEGER NOT NULL DEFAULT 1 CHECK (is_active IN (0,1)), -- bool
    auto_assign INTEGER NOT NULL DEFAULT 0 CHECK (auto_assign IN (0,1)), -- bool
    created_by INTEGER NOT NULL REFERENCES users(id),
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL, -- instant
    last_created_at TEXT, -- instant
    tasks_created_count INTEGER NOT NULL DEFAULT 0
) STRICT;
CREATE INDEX ix_recurring_tasks_project_id ON recurring_tasks (project_id);

CREATE TABLE recurring_task_assignees (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    recurring_task_id INTEGER NOT NULL REFERENCES recurring_tasks(id) ON DELETE CASCADE,
    user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    created_at TEXT NOT NULL, -- instant
    UNIQUE (recurring_task_id, user_id)
) STRICT;
CREATE INDEX ix_recurring_task_assignees_recurring_task_id ON recurring_task_assignees (recurring_task_id);
CREATE INDEX ix_recurring_task_assignees_user_id ON recurring_task_assignees (user_id);
