-- Recovery codes for the second step of sign-in (one use each).
CREATE TABLE user_recovery_codes (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    code_hash TEXT NOT NULL,
    used_at TEXT, -- instant
    created_at TEXT NOT NULL -- instant
) STRICT;
CREATE INDEX ix_user_recovery_codes_user_id ON user_recovery_codes (user_id);
