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
