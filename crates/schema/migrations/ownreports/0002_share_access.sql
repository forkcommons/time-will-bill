-- A password check on a shared report link opens it for one browser for a while
-- (the old program kept this flag in the Flask session).
CREATE TABLE shared_report_access (
    access_hash TEXT PRIMARY KEY,
    link_id INTEGER NOT NULL REFERENCES shared_report_links(id) ON DELETE CASCADE,
    created_at TEXT NOT NULL, -- instant
    expires_at TEXT NOT NULL -- instant
) STRICT;
CREATE INDEX ix_shared_report_access_link_id ON shared_report_access (link_id);
CREATE INDEX ix_shared_report_access_expires_at ON shared_report_access (expires_at);
