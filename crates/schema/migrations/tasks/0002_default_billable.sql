-- Line 6 of the agreed plan: a task says whether time on it is billable by default.
-- 'yes' = billable, 'no' = not billable, 'project' = as the project says.
ALTER TABLE tasks ADD COLUMN default_billable TEXT NOT NULL DEFAULT 'project'
    CHECK (default_billable IN ('yes', 'no', 'project'));
