CREATE TABLE user_favorite_projects (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    project_id INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    created_at TEXT NOT NULL, -- instant
    UNIQUE (user_id, project_id)
) STRICT;
CREATE INDEX ix_user_favorite_projects_project_id ON user_favorite_projects (project_id);
CREATE INDEX ix_user_favorite_projects_user_id ON user_favorite_projects (user_id);

CREATE TABLE time_entries (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id INTEGER NOT NULL REFERENCES users(id),
    project_id INTEGER REFERENCES projects(id),
    client_id INTEGER REFERENCES clients(id),
    task_id INTEGER REFERENCES tasks(id),
    work_date TEXT NOT NULL, -- date
    start_time TEXT NOT NULL, -- instant
    end_time TEXT, -- instant
    duration_seconds INTEGER,
    break_seconds INTEGER DEFAULT 0,
    paused_at TEXT, -- instant
    notes TEXT,
    tags TEXT,
    source TEXT NOT NULL DEFAULT 'manual',
    billable INTEGER NOT NULL DEFAULT 1 CHECK (billable IN (0,1)), -- bool
    billable_rate INTEGER, -- dec4
    cost_rate INTEGER, -- dec4
    paid INTEGER NOT NULL DEFAULT 0 CHECK (paid IN (0,1)), -- bool
    invoice_number TEXT,
    custom_fields TEXT, -- json
    last_heartbeat_at TEXT, -- instant
    idle_notified_at TEXT, -- instant
    idle_flagged_at TEXT, -- instant
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL -- instant
) STRICT;
CREATE INDEX ix_time_entries_client_id ON time_entries (client_id);
CREATE INDEX ix_time_entries_end_time ON time_entries (end_time);
CREATE INDEX ix_time_entries_last_heartbeat_at ON time_entries (last_heartbeat_at);
CREATE INDEX ix_time_entries_paid ON time_entries (paid);
CREATE INDEX ix_time_entries_project_id ON time_entries (project_id);
CREATE INDEX ix_time_entries_start_time ON time_entries (start_time);
CREATE INDEX ix_time_entries_task_id ON time_entries (task_id);
CREATE INDEX ix_time_entries_user_id ON time_entries (user_id);
