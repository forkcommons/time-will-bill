CREATE TABLE harvest_import_map (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    account_id TEXT NOT NULL,
    kind TEXT NOT NULL,
    harvest_id TEXT NOT NULL,
    local_id INTEGER,
    data TEXT, -- json
    created_at TEXT NOT NULL, -- instant
    UNIQUE (account_id, kind, harvest_id)
) STRICT;
CREATE INDEX ix_harvest_import_map_kind_local_id ON harvest_import_map (kind, local_id);
