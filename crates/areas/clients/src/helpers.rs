//! Small helpers that the old program kept beside the client model and that other areas call.
//! Tables of other areas (invoices, projects, client_entities, client_time_approvals, client_notifications,
//! link_templates, custom_field_definitions) are read with SQL because those areas are not built yet.

use std::collections::BTreeMap;

use serde::Serialize;
use ts_rs::TS;
use twb_core::rusqlite::{OptionalExtension, params};
use twb_core::serde_json::{Value, json};
use twb_core::{Date, Instant, Reader, Result, Tx, User};

use crate::rules::{self, ClientStatus};
use crate::store::{self, Client};

// ==================== Client lock ====================

/// The old `get_locked_client_id`: 0 or nothing means no lock.
pub fn locked_client_id(r: &Reader) -> Result<Option<i64>> {
    let id: i64 = r.setting("locked_client_id")?;
    Ok((id > 0).then_some(id))
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct LockedClient {
    pub id: i64,
    pub name: String,
    pub status: ClientStatus,
    pub billable: bool,
}

/// The old `get_locked_client`: the client of the lock, when it exists and is active.
pub fn get_locked_client(r: &Reader) -> Result<Option<LockedClient>> {
    let Some(id) = locked_client_id(r)? else {
        return Ok(None);
    };
    let found = r
        .query_row(
            "SELECT id, name, status, billable FROM clients WHERE id = ?1",
            [id],
            |x| {
                Ok(LockedClient {
                    id: x.get(0)?,
                    name: x.get(1)?,
                    status: x.get(2)?,
                    billable: x.get(3)?,
                })
            },
        )
        .optional()?;
    Ok(found.filter(|c| c.status == ClientStatus::Active))
}

/// The old `enforce_locked_client_id`: the lock wins over what was sent.
pub fn enforce_locked_client_id(r: &Reader, submitted: Option<i64>) -> Result<Option<i64>> {
    Ok(locked_client_id(r)?.or(submitted))
}

// ==================== Billable ====================

#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedBillable {
    pub billable: bool,
    pub project_id: Option<i64>,
    pub client_id: Option<i64>,
}

/// The old `resolve_billable_for_ids`.
pub fn resolve_billable_for_ids(
    r: &Reader,
    project_id: Option<i64>,
    client_id: Option<i64>,
    requested: Option<bool>,
) -> Result<ResolvedBillable> {
    let project: Option<(i64, Option<i64>, Option<bool>)> = match project_id {
        Some(pid) => r
            .query_row(
                "SELECT id, client_id, billable FROM projects WHERE id = ?1",
                [pid],
                |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?)),
            )
            .optional()?,
        None => None,
    };
    let resolved_client = client_id.or_else(|| project.as_ref().and_then(|p| p.1));
    let client_billable: Option<bool> = match resolved_client {
        Some(cid) => r
            .query_row("SELECT billable FROM clients WHERE id = ?1", [cid], |x| {
                x.get(0)
            })
            .optional()?,
        None => None,
    };
    let project_billable = project.as_ref().and_then(|p| p.2);
    Ok(ResolvedBillable {
        billable: rules::resolve_default_billable(client_billable, project_billable, requested),
        project_id: project.as_ref().map(|p| p.0),
        client_id: resolved_client,
    })
}

// ==================== Scope ====================

pub fn get_allowed_client_ids(r: &Reader, user: &User) -> Result<Option<Vec<i64>>> {
    user.client_ids(r)
}

pub fn user_can_access_client(r: &Reader, user: &User, client_id: i64) -> Result<bool> {
    Ok(user.scope(r)?.allows_client(client_id))
}

