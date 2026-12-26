CREATE TABLE per_diem_rates (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    country TEXT NOT NULL,
    city TEXT,
    full_day_rate INTEGER NOT NULL, -- dec4
    half_day_rate INTEGER NOT NULL, -- dec4
    breakfast_rate INTEGER, -- dec4
    lunch_rate INTEGER, -- dec4
    dinner_rate INTEGER, -- dec4
    incidental_rate INTEGER, -- dec4
    currency_code TEXT NOT NULL DEFAULT 'EUR',
    effective_from TEXT NOT NULL, -- date
    effective_to TEXT, -- date
    is_active INTEGER NOT NULL DEFAULT 1 CHECK (is_active IN (0,1)), -- bool
    notes TEXT,
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL -- instant
) STRICT;
CREATE INDEX ix_per_diem_rates_city ON per_diem_rates (city);
CREATE INDEX ix_per_diem_rates_country ON per_diem_rates (country);
CREATE INDEX ix_per_diem_rates_country_city ON per_diem_rates (country, city);
CREATE INDEX ix_per_diem_rates_effective ON per_diem_rates (effective_from, effective_to);
CREATE INDEX ix_per_diem_rates_effective_from ON per_diem_rates (effective_from);
CREATE INDEX ix_per_diem_rates_effective_to ON per_diem_rates (effective_to);

CREATE TABLE mileage (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id INTEGER NOT NULL REFERENCES users(id),
    project_id INTEGER REFERENCES projects(id),
    client_id INTEGER REFERENCES clients(id),
    expense_id INTEGER REFERENCES expenses(id),
    trip_date TEXT NOT NULL, -- date
    purpose TEXT NOT NULL,
    description TEXT,
    start_location TEXT NOT NULL,
    end_location TEXT NOT NULL,
    start_odometer INTEGER, -- dec4
    end_odometer INTEGER, -- dec4
    distance_km INTEGER NOT NULL, -- dec4
    distance_miles INTEGER, -- dec4
    rate_per_km INTEGER NOT NULL, -- dec4
    rate_per_mile INTEGER, -- dec4
    currency_code TEXT NOT NULL DEFAULT 'EUR',
    vehicle_type TEXT,
    vehicle_description TEXT,
    license_plate TEXT,
    calculated_amount INTEGER NOT NULL, -- dec4
    is_round_trip INTEGER NOT NULL DEFAULT 0 CHECK (is_round_trip IN (0,1)), -- bool
    status TEXT NOT NULL DEFAULT 'pending',
    approved_by INTEGER REFERENCES users(id),
    approved_at TEXT, -- instant
    rejection_reason TEXT,
    reimbursed INTEGER NOT NULL DEFAULT 0 CHECK (reimbursed IN (0,1)), -- bool
    reimbursed_at TEXT, -- instant
    notes TEXT,
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL -- instant
) STRICT;
CREATE INDEX ix_mileage_approved_by ON mileage (approved_by);
CREATE INDEX ix_mileage_client_id ON mileage (client_id);
CREATE INDEX ix_mileage_expense_id ON mileage (expense_id);
CREATE INDEX ix_mileage_project_id ON mileage (project_id);
CREATE INDEX ix_mileage_status_date ON mileage (status, trip_date);
CREATE INDEX ix_mileage_trip_date ON mileage (trip_date);
CREATE INDEX ix_mileage_user_date ON mileage (user_id, trip_date);
CREATE INDEX ix_mileage_user_id ON mileage (user_id);

CREATE TABLE mileage_tracks (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    expense_id INTEGER REFERENCES expenses(id),
    user_id INTEGER NOT NULL REFERENCES users(id),
    start_location TEXT,
    end_location TEXT,
    start_latitude REAL, -- real
    start_longitude REAL, -- real
    end_latitude REAL, -- real
    end_longitude REAL, -- real
    distance_km INTEGER, -- dec4
    distance_miles INTEGER, -- dec4
    track_points TEXT, -- json
    started_at TEXT NOT NULL, -- instant
    ended_at TEXT, -- instant
    duration_seconds INTEGER,
    method TEXT NOT NULL DEFAULT 'gps',
    notes TEXT,
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL -- instant
) STRICT;
CREATE INDEX ix_mileage_tracks_expense_id ON mileage_tracks (expense_id);
CREATE INDEX ix_mileage_tracks_user_id ON mileage_tracks (user_id);
CREATE INDEX ix_mileage_tracks_user_started ON mileage_tracks (user_id, started_at);

CREATE TABLE per_diems (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id INTEGER NOT NULL REFERENCES users(id),
    project_id INTEGER REFERENCES projects(id),
    client_id INTEGER REFERENCES clients(id),
    expense_id INTEGER REFERENCES expenses(id),
    per_diem_rate_id INTEGER REFERENCES per_diem_rates(id),
    trip_purpose TEXT NOT NULL,
    description TEXT,
    start_date TEXT NOT NULL, -- date
    end_date TEXT NOT NULL, -- date
    departure_time TEXT, -- time
    return_time TEXT, -- time
    country TEXT NOT NULL,
    city TEXT,
    full_days INTEGER NOT NULL DEFAULT 0,
    half_days INTEGER NOT NULL DEFAULT 0,
    breakfast_provided INTEGER NOT NULL DEFAULT 0,
    lunch_provided INTEGER NOT NULL DEFAULT 0,
    dinner_provided INTEGER NOT NULL DEFAULT 0,
    full_day_rate INTEGER NOT NULL, -- dec4
    half_day_rate INTEGER NOT NULL, -- dec4
    breakfast_deduction INTEGER, -- dec4
    lunch_deduction INTEGER, -- dec4
    dinner_deduction INTEGER, -- dec4
    calculated_amount INTEGER NOT NULL, -- dec4
    currency_code TEXT NOT NULL DEFAULT 'EUR',
    status TEXT NOT NULL DEFAULT 'pending',
    approved_by INTEGER REFERENCES users(id),
    approved_at TEXT, -- instant
    rejection_reason TEXT,
    reimbursed INTEGER NOT NULL DEFAULT 0 CHECK (reimbursed IN (0,1)), -- bool
    reimbursed_at TEXT, -- instant
    notes TEXT,
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL -- instant
) STRICT;
CREATE INDEX ix_per_diems_approved_by ON per_diems (approved_by);
CREATE INDEX ix_per_diems_client_id ON per_diems (client_id);
CREATE INDEX ix_per_diems_end_date ON per_diems (end_date);
CREATE INDEX ix_per_diems_expense_id ON per_diems (expense_id);
CREATE INDEX ix_per_diems_per_diem_rate_id ON per_diems (per_diem_rate_id);
CREATE INDEX ix_per_diems_project_id ON per_diems (project_id);
CREATE INDEX ix_per_diems_start_date ON per_diems (start_date);
CREATE INDEX ix_per_diems_status_date ON per_diems (status, start_date);
CREATE INDEX ix_per_diems_user_date ON per_diems (user_id, start_date);
CREATE INDEX ix_per_diems_user_id ON per_diems (user_id);
