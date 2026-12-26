CREATE TABLE activities (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id INTEGER NOT NULL REFERENCES users(id),
    action TEXT NOT NULL,
    entity_type TEXT NOT NULL,
    entity_id INTEGER NOT NULL,
    entity_name TEXT,
    description TEXT,
    extra_data TEXT, -- json
    ip_address TEXT,
    user_agent TEXT,
    created_at TEXT NOT NULL -- instant
) STRICT;
CREATE INDEX ix_activities_action ON activities (action);
CREATE INDEX ix_activities_created_at ON activities (created_at);
CREATE INDEX ix_activities_entity ON activities (entity_type, entity_id);
CREATE INDEX ix_activities_entity_id ON activities (entity_id);
CREATE INDEX ix_activities_entity_type ON activities (entity_type);
CREATE INDEX ix_activities_user_created ON activities (user_id, created_at);
CREATE INDEX ix_activities_user_id ON activities (user_id);

CREATE TABLE audit_logs (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id INTEGER REFERENCES users(id) ON DELETE SET NULL,
    entity_type TEXT NOT NULL,
    entity_id INTEGER NOT NULL,
    entity_name TEXT,
    action TEXT NOT NULL,
    field_name TEXT,
    old_value TEXT,
    new_value TEXT,
    change_description TEXT,
    reason TEXT,
    entity_metadata TEXT, -- json
    full_old_state TEXT,
    full_new_state TEXT,
    ip_address TEXT,
    user_agent TEXT,
    request_path TEXT,
    created_at TEXT NOT NULL -- instant
) STRICT;
CREATE INDEX ix_audit_logs_action ON audit_logs (action);
CREATE INDEX ix_audit_logs_created_at ON audit_logs (created_at);
CREATE INDEX ix_audit_logs_entity ON audit_logs (entity_type, entity_id);
CREATE INDEX ix_audit_logs_entity_id ON audit_logs (entity_id);
CREATE INDEX ix_audit_logs_entity_type ON audit_logs (entity_type);
CREATE INDEX ix_audit_logs_field_name ON audit_logs (field_name);
CREATE INDEX ix_audit_logs_user_created ON audit_logs (user_id, created_at);
CREATE INDEX ix_audit_logs_user_id ON audit_logs (user_id);

CREATE TABLE task_activities (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    task_id INTEGER NOT NULL REFERENCES tasks(id),
    user_id INTEGER REFERENCES users(id),
    event TEXT NOT NULL,
    details TEXT,
    created_at TEXT NOT NULL -- instant
) STRICT;
CREATE INDEX ix_task_activities_created_at ON task_activities (created_at);
CREATE INDEX ix_task_activities_event ON task_activities (event);
CREATE INDEX ix_task_activities_task_id ON task_activities (task_id);
CREATE INDEX ix_task_activities_user_id ON task_activities (user_id);

CREATE TABLE pending_activities (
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
    suggested_task_id INTEGER REFERENCES tasks(id),
    suggested_billable INTEGER NOT NULL DEFAULT 1 CHECK (suggested_billable IN (0,1)), -- bool
    external_uid TEXT,
    status TEXT NOT NULL DEFAULT 'pending',
    notes TEXT,
    created_at TEXT NOT NULL -- instant
) STRICT;
CREATE INDEX ix_pending_activities_external_uid ON pending_activities (external_uid);
CREATE INDEX ix_pending_activities_status ON pending_activities (status);
CREATE INDEX ix_pending_activities_user_id ON pending_activities (user_id);
