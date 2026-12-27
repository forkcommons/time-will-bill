CREATE TABLE IF NOT EXISTS user_favorite_projects (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    project_id INTEGER NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
    created_at TEXT NOT NULL, -- instant
    UNIQUE (user_id, project_id)
) STRICT;
CREATE INDEX IF NOT EXISTS ix_user_favorite_projects_project_id ON user_favorite_projects (project_id);
CREATE INDEX IF NOT EXISTS ix_user_favorite_projects_user_id ON user_favorite_projects (user_id);
