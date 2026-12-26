CREATE TABLE oauth_authorization_codes (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    code_hash TEXT NOT NULL UNIQUE,
    application_id INTEGER NOT NULL REFERENCES oauth_applications(id),
    user_id INTEGER NOT NULL REFERENCES users(id),
    redirect_uri TEXT NOT NULL,
    scope TEXT NOT NULL DEFAULT '',
    code_challenge TEXT,
    code_challenge_method TEXT,
    expires_at TEXT NOT NULL, -- instant
    used_at TEXT, -- instant
    created_at TEXT NOT NULL -- instant
) STRICT;
CREATE INDEX ix_oauth_authorization_codes_application_id ON oauth_authorization_codes (application_id);
CREATE UNIQUE INDEX ix_oauth_authorization_codes_code_hash ON oauth_authorization_codes (code_hash);
CREATE INDEX ix_oauth_authorization_codes_user_id ON oauth_authorization_codes (user_id);
