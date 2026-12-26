CREATE TABLE workday_sessions (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id INTEGER NOT NULL REFERENCES users(id),
    start_time TEXT NOT NULL, -- instant
    end_time TEXT, -- instant
    duration_seconds INTEGER,
    notes TEXT,
    auto_closed INTEGER NOT NULL DEFAULT 0 CHECK (auto_closed IN (0,1)), -- bool
    auto_close_confirmed_at TEXT, -- instant
    source TEXT NOT NULL DEFAULT 'manual',
    latitude REAL, -- real
    longitude REAL, -- real
    accuracy_m REAL, -- real
    geofence_id INTEGER REFERENCES geofences(id),
    geofence_status TEXT,
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL -- instant
) STRICT;
CREATE INDEX ix_workday_sessions_end_time ON workday_sessions (end_time);
CREATE INDEX ix_workday_sessions_start_time ON workday_sessions (start_time);
CREATE INDEX ix_workday_sessions_user_id ON workday_sessions (user_id);
