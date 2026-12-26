CREATE TABLE milestones (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    project_id INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    name TEXT NOT NULL,
    description TEXT,
    due_date TEXT, -- date
    status TEXT NOT NULL DEFAULT 'upcoming',
    created_by INTEGER REFERENCES users(id) ON DELETE SET NULL,
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL -- instant
) STRICT;
CREATE INDEX ix_milestones_created_by ON milestones (created_by);
CREATE INDEX ix_milestones_due_date ON milestones (due_date);
CREATE INDEX ix_milestones_project_id ON milestones (project_id);
CREATE INDEX ix_milestones_status ON milestones (status);

CREATE TABLE tasks (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    project_id INTEGER NOT NULL REFERENCES projects(id),
    name TEXT NOT NULL,
    description TEXT,
    status TEXT NOT NULL DEFAULT 'todo',
    priority TEXT NOT NULL DEFAULT 'medium',
    estimated_hours INTEGER, -- dec4
    hourly_rate INTEGER, -- dec4
    due_date TEXT, -- date
    created_by INTEGER NOT NULL REFERENCES users(id),
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL, -- instant
    started_at TEXT, -- instant
    completed_at TEXT, -- instant
    color TEXT,
    tags TEXT,
    custom_fields TEXT, -- json
    external_ref TEXT,
    milestone_id INTEGER REFERENCES milestones(id) ON DELETE SET NULL
) STRICT;
CREATE INDEX ix_tasks_created_by ON tasks (created_by);
CREATE INDEX ix_tasks_due_date ON tasks (due_date);
CREATE INDEX ix_tasks_external_ref ON tasks (external_ref);
CREATE INDEX ix_tasks_milestone_id ON tasks (milestone_id);
CREATE INDEX ix_tasks_name ON tasks (name);
CREATE INDEX ix_tasks_project_id ON tasks (project_id);
CREATE INDEX ix_tasks_status ON tasks (status);

CREATE TABLE task_assignees (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    task_id INTEGER NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
    user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    created_at TEXT NOT NULL, -- instant
    UNIQUE (task_id, user_id)
) STRICT;
CREATE INDEX ix_task_assignees_task_id ON task_assignees (task_id);
CREATE INDEX ix_task_assignees_user_id ON task_assignees (user_id);

CREATE TABLE task_checklist_items (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    task_id INTEGER NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
    text TEXT NOT NULL,
    is_done INTEGER NOT NULL DEFAULT 0 CHECK (is_done IN (0,1)), -- bool
    position INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL -- instant
) STRICT;
CREATE INDEX ix_task_checklist_items_position ON task_checklist_items (position);
CREATE INDEX ix_task_checklist_items_task_id ON task_checklist_items (task_id);

CREATE TABLE task_dependencies (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    task_id INTEGER NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
    depends_on_id INTEGER NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
    dependency_type TEXT NOT NULL DEFAULT 'finish_to_start',
    created_at TEXT NOT NULL, -- instant
    UNIQUE (task_id, depends_on_id)
) STRICT;
CREATE INDEX ix_task_dependencies_depends_on_id ON task_dependencies (depends_on_id);
CREATE INDEX ix_task_dependencies_task_id ON task_dependencies (task_id);
