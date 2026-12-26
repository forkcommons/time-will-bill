CREATE TABLE workflow_rules (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL,
    description TEXT,
    trigger_type TEXT NOT NULL,
    trigger_conditions TEXT, -- json
    actions TEXT NOT NULL, -- json
    enabled INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0,1)), -- bool
    priority INTEGER NOT NULL DEFAULT 0,
    user_id INTEGER NOT NULL REFERENCES users(id),
    created_by INTEGER NOT NULL REFERENCES users(id),
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL, -- instant
    last_executed_at TEXT, -- instant
    execution_count INTEGER NOT NULL DEFAULT 0
) STRICT;
CREATE INDEX ix_workflow_rules_user_id ON workflow_rules (user_id);

CREATE TABLE workflow_templates (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL,
    description TEXT,
    category TEXT,
    tags TEXT, -- json
    trigger_type TEXT NOT NULL,
    trigger_conditions TEXT, -- json
    actions TEXT NOT NULL, -- json
    is_public INTEGER NOT NULL DEFAULT 0 CHECK (is_public IN (0,1)), -- bool
    created_by INTEGER NOT NULL REFERENCES users(id),
    usage_count INTEGER NOT NULL DEFAULT 0,
    last_used_at TEXT, -- instant
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL -- instant
) STRICT;
CREATE INDEX ix_workflow_templates_category ON workflow_templates (category);
CREATE INDEX ix_workflow_templates_created_by ON workflow_templates (created_by);
CREATE INDEX ix_workflow_templates_is_public ON workflow_templates (is_public);
CREATE INDEX ix_workflow_templates_name ON workflow_templates (name);

CREATE TABLE workflow_executions (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    rule_id INTEGER NOT NULL REFERENCES workflow_rules(id),
    executed_at TEXT NOT NULL, -- instant
    success INTEGER NOT NULL CHECK (success IN (0,1)), -- bool
    error_message TEXT,
    result TEXT, -- json
    trigger_event TEXT, -- json
    execution_time_ms INTEGER
) STRICT;
CREATE INDEX ix_workflow_executions_executed_at ON workflow_executions (executed_at);
CREATE INDEX ix_workflow_executions_rule_id ON workflow_executions (rule_id);