pub fn search_clients(r: &Reader, user: &User, query: &str) -> Result<Vec<Client>> {
    let scope = user.scope(r)?;
    let like = format!(
        "%{}%",
        query
            .trim()
            .replace('\\', "\\\\")
            .replace('%', "\\%")
            .replace('_', "\\_")
    );
    let sql = format!(
        "SELECT {} FROM clients c WHERE {} AND (c.name LIKE ?1 ESCAPE '\\' OR c.email LIKE ?1 ESCAPE '\\'
             OR c.description LIKE ?1 ESCAPE '\\' OR c.contact_person LIKE ?1 ESCAPE '\\'
             OR coalesce(c.custom_fields, '') LIKE ?1 ESCAPE '\\') ORDER BY c.name",
        store::CLIENT_SELECT_C,
        scope.clients("c.id")
    );
    let mut q = r.prepare(&sql)?;
    let rows = q.query_map([like], store::stored_from_row_c)?;
    let mut out = Vec::new();
    for row in rows {
        let stored = row?;
        out.push(store::build_client(r, &stored, user)?);
    }
    Ok(out)
}

// ==================== Invoicing helpers ====================

const DEFAULT_DUE_DAYS: i64 = 30;

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
pub struct ClientDefaults {
    pub terms: String,
    pub days: Option<i64>,
    pub client: String,
}

/// The old `client_defaults`: terms and due days from the newest invoices of each client.
pub fn client_defaults(r: &Reader, client_ids: &[i64]) -> Result<BTreeMap<i64, ClientDefaults>> {
    let mut out = BTreeMap::new();
    if client_ids.is_empty() {
        return Ok(out);
    }
    let list = client_ids
        .iter()
        .map(i64::to_string)
        .collect::<Vec<_>>()
        .join(",");
    let mut q = r.prepare(&format!(
        "SELECT client_id, terms, issue_date, due_date, client_name, status FROM invoices
         WHERE client_id IN ({list}) ORDER BY issue_date DESC, id DESC"
    ))?;
    type Row = (i64, Option<String>, Date, Date, String, String);
    let rows = q.query_map([], |x| {
        Ok((
            x.get::<_, i64>(0)?,
            x.get::<_, Option<String>>(1)?,
            x.get::<_, Date>(2)?,
            x.get::<_, Date>(3)?,
            x.get::<_, String>(4)?,
            x.get::<_, String>(5)?,
        ))
    })?;
    let mut grouped: BTreeMap<i64, Vec<Row>> = BTreeMap::new();
    for row in rows {
        let row = row?;
        grouped.entry(row.0).or_default().push(row);
    }
    for (client_id, rows) in grouped {
        let kept: Vec<&Row> = rows.iter().filter(|r| r.5 != "cancelled").collect();
        let days = kept
            .iter()
            .filter_map(|r| {
                let d = r.3.days_since(r.2);
                (d > 0).then_some(d)
            })
            .next();
        let terms = kept
            .first()
            .and_then(|r| r.1.as_deref())
            .unwrap_or("")
            .trim()
            .to_owned();
        let name: Option<String> = r
            .query_row("SELECT name FROM clients WHERE id = ?1", [client_id], |x| {
                x.get(0)
            })
            .optional()?;
        out.insert(
            client_id,
            ClientDefaults {
                terms,
                days,
                client: name.unwrap_or_else(|| rows[0].4.clone()),
            },
        );
    }
    Ok(out)
}

pub fn due_days_for(r: &Reader, client_id: i64) -> Result<i64> {
    Ok(client_defaults(r, &[client_id])?
        .get(&client_id)
        .and_then(|d| d.days)
        .unwrap_or(DEFAULT_DUE_DAYS))
}

