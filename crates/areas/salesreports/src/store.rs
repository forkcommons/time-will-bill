//! Reading and writing `salesman_email_mappings`, and the unpaid hours grouped by salesman, as
//! the old `app/models/salesman_email_mapping.py` and `app/services/unpaid_hours_service.py`.

use std::collections::BTreeSet;

use serde::Serialize;
use ts_rs::TS;
use twb_core::rusqlite::{OptionalExtension, Row, params};
use twb_core::{Change, Date, Dec4, Error, Instant, Reader, Result, Tx};

use crate::rules;

// ==================== Mappings ====================

#[derive(Debug, Clone, Serialize, TS)]
pub struct Mapping {
    pub id: i64,
    pub salesman_initial: String,
    pub email_address: Option<String>,
    pub email_pattern: Option<String>,
    pub domain: Option<String>,
    pub is_active: bool,
    pub notes: Option<String>,
    pub resolved_email: Option<String>,
    pub created_at: Instant,
    pub updated_at: Instant,
}

const MAPPING_COLUMNS: &str = "id, salesman_initial, email_address, email_pattern, domain, is_active, notes, created_at, updated_at";

fn mapping_from_row(x: &Row) -> twb_core::rusqlite::Result<Mapping> {
    let initial: String = x.get(1)?;
    let email_address: Option<String> = x.get(2)?;
    let email_pattern: Option<String> = x.get(3)?;
    let domain: Option<String> = x.get(4)?;
    let resolved_email = rules::resolve_email(
        &initial,
        email_address.as_deref(),
        email_pattern.as_deref(),
        domain.as_deref(),
    );
    Ok(Mapping {
        id: x.get(0)?,
        salesman_initial: initial,
        email_address,
        email_pattern,
        domain,
        is_active: x.get(5)?,
        notes: x.get(6)?,
        resolved_email,
        created_at: x.get(7)?,
        updated_at: x.get(8)?,
    })
}

