CREATE TABLE custom_field_definitions (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    field_key TEXT NOT NULL UNIQUE,
    entity_type TEXT NOT NULL DEFAULT 'client',
    label TEXT NOT NULL,
    description TEXT,
    is_mandatory INTEGER NOT NULL DEFAULT 0 CHECK (is_mandatory IN (0,1)), -- bool
    is_active INTEGER NOT NULL DEFAULT 1 CHECK (is_active IN (0,1)), -- bool
    "order" INTEGER NOT NULL DEFAULT 0,
    created_by INTEGER NOT NULL REFERENCES users(id),
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL -- instant
) STRICT;
CREATE INDEX ix_custom_field_definitions_entity_type ON custom_field_definitions (entity_type);
CREATE UNIQUE INDEX ix_custom_field_definitions_field_key ON custom_field_definitions (field_key);
CREATE INDEX ix_custom_field_definitions_is_active ON custom_field_definitions (is_active);

CREATE TABLE link_templates (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL,
    description TEXT,
    url_template TEXT NOT NULL,
    icon TEXT,
    field_key TEXT NOT NULL,
    is_active INTEGER NOT NULL DEFAULT 1 CHECK (is_active IN (0,1)), -- bool
    "order" INTEGER NOT NULL DEFAULT 0,
    created_by INTEGER NOT NULL REFERENCES users(id),
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL -- instant
) STRICT;
CREATE INDEX ix_link_templates_is_active ON link_templates (is_active);

CREATE TABLE comments (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    content TEXT NOT NULL,
    project_id INTEGER REFERENCES projects(id),
    task_id INTEGER REFERENCES tasks(id),
    quote_id INTEGER REFERENCES quotes(id) ON DELETE CASCADE,
    user_id INTEGER REFERENCES users(id),
    client_contact_id INTEGER REFERENCES contacts(id),
    is_internal INTEGER NOT NULL DEFAULT 1 CHECK (is_internal IN (0,1)), -- bool
    is_client_comment INTEGER NOT NULL DEFAULT 0 CHECK (is_client_comment IN (0,1)), -- bool
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL, -- instant
    parent_id INTEGER REFERENCES comments(id)
) STRICT;
CREATE INDEX ix_comments_client_contact_id ON comments (client_contact_id);
CREATE INDEX ix_comments_parent_id ON comments (parent_id);
CREATE INDEX ix_comments_project_id ON comments (project_id);
CREATE INDEX ix_comments_quote_id ON comments (quote_id);
CREATE INDEX ix_comments_task_id ON comments (task_id);
CREATE INDEX ix_comments_user_id ON comments (user_id);

CREATE TABLE comment_attachments (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    comment_id INTEGER NOT NULL REFERENCES comments(id) ON DELETE CASCADE,
    filename TEXT NOT NULL,
    original_filename TEXT NOT NULL,
    file_path TEXT NOT NULL,
    file_size INTEGER NOT NULL,
    mime_type TEXT,
    uploaded_by INTEGER NOT NULL REFERENCES users(id),
    uploaded_at TEXT NOT NULL -- instant
) STRICT;
CREATE INDEX ix_comment_attachments_comment_id ON comment_attachments (comment_id);
CREATE INDEX ix_comment_attachments_uploaded_by ON comment_attachments (uploaded_by);
