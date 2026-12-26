ALTER TABLE leave_types ADD COLUMN carryover_max_hours INTEGER; -- dec4
ALTER TABLE leave_types ADD COLUMN carryover_expiry TEXT; -- "MM-DD" or NULL: last day carried-over hours may be used
