CREATE TABLE badges (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL UNIQUE,
    description TEXT,
    icon TEXT,
    badge_type TEXT NOT NULL,
    criteria TEXT NOT NULL, -- json
    points INTEGER NOT NULL DEFAULT 0,
    rarity TEXT NOT NULL DEFAULT 'common',
    is_active INTEGER NOT NULL DEFAULT 1 CHECK (is_active IN (0,1)), -- bool
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL -- instant
) STRICT;

CREATE TABLE user_badges (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id INTEGER NOT NULL REFERENCES users(id),
    badge_id INTEGER NOT NULL REFERENCES badges(id),
    earned_at TEXT NOT NULL, -- instant
    progress INTEGER NOT NULL DEFAULT 100,
    achievement_metadata TEXT, -- json
    UNIQUE (user_id, badge_id)
) STRICT;
CREATE INDEX ix_user_badges_badge_id ON user_badges (badge_id);
CREATE INDEX ix_user_badges_user_earned ON user_badges (user_id, earned_at);
CREATE INDEX ix_user_badges_user_id ON user_badges (user_id);

CREATE TABLE focus_sessions (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id INTEGER NOT NULL REFERENCES users(id),
    project_id INTEGER REFERENCES projects(id),
    task_id INTEGER REFERENCES tasks(id),
    time_entry_id INTEGER REFERENCES time_entries(id),
    started_at TEXT NOT NULL, -- instant
    ended_at TEXT, -- instant
    pomodoro_length INTEGER NOT NULL DEFAULT 25,
    short_break_length INTEGER NOT NULL DEFAULT 5,
    long_break_length INTEGER NOT NULL DEFAULT 15,
    long_break_interval INTEGER NOT NULL DEFAULT 4,
    cycles_completed INTEGER NOT NULL DEFAULT 0,
    interruptions INTEGER NOT NULL DEFAULT 0,
    notes TEXT,
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL -- instant
) STRICT;
CREATE INDEX ix_focus_sessions_project_id ON focus_sessions (project_id);
CREATE INDEX ix_focus_sessions_task_id ON focus_sessions (task_id);
CREATE INDEX ix_focus_sessions_time_entry_id ON focus_sessions (time_entry_id);
CREATE INDEX ix_focus_sessions_user_id ON focus_sessions (user_id);
