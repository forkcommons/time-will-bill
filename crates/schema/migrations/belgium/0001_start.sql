CREATE TABLE geofences (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL,
    lat REAL NOT NULL, -- real
    lng REAL NOT NULL, -- real
    radius_m REAL NOT NULL DEFAULT 100.0, -- real
    address TEXT,
    project_id INTEGER REFERENCES projects(id),
    is_active INTEGER NOT NULL DEFAULT 1 CHECK (is_active IN (0,1)), -- bool
    policy TEXT NOT NULL DEFAULT 'log',
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL -- instant
) STRICT;
CREATE INDEX ix_geofences_project_id ON geofences (project_id);

CREATE TABLE working_time_violations (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id INTEGER NOT NULL REFERENCES users(id),
    period_type TEXT NOT NULL,
    period_start TEXT NOT NULL, -- date
    period_end TEXT NOT NULL, -- date
    limit_hours INTEGER NOT NULL, -- dec4
    actual_hours INTEGER NOT NULL, -- dec4
    hours_over INTEGER NOT NULL, -- dec4
    status TEXT NOT NULL DEFAULT 'pending',
    justification TEXT,
    justification_submitted_at TEXT, -- instant
    acknowledged_by_user_id INTEGER REFERENCES users(id),
    acknowledged_at TEXT, -- instant
    notified_at TEXT, -- instant
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL, -- instant
    UNIQUE (user_id, period_type, period_start)
) STRICT;
CREATE INDEX ix_working_time_violations_period_start ON working_time_violations (period_start);
CREATE INDEX ix_working_time_violations_user_id ON working_time_violations (user_id);

CREATE TABLE daily_attendance_records (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id INTEGER NOT NULL REFERENCES users(id),
    work_date TEXT NOT NULL, -- date
    status TEXT NOT NULL DEFAULT 'present',
    time_off_request_id INTEGER REFERENCES time_off_requests(id),
    leave_type_id INTEGER REFERENCES leave_types(id),
    total_work_seconds INTEGER NOT NULL DEFAULT 0,
    total_break_seconds INTEGER NOT NULL DEFAULT 0,
    locked_at TEXT, -- instant
    locked_by INTEGER REFERENCES users(id),
    timesheet_period_id INTEGER REFERENCES timesheet_periods(id),
    compliance_notes TEXT,
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL, -- instant
    UNIQUE (user_id, work_date)
) STRICT;
CREATE INDEX ix_daily_attendance_records_leave_type_id ON daily_attendance_records (leave_type_id);
CREATE INDEX ix_daily_attendance_records_locked_by ON daily_attendance_records (locked_by);
CREATE INDEX ix_daily_attendance_records_status ON daily_attendance_records (status);
CREATE INDEX ix_daily_attendance_records_time_off_request_id ON daily_attendance_records (time_off_request_id);
CREATE INDEX ix_daily_attendance_records_timesheet_period_id ON daily_attendance_records (timesheet_period_id);
CREATE INDEX ix_daily_attendance_records_user_id ON daily_attendance_records (user_id);
CREATE INDEX ix_daily_attendance_records_work_date ON daily_attendance_records (work_date);
CREATE INDEX ix_daily_attendance_user_date ON daily_attendance_records (user_id, work_date);

CREATE TABLE attendance_corrections (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    attendance_day_id INTEGER NOT NULL REFERENCES daily_attendance_records(id),
    entity_type TEXT NOT NULL,
    entity_id INTEGER NOT NULL,
    original_values TEXT, -- json
    corrected_values TEXT NOT NULL, -- json
    reason TEXT NOT NULL,
    status TEXT NOT NULL DEFAULT 'pending',
    requested_by INTEGER NOT NULL REFERENCES users(id),
    reviewed_by INTEGER REFERENCES users(id),
    reviewed_at TEXT, -- instant
    review_comment TEXT,
    applied_at TEXT, -- instant
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL -- instant
) STRICT;
CREATE INDEX ix_attendance_corrections_attendance_day_id ON attendance_corrections (attendance_day_id);
CREATE INDEX ix_attendance_corrections_requested_by ON attendance_corrections (requested_by);
CREATE INDEX ix_attendance_corrections_reviewed_by ON attendance_corrections (reviewed_by);
CREATE INDEX ix_attendance_corrections_status ON attendance_corrections (status);

CREATE TABLE attendance_work_periods (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    attendance_day_id INTEGER NOT NULL REFERENCES daily_attendance_records(id),
    user_id INTEGER NOT NULL REFERENCES users(id),
    start_time TEXT NOT NULL, -- instant
    end_time TEXT, -- instant
    duration_seconds INTEGER,
    source TEXT NOT NULL DEFAULT 'manual',
    auto_closed INTEGER NOT NULL DEFAULT 0 CHECK (auto_closed IN (0,1)), -- bool
    notes TEXT,
    workday_session_id INTEGER REFERENCES workday_sessions(id),
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL -- instant
) STRICT;
CREATE INDEX ix_attendance_work_periods_attendance_day_id ON attendance_work_periods (attendance_day_id);
CREATE INDEX ix_attendance_work_periods_end_time ON attendance_work_periods (end_time);
CREATE INDEX ix_attendance_work_periods_start_time ON attendance_work_periods (start_time);
CREATE INDEX ix_attendance_work_periods_user_id ON attendance_work_periods (user_id);
CREATE INDEX ix_attendance_work_periods_workday_session_id ON attendance_work_periods (workday_session_id);

CREATE TABLE attendance_breaks (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    attendance_day_id INTEGER NOT NULL REFERENCES daily_attendance_records(id),
    work_period_id INTEGER REFERENCES attendance_work_periods(id),
    user_id INTEGER NOT NULL REFERENCES users(id),
    start_time TEXT NOT NULL, -- instant
    end_time TEXT, -- instant
    duration_seconds INTEGER,
    break_type TEXT NOT NULL DEFAULT 'rest',
    is_auto_break INTEGER NOT NULL DEFAULT 0 CHECK (is_auto_break IN (0,1)), -- bool
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL -- instant
) STRICT;
CREATE INDEX ix_attendance_breaks_attendance_day_id ON attendance_breaks (attendance_day_id);
CREATE INDEX ix_attendance_breaks_end_time ON attendance_breaks (end_time);
CREATE INDEX ix_attendance_breaks_start_time ON attendance_breaks (start_time);
CREATE INDEX ix_attendance_breaks_user_id ON attendance_breaks (user_id);
CREATE INDEX ix_attendance_breaks_work_period_id ON attendance_breaks (work_period_id);
