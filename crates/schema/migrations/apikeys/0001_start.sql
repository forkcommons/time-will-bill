CREATE TABLE api_tokens (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL,
    description TEXT,
    token_hash TEXT NOT NULL UNIQUE,
    token_prefix TEXT NOT NULL,
    user_id INTEGER NOT NULL REFERENCES users(id),
    client_id INTEGER REFERENCES clients(id),
    scopes TEXT DEFAULT '',
    created_at TEXT NOT NULL, -- instant
    expires_at TEXT, -- instant
    last_used_at TEXT, -- instant
    is_active INTEGER NOT NULL DEFAULT 1 CHECK (is_active IN (0,1)), -- bool
    ip_whitelist TEXT,
    usage_count INTEGER NOT NULL DEFAULT 0
) STRICT;
CREATE INDEX ix_api_tokens_client_id ON api_tokens (client_id);
CREATE UNIQUE INDEX ix_api_tokens_token_hash ON api_tokens (token_hash);

CREATE TABLE api_idempotency_keys (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    api_token_id INTEGER NOT NULL REFERENCES api_tokens(id) ON DELETE CASCADE,
    scope TEXT NOT NULL,
    key_hash TEXT NOT NULL,
    response_status INTEGER NOT NULL,
    response_body TEXT NOT NULL,
    created_at TEXT NOT NULL, -- instant
    UNIQUE (api_token_id, scope, key_hash)
) STRICT;
CREATE INDEX ix_api_idempotency_keys_api_token_id ON api_idempotency_keys (api_token_id);
CREATE INDEX ix_api_idempotency_keys_created_at ON api_idempotency_keys (created_at);
