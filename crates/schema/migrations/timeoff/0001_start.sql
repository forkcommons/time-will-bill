CREATE TABLE leave_types (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL,
    code TEXT NOT NULL UNIQUE,
    is_paid INTEGER NOT NULL DEFAULT 1 CHECK (is_paid IN (0,1)), -- bool
    annual_allowance_hours INTEGER, -- dec4
    accrual_hours_per_month INTEGER, -- dec4
    enabled INTEGER NOT NULL DEFAULT 1 CHECK (enabled IN (0,1)), -- bool
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL -- instant
) STRICT;
CREATE UNIQUE INDEX ix_leave_types_code ON leave_types (code);

CREATE TABLE time_off_requests (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id INTEGER NOT NULL REFERENCES users(id),
    leave_type_id INTEGER NOT NULL REFERENCES leave_types(id),
    start_date TEXT NOT NULL, -- date
    end_date TEXT NOT NULL, -- date
    start_half_day INTEGER NOT NULL DEFAULT 0 CHECK (start_half_day IN (0,1)), -- bool
    end_half_day INTEGER NOT NULL DEFAULT 0 CHECK (end_half_day IN (0,1)), -- bool
    requested_hours INTEGER, -- dec4
    status TEXT NOT NULL DEFAULT 'draft',
    requested_comment TEXT,
    review_comment TEXT,
    submitted_at TEXT, -- instant
    reviewed_at TEXT, -- instant
    reviewed_by INTEGER REFERENCES users(id),
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL -- instant
) STRICT;
CREATE INDEX ix_time_off_requests_end_date ON time_off_requests (end_date);
CREATE INDEX ix_time_off_requests_leave_type_id ON time_off_requests (leave_type_id);
CREATE INDEX ix_time_off_requests_reviewed_by ON time_off_requests (reviewed_by);
CREATE INDEX ix_time_off_requests_start_date ON time_off_requests (start_date);
CREATE INDEX ix_time_off_requests_status ON time_off_requests (status);
CREATE INDEX ix_time_off_requests_user_id ON time_off_requests (user_id);
CREATE INDEX ix_time_off_user_status_dates ON time_off_requests (user_id, status, start_date, end_date);
