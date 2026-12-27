CREATE TABLE IF NOT EXISTS oauth_applications (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    client_id TEXT NOT NULL UNIQUE,
    client_secret_hash TEXT,
    name TEXT NOT NULL,
    description TEXT,
    owner_user_id INTEGER NOT NULL REFERENCES users(id),
    redirect_uris TEXT NOT NULL, -- json
    allowed_scopes TEXT NOT NULL DEFAULT '',
    grant_types TEXT NOT NULL, -- json
    is_confidential INTEGER NOT NULL DEFAULT 1 CHECK (is_confidential IN (0,1)), -- bool
    is_active INTEGER NOT NULL DEFAULT 1 CHECK (is_active IN (0,1)), -- bool
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL -- instant
) STRICT;
CREATE UNIQUE INDEX IF NOT EXISTS ix_oauth_applications_client_id ON oauth_applications (client_id);
CREATE INDEX IF NOT EXISTS ix_oauth_applications_owner_user_id ON oauth_applications (owner_user_id);

CREATE TABLE IF NOT EXISTS oauth_access_tokens (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    token_hash TEXT NOT NULL UNIQUE,
    token_prefix TEXT NOT NULL,
    application_id INTEGER NOT NULL REFERENCES oauth_applications(id),
    user_id INTEGER NOT NULL REFERENCES users(id),
    scopes TEXT NOT NULL DEFAULT '',
    expires_at TEXT NOT NULL, -- instant
    revoked_at TEXT, -- instant
    refresh_token_hash TEXT UNIQUE,
    refresh_expires_at TEXT, -- instant
    created_at TEXT NOT NULL, -- instant
    last_used_at TEXT, -- instant
    usage_count INTEGER NOT NULL DEFAULT 0
) STRICT;
CREATE INDEX IF NOT EXISTS ix_oauth_access_tokens_application_id ON oauth_access_tokens (application_id);
CREATE UNIQUE INDEX IF NOT EXISTS ix_oauth_access_tokens_refresh_token_hash ON oauth_access_tokens (refresh_token_hash);
CREATE UNIQUE INDEX IF NOT EXISTS ix_oauth_access_tokens_token_hash ON oauth_access_tokens (token_hash);
CREATE INDEX IF NOT EXISTS ix_oauth_access_tokens_user_id ON oauth_access_tokens (user_id);