/// The old `client_projects`: the client's active projects, and others with unbilled hours or fees.
pub fn client_projects(r: &Reader, client_id: i64) -> Result<Vec<store::ClientProject>> {
    let mut q = r.prepare(
        "SELECT p.id, p.name, p.status, p.code FROM projects p
         WHERE p.client_id = ?1 AND (
             p.status = 'active'
             OR EXISTS (SELECT 1 FROM time_entries t WHERE t.project_id = p.id AND t.end_time IS NOT NULL
                        AND (t.invoice_number IS NULL OR t.invoice_number = ''))
             OR EXISTS (SELECT 1 FROM project_fees f WHERE f.project_id = p.id AND f.invoice_id IS NULL)
         ) ORDER BY p.name",
    )?;
    let rows = q.query_map([client_id], |x| {
        let name: String = x.get(1)?;
        let code: Option<String> = x.get(3)?;
        let display = match &code {
            Some(c) if !c.is_empty() => c.clone(),
            _ => name
                .chars()
                .filter(|c| !c.is_whitespace())
                .take(4)
                .collect::<String>()
                .to_uppercase(),
        };
        Ok(store::ClientProject {
            id: x.get(0)?,
            name,
            status: x.get(2)?,
            code,
            code_display: display,
        })
    })?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

// ==================== Entities ====================

#[derive(Debug, Clone, Serialize, TS)]
pub struct EntityRef {
    pub id: i64,
    pub short_name: String,
    pub legal_name: String,
    pub status: String,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct ClientEntityRef {
    pub id: i64,
    pub client_id: i64,
    pub legal_name: String,
    pub registration_number: Option<String>,
    pub vat_number: Option<String>,
    pub country: Option<String>,
    pub address: Option<String>,
    pub email: Option<String>,
    pub status: String,
}

pub fn client_entity_by_id(r: &Reader, id: i64) -> Result<Option<ClientEntityRef>> {
    Ok(r.query_row(
        "SELECT id, client_id, legal_name, registration_number, vat_number, country, address, email, status
         FROM client_entities WHERE id = ?1",
        [id],
        |x| {
            Ok(ClientEntityRef {
                id: x.get(0)?,
                client_id: x.get(1)?,
                legal_name: x.get(2)?,
                registration_number: x.get(3)?,
                vat_number: x.get(4)?,
                country: x.get(5)?,
                address: x.get(6)?,
                email: x.get(7)?,
                status: x.get(8)?,
            })
        },
    )
    .optional()?)
}

pub fn client_entity_is_active(status: &str) -> bool {
    status == "active"
}

pub fn client_entity_is_used(r: &Reader, id: i64) -> Result<bool> {
    let found: Option<i64> = r
        .query_row(
            "SELECT id FROM invoices WHERE client_entity_id = ?1 LIMIT 1",
            [id],
            |x| x.get(0),
        )
        .optional()?;
    Ok(found.is_some())
}

/// The old `buyer_snapshot`: the "Bill to" details copied into an invoice.
pub fn client_entity_buyer_snapshot(r: &Reader, id: i64) -> Result<Option<Value>> {
    let Some(e) = client_entity_by_id(r, id)? else {
        return Ok(None);
    };
    Ok(Some(json!({
        "client_entity_id": e.id,
        "legal_name": e.legal_name,
        "registration_number": e.registration_number.unwrap_or_default(),
        "vat_number": e.vat_number.unwrap_or_default(),
        "country": e.country.unwrap_or_default(),
        "address": e.address.unwrap_or_default(),
        "email": e.email.unwrap_or_default(),
    })))
}

/// The old `default_entity_ids_by_client`: the entity of each client's newest invoice that has one.
pub fn default_entity_ids_by_client(r: &Reader) -> Result<BTreeMap<i64, i64>> {
    let mut q = r.prepare(
        "SELECT client_id, billing_entity_id FROM invoices
         WHERE client_id IS NOT NULL AND billing_entity_id IS NOT NULL
         ORDER BY issue_date ASC, id ASC",
    )?;
    let rows = q.query_map([], |x| Ok((x.get::<_, i64>(0)?, x.get::<_, i64>(1)?)))?;
    let mut out = BTreeMap::new();
    for row in rows {
        let (client, entity) = row?;
        out.insert(client, entity);
    }
    Ok(out)
}

pub fn default_entity_for_client(r: &Reader, client_id: i64) -> Result<Option<EntityRef>> {
    let Some(id) = default_entity_ids_by_client(r)?.get(&client_id).copied() else {
        return Ok(None);
    };
    let entity = r
        .query_row(
            "SELECT id, short_name, legal_name, status FROM billing_entities WHERE id = ?1",
            [id],
            |x| {
                Ok(EntityRef {
                    id: x.get(0)?,
                    short_name: x.get(1)?,
                    legal_name: x.get(2)?,
                    status: x.get(3)?,
                })
            },
        )
        .optional()?;
    Ok(entity.filter(|e| client_entity_is_active(&e.status)))
}

// ==================== Client time approvals ====================

#[derive(Debug, Clone, Serialize, TS)]
pub struct ApprovalRef {
    pub id: i64,
    pub time_entry_id: i64,
    pub project_id: i64,
    pub client_id: i64,
    pub status: String,
    pub requested_by: i64,
    pub approved_by: Option<i64>,
    pub requested_at: Instant,
    pub approved_at: Option<Instant>,
    pub rejected_at: Option<Instant>,
    pub request_comment: Option<String>,
    pub approval_comment: Option<String>,
    pub rejection_reason: Option<String>,
}

const APPROVAL_COLS: &str =
    "id, time_entry_id, project_id, client_id, status, requested_by, approved_by,
    requested_at, approved_at, rejected_at, request_comment, approval_comment, rejection_reason";

fn approval_from_row(x: &twb_core::rusqlite::Row) -> twb_core::rusqlite::Result<ApprovalRef> {
    Ok(ApprovalRef {
        id: x.get(0)?,
        time_entry_id: x.get(1)?,
        project_id: x.get(2)?,
        client_id: x.get(3)?,
        status: x.get(4)?,
        requested_by: x.get(5)?,
        approved_by: x.get(6)?,
        requested_at: x.get(7)?,
        approved_at: x.get(8)?,
        rejected_at: x.get(9)?,
        request_comment: x.get(10)?,
        approval_comment: x.get(11)?,
        rejection_reason: x.get(12)?,
    })
}

pub fn approvals_of_client(r: &Reader, client_id: i64) -> Result<Vec<ApprovalRef>> {
    let mut q = r.prepare(&format!(
        "SELECT {APPROVAL_COLS} FROM client_time_approvals WHERE client_id = ?1 ORDER BY id"
    ))?;
    let rows = q.query_map([client_id], approval_from_row)?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

/// The old `get_pending_approvals_for_client`: the pending requests of a client.
pub fn pending_approvals_for_client(r: &Reader, client_id: i64) -> Result<Vec<ApprovalRef>> {
    let mut q = r.prepare(&format!(
        "SELECT {APPROVAL_COLS} FROM client_time_approvals WHERE client_id = ?1 AND status = 'pending'
         ORDER BY requested_at, id"
    ))?;
    let rows = q.query_map([client_id], approval_from_row)?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

fn approval_by_id(r: &Reader, id: i64) -> Result<ApprovalRef> {
    r.query_row(
        &format!("SELECT {APPROVAL_COLS} FROM client_time_approvals WHERE id = ?1"),
        [id],
        approval_from_row,
    )
    .optional()?
    .ok_or_else(|| twb_core::Error::not_found("Approval not found"))
}

/// The old `ClientTimeApproval.approve`.
pub fn approve_approval(
    tx: &Tx,
    id: i64,
    contact_id: i64,
    comment: Option<&str>,
) -> Result<ApprovalRef> {
    tx.execute(
        "UPDATE client_time_approvals SET status = 'approved', approved_by = ?1, approved_at = ?2,
             approval_comment = ?3, updated_at = ?2 WHERE id = ?4",
        params![contact_id, tx.now(), comment, id],
    )?;
    approval_by_id(tx, id)
}

/// The old `ClientTimeApproval.reject`.
pub fn reject_approval(tx: &Tx, id: i64, contact_id: i64, reason: &str) -> Result<ApprovalRef> {
    tx.execute(
        "UPDATE client_time_approvals SET status = 'rejected', approved_by = ?1, rejected_at = ?2,
             rejection_reason = ?3, updated_at = ?2 WHERE id = ?4",
        params![contact_id, tx.now(), reason, id],
    )?;
    approval_by_id(tx, id)
}

/// The old `ClientTimeApproval.cancel`.
pub fn cancel_approval(tx: &Tx, id: i64) -> Result<ApprovalRef> {
    tx.execute(
        "UPDATE client_time_approvals SET status = 'cancelled', updated_at = ?1 WHERE id = ?2",
        params![tx.now(), id],
    )?;
    approval_by_id(tx, id)
}

// ==================== Client notifications ====================

#[derive(Debug, Clone, Serialize, TS)]
pub struct NotificationRef {
    pub id: i64,
    pub client_id: i64,
    #[serde(rename = "type")]
    pub kind: String,
    pub title: String,
    pub message: String,
    pub link_url: Option<String>,
    pub link_text: Option<String>,
    pub is_read: bool,
    pub read_at: Option<Instant>,
    #[ts(type = "unknown")]
    pub metadata: Value,
    pub created_at: Instant,
}

const NOTIFICATION_COLS: &str = "id, client_id, type, title, message, link_url, link_text, is_read, read_at, extra_data, created_at";

fn notification_from_row(
    x: &twb_core::rusqlite::Row,
) -> twb_core::rusqlite::Result<NotificationRef> {
    let extra: Option<String> = x.get(9)?;
    Ok(NotificationRef {
        id: x.get(0)?,
        client_id: x.get(1)?,
        kind: x.get(2)?,
        title: x.get(3)?,
        message: x.get(4)?,
        link_url: x.get(5)?,
        link_text: x.get(6)?,
        is_read: x.get(7)?,
        read_at: x.get(8)?,
        metadata: extra
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or(Value::Null),
        created_at: x.get(10)?,
    })
}

/// The old `ClientNotification.get_unread_count`.
pub fn unread_notifications(r: &Reader, client_id: i64) -> Result<i64> {
    Ok(r.query_row(
        "SELECT count(*) FROM client_notifications WHERE client_id = ?1 AND is_read = 0",
        [client_id],
        |x| x.get(0),
    )?)
}

/// The old `ClientNotification.get_recent_notifications`.
pub fn recent_notifications(
    r: &Reader,
    client_id: i64,
    limit: i64,
) -> Result<Vec<NotificationRef>> {
    let mut q = r.prepare(&format!(
        "SELECT {NOTIFICATION_COLS} FROM client_notifications WHERE client_id = ?1
         ORDER BY created_at DESC, id DESC LIMIT ?2"
    ))?;
    let rows = q.query_map(
        params![client_id, limit.clamp(1, 500)],
        notification_from_row,
    )?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

/// The old `ClientNotification.mark_as_read`.
pub fn mark_notification_read(tx: &Tx, id: i64) -> Result<()> {
    tx.execute(
        "UPDATE client_notifications SET is_read = 1, read_at = ?1 WHERE id = ?2",
        params![tx.now(), id],
    )?;
    Ok(())
}

#[derive(Debug, Clone, Default, Serialize, TS)]
pub struct NotificationPrefs {
    pub email_enabled: bool,
    pub email_invoice_created: bool,
    pub email_invoice_paid: bool,
    pub email_invoice_overdue: bool,
    pub email_project_milestone: bool,
    pub email_budget_alert: bool,
    pub email_time_entry_approval: bool,
    pub email_project_status_change: bool,
    pub email_quote_available: bool,
    pub in_app_enabled: bool,
}

pub fn notification_prefs(r: &Reader, client_id: i64) -> Result<Option<NotificationPrefs>> {
    Ok(r.query_row(
        "SELECT email_enabled, email_invoice_created, email_invoice_paid, email_invoice_overdue,
                email_project_milestone, email_budget_alert, email_time_entry_approval,
                email_project_status_change, email_quote_available, in_app_enabled
         FROM client_notification_preferences WHERE client_id = ?1",
        [client_id],
        |x| {
            Ok(NotificationPrefs {
                email_enabled: x.get(0)?,
                email_invoice_created: x.get(1)?,
                email_invoice_paid: x.get(2)?,
                email_invoice_overdue: x.get(3)?,
                email_project_milestone: x.get(4)?,
                email_budget_alert: x.get(5)?,
                email_time_entry_approval: x.get(6)?,
                email_project_status_change: x.get(7)?,
                email_quote_available: x.get(8)?,
                in_app_enabled: x.get(9)?,
            })
        },
    )
    .optional()?)
}

/// The old `ClientNotificationPreferences.should_send_email`.
pub fn prefs_send_email(p: &NotificationPrefs, kind: &str) -> bool {
    rules::should_send_email(p.email_enabled, kind, |k| match k {
        "invoice_created" => p.email_invoice_created,
        "invoice_paid" => p.email_invoice_paid,
        "invoice_overdue" => p.email_invoice_overdue,
        "project_milestone" => p.email_project_milestone,
        "budget_alert" => p.email_budget_alert,
        "time_entry_approval" => p.email_time_entry_approval,
        "project_status_change" => p.email_project_status_change,
        "quote_available" => p.email_quote_available,
        _ => true,
    })
}

// ==================== Links of custom fields ====================

#[derive(Debug, Clone, Serialize, TS)]
pub struct RenderedLink {
    pub id: i64,
    pub name: String,
    pub url: String,
    pub icon: Option<String>,
    pub description: Option<String>,
    pub field_key: String,
}

/// The old `Client.get_rendered_links`: active link templates that match a custom field value.
pub fn rendered_links(r: &Reader, client_id: i64) -> Result<Vec<RenderedLink>> {
    let fields: Option<String> = r
        .query_row(
            "SELECT custom_fields FROM clients WHERE id = ?1",
            [client_id],
            |x| x.get(0),
        )
        .optional()?
        .flatten();
    let Some(fields) = fields else {
        return Ok(Vec::new());
    };
    let Ok(map) = serde_json::from_str::<BTreeMap<String, Value>>(&fields) else {
        return Ok(Vec::new());
    };
    if map.is_empty() {
        return Ok(Vec::new());
    }
    let mut q = r.prepare(
        "SELECT id, name, url_template, icon, field_key, description FROM link_templates
         WHERE is_active = 1 ORDER BY \"order\", id",
    )?;
    let rows = q.query_map([], |x| {
        Ok((
            x.get::<_, i64>(0)?,
            x.get::<_, String>(1)?,
            x.get::<_, String>(2)?,
            x.get::<_, Option<String>>(3)?,
            x.get::<_, String>(4)?,
            x.get::<_, Option<String>>(5)?,
        ))
    })?;
    let mut out = Vec::new();
    for row in rows {
        let (id, name, template, icon, field_key, description) = row?;
        let value = map.get(&field_key).and_then(|v| match v {
            Value::String(s) if !s.is_empty() => Some(s.clone()),
            Value::Null => None,
            other => Some(other.to_string()),
        });
        if let Some(value) = value
            && let Some(url) = rules::render_link_url(&template, &value)
        {
            out.push(RenderedLink {
                id,
                name,
                url,
                icon,
                description,
                field_key,
            });
        }
    }
    Ok(out)
}

// ==================== Portal sign-in helpers ====================
// The old Client portal methods. The portal area builds the sign-in screens on these.

/// The old `Client.generate_password_setup_token`.
pub fn generate_password_setup_token(tx: &Tx, client_id: i64) -> Result<String> {
    store::set_password_setup_token(tx, client_id).map(|(token, _)| token)
}

/// The old `Client.verify_password_setup_token`.
pub fn verify_password_setup_token(r: &Reader, client_id: i64, token: &str) -> Result<bool> {
    let row: Option<(Option<String>, Option<Instant>)> = r
        .query_row(
            "SELECT password_setup_token, password_setup_token_expires FROM clients WHERE id = ?1",
            [client_id],
            |x| Ok((x.get(0)?, x.get(1)?)),
        )
        .optional()?;
    let Some((stored, expires)) = row else {
        return Ok(false);
    };
    if token.is_empty() || stored.as_deref() != Some(token) {
        return Ok(false);
    }
    Ok(expires.is_none_or(|e| e > r.now()))
}

/// The old `Client.find_by_password_token`: the client id of a valid token.
pub fn find_by_password_token(r: &Reader, token: &str) -> Result<Option<i64>> {
    if token.is_empty() {
        return Ok(None);
    }
    let row: Option<(i64, Option<Instant>)> = r
        .query_row(
            "SELECT id, password_setup_token_expires FROM clients WHERE password_setup_token = ?1",
            [token],
            |x| Ok((x.get(0)?, x.get(1)?)),
        )
        .optional()?;
    Ok(row
        .filter(|(_, expires)| expires.is_none_or(|e| e > r.now()))
        .map(|(id, _)| id))
}

/// The old `Client.clear_password_setup_token`.
pub fn clear_password_setup_token(tx: &Tx, client_id: i64) -> Result<()> {
    tx.execute(
        "UPDATE clients SET password_setup_token = NULL, password_setup_token_expires = NULL,
             updated_at = ?1 WHERE id = ?2",
        params![tx.now(), client_id],
    )?;
    Ok(())
}

/// The old `Client.set_portal_password`; pass a hash, or None to remove the password.
pub fn set_portal_password(tx: &Tx, client_id: i64, password_hash: Option<&str>) -> Result<()> {
    tx.execute(
        "UPDATE clients SET portal_password_hash = ?1, updated_at = ?2 WHERE id = ?3",
        params![password_hash, tx.now(), client_id],
    )?;
    twb_core::auth::end_own_client_sessions(tx, client_id)?;
    Ok(())
}

/// The old `Client.check_portal_password`.
pub fn check_portal_password(r: &Reader, client_id: i64, password: &str) -> Result<bool> {
    let hash: Option<Option<String>> = r
        .query_row(
            "SELECT portal_password_hash FROM clients WHERE id = ?1",
            [client_id],
            |x| x.get(0),
        )
        .optional()?;
    let Some(hash) = hash else {
        return Ok(false);
    };
    if password.is_empty() {
        return Ok(false);
    }
    Ok(twb_core::auth::verify_password(password, hash.as_deref()))
}

/// The old `Client.find_portal_by_username`: an enabled portal client, by name in any case.
pub fn find_portal_by_username(r: &Reader, username: &str) -> Result<Option<i64>> {
    let name = username.trim();
    if name.is_empty() {
        return Ok(None);
    }
    Ok(r.query_row(
        "SELECT id FROM clients WHERE portal_enabled = 1 AND twb_lower(portal_username) = twb_lower(?1)",
        [name],
        |x| x.get(0),
    )
    .optional()?)
}

/// The old `Client.authenticate_portal`: enabled, active and the right password.
pub fn authenticate_portal(r: &Reader, username: &str, password: &str) -> Result<Option<i64>> {
    let Some(id) = find_portal_by_username(r, username)? else {
        return Ok(None);
    };
    if !check_portal_password(r, id, password)? {
        return Ok(None);
    }
    let active: bool = r.query_row(
        "SELECT status = 'active' FROM clients WHERE id = ?1",
        [id],
        |x| x.get(0),
    )?;
    Ok(active.then_some(id))
}

// ==================== Export ====================

/// The old `_client_to_dict` of the data export: the plain client columns.
pub fn export_client_fields(client: &Client) -> BTreeMap<&'static str, Value> {
    let mut out = BTreeMap::new();
    out.insert("id", json!(client.id));
    out.insert("name", json!(client.name));
    out.insert("email", json!(client.email));
    out.insert("phone", json!(client.phone));
    out.insert("address", json!(client.address));
    out.insert("created_at", json!(client.created_at));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entity_rules_are_the_old_ones() {
        assert!(client_entity_is_active("active"));
        assert!(!client_entity_is_active("archived"));
        assert_eq!(rules::client_entity_label("Acme", Some("AT")), "Acme · AT");
    }

    #[test]
    fn the_preference_switch_follows_the_type() {
        let mut p = NotificationPrefs {
            email_enabled: true,
            email_invoice_created: true,
            email_invoice_paid: false,
            email_project_status_change: false,
            ..NotificationPrefs::default()
        };
        assert!(prefs_send_email(&p, "invoice_created"));
        assert!(!prefs_send_email(&p, "invoice_paid"));
        assert!(!prefs_send_email(&p, "project_status_change"));
        assert!(prefs_send_email(&p, "general"));
        p.email_enabled = false;
        assert!(!prefs_send_email(&p, "invoice_created"));
    }
}
