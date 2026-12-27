-- Foreign keys to `tasks` take the action the old delete did by hand (tasks area, line 24:
-- no other area writes these tables). Table rebuild because SQLite keeps the action in the table.
CREATE TABLE calendar_events__fknew (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    user_id INTEGER NOT NULL REFERENCES users(id),
    title TEXT NOT NULL,
    description TEXT,
    start_time TEXT NOT NULL, -- instant
    end_time TEXT NOT NULL, -- instant
    all_day INTEGER NOT NULL DEFAULT 0 CHECK (all_day IN (0,1)), -- bool
    location TEXT,
    event_type TEXT NOT NULL DEFAULT 'event',
    project_id INTEGER REFERENCES projects(id),
    task_id INTEGER REFERENCES tasks(id) ON DELETE SET NULL,
    client_id INTEGER REFERENCES clients(id),
    is_recurring INTEGER NOT NULL DEFAULT 0 CHECK (is_recurring IN (0,1)), -- bool
    recurrence_rule TEXT,
    recurrence_end_date TEXT, -- instant
    parent_event_id INTEGER REFERENCES calendar_events(id),
    reminder_minutes INTEGER,
    color TEXT,
    is_private INTEGER NOT NULL DEFAULT 0 CHECK (is_private IN (0,1)), -- bool
    created_at TEXT NOT NULL, -- instant
    updated_at TEXT NOT NULL -- instant
) STRICT;
INSERT INTO calendar_events__fknew SELECT * FROM calendar_events;
DROP TABLE calendar_events;
ALTER TABLE calendar_events__fknew RENAME TO calendar_events;
CREATE INDEX IF NOT EXISTS ix_calendar_events_client_id ON calendar_events (client_id);
CREATE INDEX IF NOT EXISTS ix_calendar_events_end_time ON calendar_events (end_time);
CREATE INDEX IF NOT EXISTS ix_calendar_events_event_type ON calendar_events (event_type);
CREATE INDEX IF NOT EXISTS ix_calendar_events_parent_event_id ON calendar_events (parent_event_id);
CREATE INDEX IF NOT EXISTS ix_calendar_events_project_id ON calendar_events (project_id);
CREATE INDEX IF NOT EXISTS ix_calendar_events_start_time ON calendar_events (start_time);
CREATE INDEX IF NOT EXISTS ix_calendar_events_task_id ON calendar_events (task_id);
CREATE INDEX IF NOT EXISTS ix_calendar_events_user_id ON calendar_events (user_id);
