CREATE TABLE IF NOT EXISTS user_clients (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    client_id INTEGER NOT NULL REFERENCES clients(id) ON DELETE CASCADE,
    created_at TEXT NOT NULL, -- instant
    UNIQUE (user_id, client_id)
) STRICT;
CREATE INDEX IF NOT EXISTS ix_user_clients_client_id ON user_clients (client_id);
CREATE INDEX IF NOT EXISTS ix_user_clients_user_id ON user_clients (user_id);
