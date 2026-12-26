CREATE TABLE integration_object_links (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    provider TEXT NOT NULL,
    entity_type TEXT NOT NULL,
    entity_id INTEGER NOT NULL,
    external_id TEXT NOT NULL,
    external_href TEXT,
    extra TEXT, -- json
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL, -- instant
    UNIQUE (provider, entity_type, entity_id)
) STRICT;
CREATE INDEX ix_integration_object_links_entity ON integration_object_links (entity_type, entity_id);
CREATE INDEX ix_integration_object_links_external ON integration_object_links (provider, external_id);
