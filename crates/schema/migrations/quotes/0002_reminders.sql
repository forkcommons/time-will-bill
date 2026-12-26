CREATE TABLE quote_reminders (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    quote_id INTEGER NOT NULL REFERENCES quotes(id) ON DELETE CASCADE,
    user_id INTEGER NOT NULL REFERENCES users(id),
    kind TEXT NOT NULL,
    reminder_day TEXT NOT NULL, -- date
    created_at TEXT NOT NULL -- instant
) STRICT;
CREATE UNIQUE INDEX ix_quote_reminders_unique ON quote_reminders (quote_id, user_id, kind, reminder_day);
