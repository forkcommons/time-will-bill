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
