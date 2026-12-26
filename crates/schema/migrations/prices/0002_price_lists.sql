-- A price per person for all projects (plan line 28).
CREATE TABLE person_rates (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    hourly_rate INTEGER NOT NULL CHECK (hourly_rate >= 0), -- dec4
    effective_from TEXT, -- date
    effective_to TEXT, -- date
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL -- instant
) STRICT;
CREATE INDEX ix_person_rates_user_id ON person_rates (user_id);

-- A price list per client, with dates (plan line 41). No user_id = everybody.
CREATE TABLE client_rates (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    client_id INTEGER NOT NULL REFERENCES clients(id) ON DELETE CASCADE,
    user_id INTEGER REFERENCES users(id) ON DELETE CASCADE,
    hourly_rate INTEGER NOT NULL CHECK (hourly_rate >= 0), -- dec4
    effective_from TEXT, -- date
    effective_to TEXT, -- date
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL -- instant
) STRICT;
CREATE INDEX ix_client_rates_client_id ON client_rates (client_id);

-- The currency of a client or of a project (plan line 47).
CREATE TABLE price_currencies (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    client_id INTEGER UNIQUE REFERENCES clients(id) ON DELETE CASCADE,
    project_id INTEGER UNIQUE REFERENCES projects(id) ON DELETE CASCADE,
    currency_code TEXT NOT NULL,
    CHECK ((client_id IS NULL) <> (project_id IS NULL))
) STRICT;
