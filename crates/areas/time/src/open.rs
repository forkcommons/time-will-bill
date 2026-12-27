//! The one query for open (not billed) hours: billable, finished, not marked paid, on no bill,
//! not on a fixed fee project. Bills and the salesman reports call this instead of copying the
//! SQL. The old program had the same rule in `invoice_time_service.py` and
//! `unpaid_hours_service.py`.

use twb_core::rusqlite::{Row, params};
use twb_core::{Date, Dec4, Instant, Reader, Result};

/// One open entry with the names and client fields a report or a bill needs.
#[derive(Debug, Clone)]
pub struct OpenEntry {
    pub id: i64,
    pub user_id: i64,
    pub person: String,
    pub username: String,
    pub project_id: Option<i64>,
    pub project: Option<String>,
    pub project_client_id: Option<i64>,
    pub project_client_name: Option<String>,
    pub task_id: Option<i64>,
    pub task: Option<String>,
    /// `coalesce(project client, entry client)`.
    pub client_id: Option<i64>,
    pub entry_client_name: Option<String>,
    pub date: Date,
    pub start_time: Instant,
    pub notes: Option<String>,
    pub duration_seconds: i64,
    pub saved_rate: Option<Dec4>,
    /// Custom fields of the client the entry belongs to.
    pub client_custom_fields: Option<String>,
}

/// Limits of an open-hours query. `None` means "no limit".
#[derive(Debug, Clone, Default)]
pub struct OpenFilter {
    /// Projects to include. An empty list matches no project.
    pub project_ids: Option<Vec<i64>>,
    /// Also include hours logged on this client without a project.
    pub client_entries: Option<i64>,
    pub from: Option<Date>,
    pub to: Option<Date>,
    pub user_id: Option<i64>,
}

fn read(row: &Row) -> twb_core::rusqlite::Result<OpenEntry> {
    Ok(OpenEntry {
        id: row.get(0)?,
        user_id: row.get(1)?,
        person: row.get(2)?,
        project_id: row.get(3)?,
        project: row.get(4)?,
        project_client_id: row.get(5)?,
        project_client_name: row.get(6)?,
        task_id: row.get(7)?,
        task: row.get(8)?,
        client_id: row.get(9)?,
        entry_client_name: row.get(10)?,
        date: row.get(11)?,
        start_time: row.get(12)?,
        notes: row.get(13)?,
        duration_seconds: row.get(14)?,
        saved_rate: row.get(15)?,
        client_custom_fields: row.get(16)?,
        username: row.get(17)?,
    })
}

/// The open hours that match `filter`, oldest first.
pub fn open_entries(r: &Reader, filter: &OpenFilter) -> Result<Vec<OpenEntry>> {
    let projects = match &filter.project_ids {
        Some(ids) => Some(twb_core::serde_json::to_string(ids)?),
        None => None,
    };
    let mut q = r.prepare(
        "SELECT t.id, t.user_id, coalesce(nullif(trim(u.full_name), ''), u.username),
                t.project_id, p.name, p.client_id, pc.name, t.task_id, k.name,
                coalesce(t.client_id, p.client_id), ec.name,
                t.work_date, t.start_time, t.notes, coalesce(t.duration_seconds, 0), t.billable_rate,
                cc.custom_fields, u.username
         FROM time_entries t
         JOIN users u ON u.id = t.user_id
         LEFT JOIN projects p ON p.id = t.project_id
         LEFT JOIN clients pc ON pc.id = p.client_id
         LEFT JOIN clients ec ON ec.id = t.client_id
         LEFT JOIN clients cc ON cc.id = coalesce(p.client_id, t.client_id)
         LEFT JOIN tasks k ON k.id = t.task_id
         WHERE t.billable = 1 AND t.end_time IS NOT NULL AND coalesce(t.paid, 0) = 0
           AND NOT EXISTS (SELECT 1 FROM invoice_time_links l
                           WHERE l.time_entry_id = t.id AND l.released_at IS NULL)
           AND NOT EXISTS (SELECT 1 FROM projects f WHERE f.id = t.project_id AND f.is_fixed_fee = 1)
           AND (?1 IS NULL OR t.project_id IN (SELECT value FROM json_each(?1))
                OR (?2 IS NOT NULL AND t.project_id IS NULL AND t.client_id = ?2))
           AND (?3 IS NULL OR t.work_date >= ?3)
           AND (?4 IS NULL OR t.work_date <= ?4)
           AND (?5 IS NULL OR t.user_id = ?5)
         ORDER BY t.start_time, t.id",
    )?;
    let rows = q.query_map(
        params![
            projects,
            filter.client_entries,
            filter.from,
            filter.to,
            filter.user_id
        ],
        read,
    )?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}
