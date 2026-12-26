CREATE TABLE kanban_board_templates (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL UNIQUE,
    description TEXT,
    columns TEXT NOT NULL, -- json
    created_by INTEGER REFERENCES users(id),
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL -- instant
) STRICT;
CREATE INDEX ix_kanban_board_templates_created_by ON kanban_board_templates (created_by);

CREATE TABLE kanban_columns (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    project_id INTEGER REFERENCES projects(id) ON DELETE CASCADE,
    "key" TEXT NOT NULL,
    label TEXT NOT NULL,
    icon TEXT DEFAULT 'fas fa-circle',
    color TEXT DEFAULT 'secondary',
    position INTEGER NOT NULL DEFAULT 0,
    is_active INTEGER NOT NULL DEFAULT 1 CHECK (is_active IN (0,1)), -- bool
    is_system INTEGER NOT NULL DEFAULT 0 CHECK (is_system IN (0,1)), -- bool
    is_complete_state INTEGER NOT NULL DEFAULT 0 CHECK (is_complete_state IN (0,1)), -- bool
    wip_limit INTEGER,
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL, -- instant
    UNIQUE ("key", project_id)
) STRICT;
CREATE INDEX ix_kanban_columns_key ON kanban_columns ("key");
CREATE INDEX ix_kanban_columns_position ON kanban_columns (position);
CREATE INDEX ix_kanban_columns_project_id ON kanban_columns (project_id);
