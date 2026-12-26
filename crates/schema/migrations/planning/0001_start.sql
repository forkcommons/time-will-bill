CREATE TABLE planning_assignments (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id INTEGER REFERENCES users(id) ON DELETE SET NULL, -- NULL = open place
    project_id INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    task_id INTEGER REFERENCES tasks(id) ON DELETE SET NULL,
    title TEXT,
    start_date TEXT NOT NULL, -- date
    end_date TEXT NOT NULL, -- date
    hours_per_day INTEGER NOT NULL DEFAULT 80000, -- dec4
    notes TEXT,
    created_by INTEGER REFERENCES users(id) ON DELETE SET NULL,
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL -- instant
) STRICT;
CREATE INDEX ix_planning_assignments_user_id ON planning_assignments (user_id);
CREATE INDEX ix_planning_assignments_project_id ON planning_assignments (project_id);
CREATE INDEX ix_planning_assignments_task_id ON planning_assignments (task_id);
CREATE INDEX ix_planning_assignments_start_date ON planning_assignments (start_date);
CREATE INDEX ix_planning_assignments_end_date ON planning_assignments (end_date);
