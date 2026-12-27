-- A session belongs to a person (kind 'user') or to a client of the client portal (kind 'client').
-- A client session has no users row: the client id is the identity.
CREATE TABLE core_sessions_new (
    token_hash TEXT PRIMARY KEY,
    user_id INTEGER REFERENCES users(id) ON DELETE CASCADE,
    client_id INTEGER REFERENCES clients(id) ON DELETE CASCADE,
    kind TEXT NOT NULL DEFAULT 'user' CHECK (kind IN ('user', 'client')),
    password_mark TEXT NOT NULL,
    created_at TEXT NOT NULL, -- instant
    last_seen_at TEXT NOT NULL, -- instant
    expires_at TEXT NOT NULL, -- instant
    remember INTEGER NOT NULL DEFAULT 0 CHECK (remember IN (0,1)), -- bool
    ip_address TEXT,
    user_agent TEXT
) STRICT;

-- Sessions that an earlier build made for a hidden portal user become client sessions.
INSERT INTO core_sessions_new (
    token_hash, user_id, client_id, kind, password_mark, created_at, last_seen_at,
    expires_at, remember, ip_address, user_agent
)
SELECT s.token_hash,
       CASE WHEN u.role = 'client_portal' AND u.client_portal_enabled = 1
                 AND u.username LIKE 'portal-client-%'
            THEN NULL ELSE s.user_id END,
       CASE WHEN u.role = 'client_portal' AND u.client_portal_enabled = 1
                 AND u.username LIKE 'portal-client-%'
            THEN u.client_id ELSE NULL END,
       CASE WHEN u.role = 'client_portal' AND u.client_portal_enabled = 1
                 AND u.username LIKE 'portal-client-%'
            THEN 'client' ELSE 'user' END,
       s.password_mark, s.created_at, s.last_seen_at, s.expires_at, s.remember,
       s.ip_address, s.user_agent
FROM core_sessions s LEFT JOIN users u ON u.id = s.user_id;

DROP TABLE core_sessions;
ALTER TABLE core_sessions_new RENAME TO core_sessions;
CREATE INDEX ix_core_sessions_user_id ON core_sessions (user_id);
CREATE INDEX ix_core_sessions_client_id ON core_sessions (client_id);
