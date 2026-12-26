//! Approval of a bill before it goes out (old `invoice_approval_service.py`). Module
//! `invoice_approvals`. While the latest request of a bill is pending or rejected, `status::set`
//! and the e-mail door refuse to send it.

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use twb_core::rusqlite::{OptionalExtension, Row, params};
use twb_core::{Change, Error, Instant, Reader, Result, Tx, User};

use crate::status::{self, StatusChange};
use crate::store::{self, Invoice};

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct Stage {
    pub stage_number: usize,
    pub approver_id: i64,
    pub status: String,
    pub comments: Option<String>,
    pub approved_at: Option<String>,
    pub rejected_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct Approval {
    pub id: i64,
    pub invoice_id: i64,
    pub invoice_number: String,
    pub client_name: String,
    pub status: String,
    pub stages: Vec<Stage>,
    pub current_stage: usize,
    pub total_stages: usize,
    pub requested_by: i64,
    pub requested_at: Instant,
    pub approved_by: Option<i64>,
    pub approved_at: Option<Instant>,
    pub rejected_by: Option<i64>,
    pub rejected_at: Option<Instant>,
    pub rejection_reason: Option<String>,
}

impl Approval {
    fn current_approver(&self) -> Option<i64> {
        self.stages.get(self.current_stage).map(|s| s.approver_id)
    }
}

const SELECT: &str =
    "SELECT a.id, a.invoice_id, i.invoice_number, i.client_name, a.status, a.stages,
    a.current_stage, a.total_stages, a.requested_by, a.requested_at, a.approved_by, a.approved_at,
    a.rejected_by, a.rejected_at, a.rejection_reason
  FROM invoice_approvals a JOIN invoices i ON i.id = a.invoice_id";

fn read(x: &Row) -> twb_core::rusqlite::Result<(Approval, String)> {
    Ok((
        Approval {
            id: x.get(0)?,
            invoice_id: x.get(1)?,
            invoice_number: x.get(2)?,
            client_name: x.get(3)?,
            status: x.get(4)?,
            stages: Vec::new(),
            current_stage: usize::try_from(x.get::<_, i64>(6)?).unwrap_or(0),
            total_stages: usize::try_from(x.get::<_, i64>(7)?).unwrap_or(0),
            requested_by: x.get(8)?,
            requested_at: x.get(9)?,
            approved_by: x.get(10)?,
            approved_at: x.get(11)?,
            rejected_by: x.get(12)?,
            rejected_at: x.get(13)?,
            rejection_reason: x.get(14)?,
        },
        x.get(5)?,
    ))
}

fn finish((mut a, stages): (Approval, String)) -> Result<Approval> {
    a.stages = twb_core::serde_json::from_str(&stages)?;
    Ok(a)
}

fn find(r: &Reader, id: i64) -> Result<Approval> {
    let row = r
        .query_row(&format!("{SELECT} WHERE a.id = ?1"), [id], read)
        .optional()?
        .ok_or_else(|| Error::not_found("Approval not found."))?;
    finish(row)
}

fn takes_part(r: &Reader, user: &User, a: &Approval) -> Result<bool> {
    Ok(user.is_admin
        || a.requested_by == user.id
        || a.stages.iter().any(|s| s.approver_id == user.id)
        || store::may_see(user, &store::get(r, a.invoice_id)?))
}

/// One approval, for a person who has a part in it.
pub fn get(r: &Reader, user: &User, id: i64) -> Result<Approval> {
    let a = find(r, id)?;
    if !takes_part(r, user, &a)? {
        return Err(Error::not_found("Approval not found."));
    }
    Ok(a)
}

/// The newest request of a bill.
pub fn of_invoice(r: &Reader, invoice: i64) -> Result<Option<Approval>> {
    r.query_row(
        &format!("{SELECT} WHERE a.invoice_id = ?1 ORDER BY a.id DESC LIMIT 1"),
        [invoice],
        read,
    )
    .optional()?
    .map(finish)
    .transpose()
}

/// The requests that wait for this person.
pub fn pending_for(r: &Reader, user: &User) -> Result<Vec<Approval>> {
    let mut q = r.prepare(&format!(
        "{SELECT} WHERE a.status = 'pending' ORDER BY a.id"
    ))?;
    let rows: Vec<(Approval, String)> = q
        .query_map([], read)?
        .collect::<twb_core::rusqlite::Result<_>>()?;
    let mut out = Vec::new();
    for row in rows {
        let a = finish(row)?;
        if a.current_approver() == Some(user.id) {
            out.push(a);
        }
    }
    Ok(out)
}

pub fn request(tx: &Tx, user: &User, invoice: i64, approvers: &[i64]) -> Result<Approval> {
    let inv = store::get(tx, invoice)?;
    store::require_draft(&inv)?;
    if approvers.is_empty() || approvers.len() > 20 {
        return Err(Error::field(
            "approvers",
            "Please select at least one approver.",
        ));
    }
    for id in approvers {
        let active: bool = tx.query_row(
            "SELECT EXISTS (SELECT 1 FROM users WHERE id = ?1 AND is_active = 1)",
            [id],
            |x| x.get(0),
        )?;
        if !active {
            return Err(Error::field("approvers", "Choose an active person."));
        }
    }
    if of_invoice(tx, invoice)?.is_some_and(|a| a.status == "pending") {
        return Err(Error::conflict(
            "An approval request is already pending for this invoice.",
        ));
    }
    let stages: Vec<Stage> = approvers
        .iter()
        .enumerate()
        .map(|(i, id)| Stage {
            stage_number: i + 1,
            approver_id: *id,
            status: "pending".into(),
            comments: None,
            approved_at: None,
            rejected_at: None,
        })
        .collect();
    let now = tx.now();
    tx.execute(
        "INSERT INTO invoice_approvals (invoice_id, status, stages, current_stage, total_stages,
           requested_by, requested_at, created_at, updated_at)
         VALUES (?1, 'pending', ?2, 0, ?3, ?4, ?5, ?5, ?5)",
        params![
            invoice,
            twb_core::serde_json::to_string(&stages)?,
            i64::try_from(stages.len()).unwrap_or(1),
            user.id,
            now
        ],
    )?;
    let a = find(tx, tx.last_insert_rowid())?;
    tx.log(Change::created("invoice_approval", a.id, &inv.invoice_number).after(&a))?;
    store::announce(tx, "invoice.approval_requested", &inv)?;
    Ok(a)
}