pub fn list(r: &Reader) -> Result<Vec<Mapping>> {
    let mut q = r.prepare(&format!(
        "SELECT {MAPPING_COLUMNS} FROM salesman_email_mappings ORDER BY salesman_initial"
    ))?;
    let rows = q.query_map([], mapping_from_row)?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

pub fn find(r: &Reader, id: i64) -> Result<Option<Mapping>> {
    Ok(r.query_row(
        &format!("SELECT {MAPPING_COLUMNS} FROM salesman_email_mappings WHERE id = ?1"),
        [id],
        mapping_from_row,
    )
    .optional()?)
}

pub fn get(r: &Reader, id: i64) -> Result<Mapping> {
    find(r, id)?.ok_or_else(|| Error::not_found("Mapping not found"))
}

fn clean(text: Option<&str>) -> Option<String> {
    text.map(str::trim)
        .filter(|t| !t.is_empty())
        .map(str::to_owned)
}

/// The mapping of an initial, active or not (the old preview took it as it was).
pub fn find_by_initial(r: &Reader, initial: &str) -> Result<Option<Mapping>> {
    Ok(r.query_row(
        &format!("SELECT {MAPPING_COLUMNS} FROM salesman_email_mappings WHERE salesman_initial = ?1 LIMIT 1"),
        [initial],
        mapping_from_row,
    )
    .optional()?)
}

/// The email address for a salesman initial, from an active mapping only.
pub fn email_for_initial(r: &Reader, initial: &str) -> Result<Option<String>> {
    let initial = rules::normalize_initial(initial);
    if initial.is_empty() {
        return Ok(None);
    }
    let found: Option<Mapping> = r
        .query_row(
            &format!(
                "SELECT {MAPPING_COLUMNS} FROM salesman_email_mappings WHERE salesman_initial = ?1 AND is_active = 1 LIMIT 1"
            ),
            [&initial],
            mapping_from_row,
        )
        .optional()?;
    Ok(found.and_then(|m| m.resolved_email))
}

/// All active mappings, by initial (the old `get_all_active`).
pub fn all_active(r: &Reader) -> Result<Vec<Mapping>> {
    let mut q = r.prepare(&format!(
        "SELECT {MAPPING_COLUMNS} FROM salesman_email_mappings WHERE is_active = 1 ORDER BY salesman_initial"
    ))?;
    let rows = q.query_map([], mapping_from_row)?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

pub struct NewMapping {
    pub salesman_initial: String,
    pub email_address: Option<String>,
    pub email_pattern: Option<String>,
    pub domain: Option<String>,
    pub notes: Option<String>,
    pub is_active: Option<bool>,
}

pub fn create(tx: &Tx, new: NewMapping) -> Result<Mapping> {
    let initial = rules::normalize_initial(&new.salesman_initial);
    if initial.is_empty() {
        return Err(Error::field(
            "salesman_initial",
            "Salesman initial is required",
        ));
    }
    let exists: Option<i64> = tx
        .query_row(
            "SELECT id FROM salesman_email_mappings WHERE salesman_initial = ?1",
            [&initial],
            |x| x.get(0),
        )
        .optional()?;
    if exists.is_some() {
        return Err(Error::field(
            "salesman_initial",
            "Mapping for this initial already exists",
        ));
    }
    let now = tx.now();
    tx.execute(
        "INSERT INTO salesman_email_mappings (salesman_initial, email_address, email_pattern, domain, is_active, notes, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7)",
        params![
            initial,
            clean(new.email_address.as_deref()),
            clean(new.email_pattern.as_deref()),
            clean(new.domain.as_deref()),
            new.is_active.unwrap_or(true),
            clean(new.notes.as_deref()),
            now,
        ],
    )?;
    let mapping = get(tx, tx.last_insert_rowid())?;
    tx.log(
        Change::created(
            "salesman_email_mapping",
            mapping.id,
            &mapping.salesman_initial,
        )
        .after(&mapping),
    )?;
    Ok(mapping)
}

#[derive(Default)]
pub struct MappingEdit {
    pub salesman_initial: Option<String>,
    pub email_address: Option<Option<String>>,
    pub email_pattern: Option<Option<String>>,
    pub domain: Option<Option<String>>,
    pub notes: Option<Option<String>>,
    pub is_active: Option<bool>,
}

pub fn update(tx: &Tx, id: i64, edit: MappingEdit) -> Result<Mapping> {
    let old = get(tx, id)?;
    let initial = match edit.salesman_initial {
        Some(value) => {
            let normalized = rules::normalize_initial(&value);
            if normalized.is_empty() {
                return Err(Error::field(
                    "salesman_initial",
                    "Salesman initial is required",
                ));
            }
            if normalized != old.salesman_initial {
                let taken: Option<i64> = tx
                    .query_row(
                        "SELECT id FROM salesman_email_mappings WHERE salesman_initial = ?1 AND id <> ?2",
                        params![&normalized, id],
                        |x| x.get(0),
                    )
                    .optional()?;
                if taken.is_some() {
                    return Err(Error::field(
                        "salesman_initial",
                        "Mapping for this initial already exists",
                    ));
                }
            }
            normalized
        }
        None => old.salesman_initial.clone(),
    };
    let email_address = match edit.email_address {
        Some(v) => clean(v.as_deref()),
        None => old.email_address.clone(),
    };
    let email_pattern = match edit.email_pattern {
        Some(v) => clean(v.as_deref()),
        None => old.email_pattern.clone(),
    };
    let domain = match edit.domain {
        Some(v) => clean(v.as_deref()),
        None => old.domain.clone(),
    };
    let notes = match edit.notes {
        Some(v) => clean(v.as_deref()),
        None => old.notes.clone(),
    };
    let is_active = edit.is_active.unwrap_or(old.is_active);
    tx.execute(
        "UPDATE salesman_email_mappings SET salesman_initial = ?1, email_address = ?2, email_pattern = ?3,
             domain = ?4, is_active = ?5, notes = ?6, updated_at = ?7 WHERE id = ?8",
        params![
            initial,
            email_address,
            email_pattern,
            domain,
            is_active,
            notes,
            tx.now(),
            id
        ],
    )?;
    let mapping = get(tx, id)?;
    tx.log(
        Change::updated("salesman_email_mapping", id, &mapping.salesman_initial)
            .before(&old)
            .after(&mapping),
    )?;
    Ok(mapping)
}

pub fn delete(tx: &Tx, id: i64) -> Result<()> {
    let old = get(tx, id)?;
    tx.execute("DELETE FROM salesman_email_mappings WHERE id = ?1", [id])?;
    tx.log(Change::deleted("salesman_email_mapping", id, &old.salesman_initial).before(&old))
}

// ==================== Unpaid hours ====================

#[derive(Debug, Clone, Serialize, TS)]
pub struct UnpaidEntry {
    pub id: i64,
    pub date: String,
    pub project: String,
    pub client: String,
    pub user: String,
    pub duration: Dec4,
    pub notes: String,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct SalesmanSummary {
    pub total_hours: Dec4,
    pub total_entries: i64,
    pub clients: Vec<String>,
    pub projects: Vec<String>,
    pub entries: Vec<UnpaidEntry>,
}

/// One unpaid (unbilled) entry with the client it belongs to.
struct RawEntry {
    entry: UnpaidEntry,
    project_id: Option<i64>,
    project_name: Option<String>,
    project_client_name: Option<String>,
    entry_client_name: Option<String>,
    custom_fields: Option<String>,
}

/// The old `UnpaidHoursService.get_unpaid_time_entries`: billable, finished entries that no
/// invoice bills and that are not marked paid, on projects that are not fixed fee.
fn unpaid_entries(r: &Reader, start: Option<Date>, end: Option<Date>) -> Result<Vec<RawEntry>> {
    let mut q = r.prepare(
        "SELECT t.id, t.work_date, t.duration_seconds, t.notes,
                p.id, p.name, pc.name, ec.name, u.username, cc.custom_fields
         FROM time_entries t
         LEFT JOIN projects p ON p.id = t.project_id
         LEFT JOIN clients pc ON pc.id = p.client_id
         LEFT JOIN clients ec ON ec.id = t.client_id
         LEFT JOIN users u ON u.id = t.user_id
         LEFT JOIN clients cc ON cc.id = coalesce(p.client_id, t.client_id)
         WHERE t.billable = 1 AND t.end_time IS NOT NULL AND t.paid = 0
           AND NOT EXISTS (SELECT 1 FROM invoice_time_links l
                           WHERE l.time_entry_id = t.id AND l.released_at IS NULL)
           AND (t.project_id IS NULL OR coalesce(p.is_fixed_fee, 0) = 0)
           AND (?1 IS NULL OR t.work_date >= ?1)
           AND (?2 IS NULL OR t.work_date <= ?2)
         ORDER BY t.id",
    )?;
    let rows = q.query_map(params![start, end], |x| {
        let work_date: Date = x.get(1)?;
        let seconds: Option<i64> = x.get(2)?;
        let notes: Option<String> = x.get(3)?;
        let project_id: Option<i64> = x.get(4)?;
        let project_name: Option<String> = x.get(5)?;
        let project_client_name: Option<String> = x.get(6)?;
        let entry_client_name: Option<String> = x.get(7)?;
        let username: Option<String> = x.get(8)?;
        let custom_fields: Option<String> = x.get(9)?;
        let client = project_client_name
            .clone()
            .or_else(|| entry_client_name.clone())
            .unwrap_or_else(|| "Unknown".to_owned());
        Ok(RawEntry {
            entry: UnpaidEntry {
                id: x.get(0)?,
                date: work_date.to_string(),
                project: project_name.clone().unwrap_or_default(),
                client,
                user: username.unwrap_or_default(),
                duration: Dec4::hours_from_seconds(seconds.unwrap_or(0))
                    .and_then(|h| h.round_to(2))
                    .map_err(|e| twb_core::rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?,
                notes: notes.unwrap_or_default(),
            },
            project_id,
            project_name,
            project_client_name,
            entry_client_name,
            custom_fields,
        })
    })?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

fn custom_field_initial(custom_fields: Option<&str>, field_name: &str) -> Option<String> {
    let map: serde_json::Map<String, serde_json::Value> =
        custom_fields.and_then(|text| serde_json::from_str(text).ok())?;
    rules::initial_of(map.get(field_name)?)
}

/// The old `get_unpaid_hours_by_salesman`: the groups by salesman initial, in the order they
/// first appear, and `_UNASSIGNED_` last.
pub fn unpaid_hours_by_salesman(
    r: &Reader,
    start: Option<Date>,
    end: Option<Date>,
    field_name: &str,
) -> Result<Vec<(String, SalesmanSummary)>> {
    let raw = unpaid_entries(r, start, end)?;
    let mut groups: Vec<(String, Vec<RawEntry>)> = Vec::new();
    let mut unassigned: Vec<RawEntry> = Vec::new();
    for item in raw {
        match custom_field_initial(item.custom_fields.as_deref(), field_name) {
            Some(initial) => {
                if let Some((_, list)) = groups.iter_mut().find(|(name, _)| *name == initial) {
                    list.push(item);
                } else {
                    groups.push((initial, vec![item]));
                }
            }
            None => unassigned.push(item),
        }
    }
    if !unassigned.is_empty() {
        groups.push(("_UNASSIGNED_".to_owned(), unassigned));
    }
    let mut out = Vec::with_capacity(groups.len());
    for (initial, list) in groups {
        let total_hours = Dec4::sum(list.iter().map(|e| e.entry.duration))?.round_to(2)?;
        let total_entries = list.len() as i64;
        let mut clients = BTreeSet::new();
        let mut projects = BTreeSet::new();
        for item in &list {
            let listed_client = if item.project_id.is_some() {
                item.project_client_name
                    .clone()
                    .or_else(|| item.entry_client_name.clone())
            } else {
                item.entry_client_name.clone()
            };
            if let Some(name) = listed_client {
                clients.insert(name);
            }
            if let Some(name) = &item.project_name {
                projects.insert(name.clone());
            }
        }
        let entries = list.into_iter().map(|item| item.entry).collect();
        out.push((
            initial,
            SalesmanSummary {
                total_hours,
                total_entries,
                clients: clients.into_iter().collect(),
                projects: projects.into_iter().collect(),
                entries,
            },
        ));
    }
    Ok(out)
}

/// The old `group_by_salesman`: the same entries, only the initials and their lists.
pub fn group_by_salesman(
    r: &Reader,
    start: Option<Date>,
    end: Option<Date>,
    field_name: &str,
) -> Result<Vec<(String, Vec<UnpaidEntry>)>> {
    let groups = unpaid_hours_by_salesman(r, start, end, field_name)?;
    Ok(groups
        .into_iter()
        .map(|(initial, summary)| (initial, summary.entries))
        .collect())
}
