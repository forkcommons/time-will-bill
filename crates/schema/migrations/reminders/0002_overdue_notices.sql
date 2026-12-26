-- One row per bill that has had its overdue notice: the creator and the admins get one mail,
-- the client portal gets one notice, even when the earlier clock job already marked the bill overdue.
CREATE TABLE overdue_invoice_notices (
    invoice_id INTEGER PRIMARY KEY REFERENCES invoices(id) ON DELETE CASCADE,
    notified_at TEXT NOT NULL -- instant
) STRICT;