/// The request, when it waits for this person.
fn for_decision(tx: &Tx, user: &User, id: i64) -> Result<(Approval, Invoice)> {
    let a = get(tx, user, id)?;
    if a.status != "pending" {
        return Err(Error::conflict(format!(
            "Approval is not pending (current status: {}).",
            a.status
        )));
    }
    if a.current_approver() != Some(user.id) {
        return Err(Error::forbidden().with("reason", "not_the_approver"));
    }
    let inv = store::get(tx, a.invoice_id)?;
    Ok((a, inv))
}

fn save(tx: &Tx, a: &Approval) -> Result<()> {
    tx.execute(
        "UPDATE invoice_approvals SET status = ?1, stages = ?2, current_stage = ?3, approved_by = ?4,
           approved_at = ?5, rejected_by = ?6, rejected_at = ?7, rejection_reason = ?8, updated_at = ?9
         WHERE id = ?10",
        params![
            a.status,
            twb_core::serde_json::to_string(&a.stages)?,
            i64::try_from(a.current_stage).unwrap_or(0),
            a.approved_by,
            a.approved_at,
            a.rejected_by,
            a.rejected_at,
            a.rejection_reason,
            tx.now(),
            a.id
        ],
    )?;
    Ok(())
}

/// Approves the current stage; after the last one a draft is sent.
pub fn approve(tx: &Tx, user: &User, id: i64, comments: Option<String>) -> Result<Approval> {
    let (mut a, inv) = for_decision(tx, user, id)?;
    let now = tx.now();
    let at = a.current_stage;
    let stage = &mut a.stages[at];
    stage.status = "approved".into();
    stage.comments = comments;
    stage.approved_at = Some(now.to_string());
    let last = at + 1 >= a.stages.len();
    if last {
        a.status = "approved".into();
        a.approved_by = Some(user.id);
        a.approved_at = Some(now);
    } else {
        a.current_stage += 1;
    }
    save(tx, &a)?;
    tx.log(Change::updated("invoice_approval", id, &inv.invoice_number).after(&a))?;
    if last {
        store::announce(tx, "invoice.approved", &inv)?;
        if inv.is_draft() {
            status::set(
                tx,
                inv.id,
                &StatusChange {
                    new_status: "sent".into(),
                    ..Default::default()
                },
            )?;
        }
    }
    find(tx, id)
}

pub fn reject(tx: &Tx, user: &User, id: i64, reason: &str) -> Result<Approval> {
    let (mut a, inv) = for_decision(tx, user, id)?;
    let reason = reason.trim();
    if reason.is_empty() {
        return Err(Error::field("reason", "Enter a reason."));
    }
    let now = tx.now();
    let at = a.current_stage;
    let stage = &mut a.stages[at];
    stage.status = "rejected".into();
    stage.comments = Some(reason.into());
    stage.rejected_at = Some(now.to_string());
    a.status = "rejected".into();
    a.rejected_by = Some(user.id);
    a.rejected_at = Some(now);
    a.rejection_reason = Some(reason.into());
    save(tx, &a)?;
    tx.log(Change::updated("invoice_approval", id, &inv.invoice_number).after(&a))?;
    store::announce(tx, "invoice.rejected", &inv)?;
    find(tx, id)
}
