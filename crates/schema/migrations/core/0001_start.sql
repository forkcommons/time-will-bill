-- Tables that the program itself needs; the old program kept these in Flask, Redis or its scheduler.
CREATE TABLE core_settings (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL
) STRICT;

CREATE TABLE core_person_settings (
    user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    key TEXT NOT NULL,
    value TEXT NOT NULL,
    PRIMARY KEY (user_id, key)
) STRICT;

CREATE TABLE core_sessions (
    token_hash TEXT PRIMARY KEY,
    user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    password_mark TEXT NOT NULL,
    created_at TEXT NOT NULL, -- instant
    last_seen_at TEXT NOT NULL, -- instant
    expires_at TEXT NOT NULL, -- instant
    remember INTEGER NOT NULL DEFAULT 0 CHECK (remember IN (0,1)), -- bool
    ip_address TEXT,
    user_agent TEXT
) STRICT;
CREATE INDEX ix_core_sessions_user_id ON core_sessions (user_id);

CREATE TABLE core_login_attempts (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    ip_address TEXT NOT NULL,
    username TEXT NOT NULL,
    created_at TEXT NOT NULL -- instant
) STRICT;
CREATE INDEX ix_core_login_attempts_created_at ON core_login_attempts (created_at);

CREATE TABLE core_events (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL,
    payload TEXT NOT NULL, -- json
    actor_id INTEGER,
    created_at TEXT NOT NULL, -- instant
    attempts INTEGER NOT NULL DEFAULT 0,
    done_at TEXT, -- instant
    last_error TEXT
) STRICT;
CREATE INDEX ix_core_events_done_at ON core_events (done_at);

CREATE TABLE core_mail_queue (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    message TEXT NOT NULL, -- json
    status TEXT NOT NULL DEFAULT 'pending',
    attempts INTEGER NOT NULL DEFAULT 0,
    next_try_at TEXT NOT NULL, -- instant
    last_error TEXT,
    created_at TEXT NOT NULL, -- instant
    sent_at TEXT -- instant
) STRICT;
CREATE INDEX ix_core_mail_queue_status ON core_mail_queue (status, next_try_at);

CREATE TABLE core_job_runs (
    name TEXT PRIMARY KEY,
    last_started_at TEXT, -- instant
    last_finished_at TEXT, -- instant
    ok INTEGER CHECK (ok IN (0,1)), -- bool
    error TEXT
) STRICT;
