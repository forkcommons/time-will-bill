CREATE TABLE budget_alerts (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    project_id INTEGER NOT NULL REFERENCES projects(id),
    alert_type TEXT NOT NULL,
    alert_level TEXT NOT NULL,
    budget_consumed_percent INTEGER NOT NULL, -- dec4
    budget_amount INTEGER NOT NULL, -- dec4
    consumed_amount INTEGER NOT NULL, -- dec4
    message TEXT NOT NULL,
    is_acknowledged INTEGER NOT NULL DEFAULT 0 CHECK (is_acknowledged IN (0,1)), -- bool
    acknowledged_by INTEGER REFERENCES users(id),
    acknowledged_at TEXT, -- instant
    created_at TEXT NOT NULL -- instant
) STRICT;
CREATE INDEX ix_budget_alerts_acknowledged_by ON budget_alerts (acknowledged_by);
CREATE INDEX ix_budget_alerts_created_at ON budget_alerts (created_at);
CREATE INDEX ix_budget_alerts_project_id ON budget_alerts (project_id);
