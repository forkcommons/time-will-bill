-- Plan line 6: a task can say "billable" or "not billable", and new hours follow it.
ALTER TABLE tasks ADD COLUMN billable INTEGER NOT NULL DEFAULT 1 CHECK (billable IN (0,1)); -- bool

-- Idempotency keys for POST /api/v1/time-entries (per person and action).
CREATE TABLE time_idempotency_keys (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    scope TEXT NOT NULL,
    key_hash TEXT NOT NULL,
    response_status INTEGER NOT NULL,
    response_body TEXT NOT NULL,
    created_at TEXT NOT NULL, -- instant
    UNIQUE (user_id, scope, key_hash)
) STRICT;
CREATE INDEX ix_time_idempotency_keys_user_id ON time_idempotency_keys (user_id);
