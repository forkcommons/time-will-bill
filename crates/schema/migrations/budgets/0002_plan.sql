-- Budgets of the agreed plan (lines 34-39): per-person budgets, per-task budgets, monthly reset,
-- and the record of the alert mail sent once per limit and period.

CREATE TABLE project_person_budgets (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    project_id INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    budget_hours INTEGER, -- dec4
    budget_amount INTEGER, -- dec4
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL, -- instant
    UNIQUE (project_id, user_id)
) STRICT;
CREATE INDEX ix_project_person_budgets_project_id ON project_person_budgets (project_id);
CREATE INDEX ix_project_person_budgets_user_id ON project_person_budgets (user_id);

CREATE TABLE project_task_budgets (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    project_id INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    task_id INTEGER NOT NULL UNIQUE REFERENCES tasks(id) ON DELETE CASCADE,
    budget_hours INTEGER, -- dec4
    budget_amount INTEGER, -- dec4
    threshold_percent INTEGER NOT NULL DEFAULT 80,
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL -- instant
) STRICT;
CREATE INDEX ix_project_task_budgets_project_id ON project_task_budgets (project_id);
CREATE INDEX ix_project_task_budgets_task_id ON project_task_budgets (task_id);

CREATE TABLE project_budget_settings (
    project_id INTEGER PRIMARY KEY REFERENCES projects(id) ON DELETE CASCADE,
    resets_monthly INTEGER NOT NULL DEFAULT 0 CHECK (resets_monthly IN (0,1)), -- bool
    updated_at TEXT NOT NULL -- instant
) STRICT;

CREATE TABLE budget_alert_marks (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    project_id INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    scope TEXT NOT NULL, -- 'project' | 'person' | 'task'
    ref_id INTEGER NOT NULL DEFAULT 0,
    alert_type TEXT NOT NULL,
    period_key TEXT NOT NULL,
    alert_id INTEGER REFERENCES budget_alerts(id) ON DELETE SET NULL,
    created_at TEXT NOT NULL, -- instant
    UNIQUE (project_id, scope, ref_id, alert_type, period_key)
) STRICT;
CREATE INDEX ix_budget_alert_marks_project_id ON budget_alert_marks (project_id);
CREATE INDEX ix_budget_alert_marks_alert_id ON budget_alert_marks (alert_id);
