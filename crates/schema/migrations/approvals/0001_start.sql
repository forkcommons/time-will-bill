CREATE TABLE timesheet_policies (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    default_period_type TEXT NOT NULL DEFAULT 'weekly',
    auto_lock_days INTEGER,
    approver_user_ids TEXT,
    enable_multi_level_approval INTEGER NOT NULL DEFAULT 0 CHECK (enable_multi_level_approval IN (0,1)), -- bool
    require_rejection_comment INTEGER NOT NULL DEFAULT 1 CHECK (require_rejection_comment IN (0,1)), -- bool
    enable_admin_override INTEGER NOT NULL DEFAULT 1 CHECK (enable_admin_override IN (0,1)), -- bool
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL -- instant
) STRICT;

CREATE TABLE approval_policies (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    project_id INTEGER REFERENCES projects(id),
    user_id INTEGER REFERENCES users(id),
    applies_to_all INTEGER NOT NULL DEFAULT 0 CHECK (applies_to_all IN (0,1)), -- bool
    requires_approval INTEGER NOT NULL DEFAULT 1 CHECK (requires_approval IN (0,1)), -- bool
    approval_levels INTEGER NOT NULL DEFAULT 1,
    approver_user_ids TEXT,
    min_hours INTEGER, -- dec4
    billable_only INTEGER NOT NULL DEFAULT 0 CHECK (billable_only IN (0,1)), -- bool
    auto_approve_after_hours INTEGER,
    auto_approve_for_admins INTEGER NOT NULL DEFAULT 0 CHECK (auto_approve_for_admins IN (0,1)), -- bool
    enabled INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0,1)), -- bool
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL -- instant
) STRICT;
CREATE INDEX ix_approval_policies_project_id ON approval_policies (project_id);
CREATE INDEX ix_approval_policies_user_id ON approval_policies (user_id);

CREATE TABLE timesheet_periods (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id INTEGER NOT NULL REFERENCES users(id),
    period_type TEXT NOT NULL DEFAULT 'weekly',
    period_start TEXT NOT NULL, -- date
    period_end TEXT NOT NULL, -- date
    status TEXT NOT NULL DEFAULT 'draft',
    submitted_at TEXT, -- instant
    submitted_by INTEGER REFERENCES users(id),
    approved_at TEXT, -- instant
    approved_by INTEGER REFERENCES users(id),
    secondary_approved_at TEXT, -- instant
    secondary_approved_by INTEGER REFERENCES users(id),
    rejected_at TEXT, -- instant
    rejected_by INTEGER REFERENCES users(id),
    rejection_reason TEXT,
    closed_at TEXT, -- instant
    closed_by INTEGER REFERENCES users(id),
    close_reason TEXT,
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL, -- instant
    UNIQUE (user_id, period_type, period_start, period_end)
) STRICT;
CREATE INDEX ix_timesheet_period_user_status ON timesheet_periods (user_id, status);
CREATE INDEX ix_timesheet_periods_approved_by ON timesheet_periods (approved_by);
CREATE INDEX ix_timesheet_periods_closed_by ON timesheet_periods (closed_by);
CREATE INDEX ix_timesheet_periods_period_end ON timesheet_periods (period_end);
CREATE INDEX ix_timesheet_periods_period_start ON timesheet_periods (period_start);
CREATE INDEX ix_timesheet_periods_rejected_by ON timesheet_periods (rejected_by);
CREATE INDEX ix_timesheet_periods_secondary_approved_by ON timesheet_periods (secondary_approved_by);
CREATE INDEX ix_timesheet_periods_status ON timesheet_periods (status);
CREATE INDEX ix_timesheet_periods_submitted_by ON timesheet_periods (submitted_by);
CREATE INDEX ix_timesheet_periods_user_id ON timesheet_periods (user_id);

CREATE TABLE client_time_approvals (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    time_entry_id INTEGER NOT NULL REFERENCES time_entries(id),
    project_id INTEGER NOT NULL REFERENCES projects(id),
    client_id INTEGER NOT NULL REFERENCES clients(id),
    status TEXT NOT NULL DEFAULT 'pending',
    requested_by INTEGER NOT NULL REFERENCES users(id),
    approved_by INTEGER,
    requested_at TEXT NOT NULL, -- instant
    approved_at TEXT, -- instant
    rejected_at TEXT, -- instant
    request_comment TEXT,
    approval_comment TEXT,
    rejection_reason TEXT,
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL -- instant
) STRICT;
CREATE INDEX ix_client_time_approvals_client_id ON client_time_approvals (client_id);
CREATE INDEX ix_client_time_approvals_project_id ON client_time_approvals (project_id);
CREATE INDEX ix_client_time_approvals_requested_by ON client_time_approvals (requested_by);
CREATE INDEX ix_client_time_approvals_status ON client_time_approvals (status);
CREATE INDEX ix_client_time_approvals_time_entry_id ON client_time_approvals (time_entry_id);

CREATE TABLE time_entry_approvals (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    time_entry_id INTEGER NOT NULL REFERENCES time_entries(id),
    status TEXT NOT NULL DEFAULT 'pending',
    requested_by INTEGER NOT NULL REFERENCES users(id),
    approved_by INTEGER REFERENCES users(id),
    requested_at TEXT NOT NULL, -- instant
    approved_at TEXT, -- instant
    rejected_at TEXT, -- instant
    request_comment TEXT,
    approval_comment TEXT,
    rejection_reason TEXT,
    parent_approval_id INTEGER REFERENCES time_entry_approvals(id),
    approval_level INTEGER NOT NULL DEFAULT 1,
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL -- instant
) STRICT;
CREATE INDEX ix_time_entry_approvals_approved_by ON time_entry_approvals (approved_by);
CREATE INDEX ix_time_entry_approvals_requested_by ON time_entry_approvals (requested_by);
CREATE INDEX ix_time_entry_approvals_status ON time_entry_approvals (status);
CREATE INDEX ix_time_entry_approvals_time_entry_id ON time_entry_approvals (time_entry_id);
