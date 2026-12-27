//! The tables of the portal (`client_notifications`, `client_notification_preferences`,
//! `client_portal_customizations`, `client_portal_dashboard_preferences`, `client_surveys`,
//! `client_messages`) and the client-scoped reads of the old portal pages.
//!
//! Tables of other areas are read with SQL, as the old pages did: `clients`, `projects`,
//! `time_entries`, `invoices`, `invoice_items`, `contacts`, `client_attachments`,
//! `project_attachments`, `issues`, `comments`, `activities`, `tasks`, `users`. Writes to other
//! areas go through their public functions (`twb_clients::store::create_contact`,
//! `twb_clients::helpers::approve_approval`, `twb_issues::store::create`, `twb_users::store::*`).

use std::collections::BTreeMap;

use serde::Serialize;
use serde_json::{Value, json};
use ts_rs::TS;
use twb_core::rusqlite::{Connection, OptionalExtension, Row, params};
use twb_core::{Audience, Change, Date, Dec4, Error, Instant, Mail, Reader, Result, Tx, User};

use crate::rules;

// ---------------------------------------------------------------------------
// Rows sent to the screens
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, TS)]
pub struct ClientInfo {
    pub id: i64,
    pub name: String,
    pub description: Option<String>,
    pub contact_person: Option<String>,
    pub email: Option<String>,
    pub phone: Option<String>,
    pub address: Option<String>,
    pub portal_issues_enabled: bool,
}

pub fn client_info(r: &Connection, client_id: i64) -> Result<ClientInfo> {
    r.query_row(
        "SELECT id, name, description, contact_person, email, phone, address, portal_issues_enabled
         FROM clients WHERE id = ?1",
        [client_id],
        |x| {
            Ok(ClientInfo {
                id: x.get(0)?,
                name: x.get(1)?,
                description: x.get(2)?,
                contact_person: x.get(3)?,
                email: x.get(4)?,
                phone: x.get(5)?,
                address: x.get(6)?,
                portal_issues_enabled: x.get(7)?,
            })
        },
    )
    .optional()?
    .ok_or_else(|| Error::not_found("Client not found"))
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct PortalLink {
    pub id: i64,
    pub name: String,
    pub url: String,
    pub icon: Option<String>,
    pub description: Option<String>,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct Customization {
    pub id: i64,
    pub client_id: i64,
    pub logo_url: Option<String>,
    pub logo_upload_path: Option<String>,
    pub favicon_url: Option<String>,
    pub primary_color: Option<String>,
    pub secondary_color: Option<String>,
    pub accent_color: Option<String>,
    pub font_family: Option<String>,
    pub heading_font: Option<String>,
    pub custom_css: Option<String>,
    pub custom_header_html: Option<String>,
    pub custom_footer_html: Option<String>,
    pub portal_title: Option<String>,
    pub portal_description: Option<String>,
    pub welcome_message: Option<String>,
    pub show_projects: bool,
    pub show_invoices: bool,
    pub show_time_entries: bool,
    pub show_quotes: bool,
    pub custom_navigation_items: Value,
    pub created_at: Instant,
    pub updated_at: Instant,
}

const CUSTOMIZATION_COLS: &str =
    "id, client_id, logo_url, logo_upload_path, favicon_url, primary_color,
    secondary_color, accent_color, font_family, heading_font, custom_css, custom_header_html,
    custom_footer_html, portal_title, portal_description, welcome_message, show_projects,
    show_invoices, show_time_entries, show_quotes, custom_navigation_items, created_at, updated_at";

fn read_customization(x: &Row) -> twb_core::rusqlite::Result<Customization> {
    let nav: Option<String> = x.get(20)?;
    Ok(Customization {
        id: x.get(0)?,
        client_id: x.get(1)?,
        logo_url: x.get(2)?,
        logo_upload_path: x.get(3)?,
        favicon_url: x.get(4)?,
        primary_color: x.get(5)?,
        secondary_color: x.get(6)?,
        accent_color: x.get(7)?,
        font_family: x.get(8)?,
        heading_font: x.get(9)?,
        custom_css: x.get(10)?,
        custom_header_html: x.get(11)?,
        custom_footer_html: x.get(12)?,
        portal_title: x.get(13)?,
        portal_description: x.get(14)?,
        welcome_message: x.get(15)?,
        show_projects: x.get(16)?,
        show_invoices: x.get(17)?,
        show_time_entries: x.get(18)?,
        show_quotes: x.get(19)?,
        custom_navigation_items: nav
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or(Value::Null),
        created_at: x.get(21)?,
        updated_at: x.get(22)?,
    })
}

/// The customization row of a client, made with the defaults of the old model when there is none.
pub fn customization(tx: &Tx, client_id: i64) -> Result<Customization> {
    let found = tx
        .query_row(
            &format!(
                "SELECT {CUSTOMIZATION_COLS} FROM client_portal_customizations WHERE client_id = ?1"
            ),
            [client_id],
            read_customization,
        )
        .optional()?;
    if let Some(row) = found {
        return Ok(row);
    }
    let now = tx.now();
    tx.execute(
        "INSERT INTO client_portal_customizations (client_id, created_at, updated_at) VALUES (?1, ?2, ?2)",
        params![client_id, now],
    )?;
    let row = tx.query_row(
        &format!(
            "SELECT {CUSTOMIZATION_COLS} FROM client_portal_customizations WHERE client_id = ?1"
        ),
        [client_id],
        read_customization,
    )?;
    tx.log(
        Change::created(
            "client_portal_customization",
            row.id,
            format!("Client {client_id}"),
        )
        .after(&row),
    )?;
    Ok(row)
}

/// The customization of a client for reading; a client without a row gets the defaults, no write.
pub fn customization_or_default(r: &Connection, client_id: i64) -> Result<Customization> {
    let found = r
        .query_row(
            &format!(
                "SELECT {CUSTOMIZATION_COLS} FROM client_portal_customizations WHERE client_id = ?1"
            ),
            [client_id],
            read_customization,
        )
        .optional()?;
    Ok(found.unwrap_or_else(|| Customization {
        id: 0,
        client_id,
        logo_url: None,
        logo_upload_path: None,
        favicon_url: None,
        primary_color: None,
        secondary_color: None,
        accent_color: None,
        font_family: None,
        heading_font: None,
        custom_css: None,
        custom_header_html: None,
        custom_footer_html: None,
        portal_title: None,
        portal_description: None,
        welcome_message: None,
        show_projects: true,
        show_invoices: true,
        show_time_entries: true,
        show_quotes: true,
        custom_navigation_items: Value::Null,
        created_at: Instant::from_unix(0),
        updated_at: Instant::from_unix(0),
    }))
}

/// What the admin customization page sends. Absent text keeps the old value; `null` or empty clears it.
#[derive(Debug, Default)]
pub struct CustomizationEdit {
    pub primary_color: Option<Option<String>>,
    pub secondary_color: Option<Option<String>>,
    pub accent_color: Option<Option<String>>,
    pub font_family: Option<Option<String>>,
    pub heading_font: Option<Option<String>>,
    pub custom_css: Option<Option<String>>,
    pub custom_header_html: Option<Option<String>>,
    pub custom_footer_html: Option<Option<String>>,
    pub portal_title: Option<Option<String>>,
    pub portal_description: Option<Option<String>>,
    pub welcome_message: Option<Option<String>>,
    pub logo_url: Option<Option<String>>,
    pub show_projects: Option<bool>,
    pub show_invoices: Option<bool>,
    pub show_time_entries: Option<bool>,
    pub show_quotes: Option<bool>,
}

fn text_choice(old: Option<String>, edit: Option<Option<String>>) -> Option<String> {
    match edit {
        None => old,
        Some(value) => rules::clean(value.as_deref()),
    }
}

pub fn save_customization(
    tx: &Tx,
    client_id: i64,
    edit: CustomizationEdit,
) -> Result<(Customization, Customization)> {
    // The client must exist.
    client_info(tx, client_id)?;
    let old = customization(tx, client_id)?;
    let new = Customization {
        primary_color: text_choice(old.primary_color.clone(), edit.primary_color),
        secondary_color: text_choice(old.secondary_color.clone(), edit.secondary_color),
        accent_color: text_choice(old.accent_color.clone(), edit.accent_color),
        font_family: text_choice(old.font_family.clone(), edit.font_family),
        heading_font: text_choice(old.heading_font.clone(), edit.heading_font),
        custom_css: text_choice(old.custom_css.clone(), edit.custom_css),
        custom_header_html: text_choice(old.custom_header_html.clone(), edit.custom_header_html),
        custom_footer_html: text_choice(old.custom_footer_html.clone(), edit.custom_footer_html),
        portal_title: text_choice(old.portal_title.clone(), edit.portal_title),
        portal_description: text_choice(old.portal_description.clone(), edit.portal_description),
        welcome_message: text_choice(old.welcome_message.clone(), edit.welcome_message),
        logo_url: text_choice(old.logo_url.clone(), edit.logo_url),
        show_projects: edit.show_projects.unwrap_or(old.show_projects),
        show_invoices: edit.show_invoices.unwrap_or(old.show_invoices),
        show_time_entries: edit.show_time_entries.unwrap_or(old.show_time_entries),
        show_quotes: edit.show_quotes.unwrap_or(old.show_quotes),
        ..old.clone()
    };
    tx.execute(
        "UPDATE client_portal_customizations SET logo_url = ?1, primary_color = ?2, secondary_color = ?3,
             accent_color = ?4, font_family = ?5, heading_font = ?6, custom_css = ?7,
             custom_header_html = ?8, custom_footer_html = ?9, portal_title = ?10,
             portal_description = ?11, welcome_message = ?12, show_projects = ?13,
             show_invoices = ?14, show_time_entries = ?15, show_quotes = ?16, updated_at = ?17
         WHERE client_id = ?18",
        params![
            new.logo_url,
            new.primary_color,
            new.secondary_color,
            new.accent_color,
            new.font_family,
            new.heading_font,
            new.custom_css,
            new.custom_header_html,
            new.custom_footer_html,
            new.portal_title,
            new.portal_description,
            new.welcome_message,
            new.show_projects,
            new.show_invoices,
            new.show_time_entries,
            new.show_quotes,
            tx.now(),
            client_id
        ],
    )?;
    let saved = customization(tx, client_id)?;
    tx.log(
        Change::updated(
            "client_portal_customization",
            saved.id,
            saved
                .portal_title
                .clone()
                .unwrap_or_else(|| format!("Client {client_id}")),
        )
        .before(&old)
        .after(&saved),
    )?;
    Ok((old, saved))
}

pub fn set_logo_path(
    tx: &Tx,
    client_id: i64,
    upload_path: &str,
) -> Result<(Customization, Customization)> {
    let old = customization(tx, client_id)?;
    tx.execute(
        "UPDATE client_portal_customizations SET logo_upload_path = ?1, updated_at = ?2 WHERE client_id = ?3",
        params![upload_path, tx.now(), client_id],
    )?;
    let saved = customization(tx, client_id)?;
    tx.log(
        Change::updated("client_portal_customization", saved.id, "Portal logo")
            .before(&old)
            .after(&saved),
    )?;
    Ok((old, saved))
}

// ---------------------------------------------------------------------------
// Dashboard preferences
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, TS)]
pub struct DashboardPrefs {
    pub widget_ids: Vec<String>,
    pub widget_order: Vec<String>,
}

fn widget_list(text: Option<String>) -> Option<Vec<String>> {
    text.and_then(|t| serde_json::from_str::<Vec<String>>(&t).ok())
}

pub fn effective_widgets(
    r: &Connection,
    client_id: i64,
    user_id: Option<i64>,
) -> Result<DashboardPrefs> {
    let saved: Option<(Option<String>, Option<String>)> = r
        .query_row(
            "SELECT widget_ids, widget_order FROM client_portal_dashboard_preferences
             WHERE client_id = ?1 AND user_id IS ?2",
            params![client_id, user_id],
            |x| Ok((x.get(0)?, x.get(1)?)),
        )
        .optional()?;
    if let Some((ids, order)) = saved
        && let Some(ids) = widget_list(ids).filter(|v| !v.is_empty())
    {
        let order = widget_list(order).unwrap_or_else(|| ids.clone());
        return Ok(DashboardPrefs {
            widget_ids: ids,
            widget_order: order,
        });
    }
    let defaults: Vec<String> = rules::DEFAULT_WIDGET_ORDER
        .iter()
        .map(|s| (*s).to_owned())
        .collect();
    Ok(DashboardPrefs {
        widget_ids: defaults.clone(),
        widget_order: defaults,
    })
}

pub fn save_widgets(
    tx: &Tx,
    client_id: i64,
    user_id: Option<i64>,
    widget_ids: Vec<String>,
    widget_order: Option<Vec<String>>,
) -> Result<DashboardPrefs> {
    let ids = rules::clean_widget_ids(&widget_ids);
    if ids.is_empty() {
        return Err(Error::field("widget_ids", "Select at least one widget."));
    }
    let order = match widget_order {
        Some(list) => {
            let cleaned = rules::clean_widget_ids(&list);
            if cleaned.is_empty() {
                ids.clone()
            } else {
                cleaned
            }
        }
        None => ids.clone(),
    };
    let existing: Option<i64> = tx
        .query_row(
            "SELECT id FROM client_portal_dashboard_preferences WHERE client_id = ?1 AND user_id IS ?2",
            params![client_id, user_id],
            |x| x.get(0),
        )
        .optional()?;
    let ids_text = serde_json::to_string(&ids)?;
    let order_text = serde_json::to_string(&order)?;
    let now = tx.now();
    match existing {
        Some(id) => {
            tx.execute(
                "UPDATE client_portal_dashboard_preferences SET widget_ids = ?1, widget_order = ?2,
                     updated_at = ?3 WHERE id = ?4",
                params![ids_text, order_text, now, id],
            )?;
            tx.log(
                Change::updated("client_portal_dashboard_preference", id, "Dashboard layout")
                    .after(&json!({"widget_ids": ids, "widget_order": order})),
            )?;
        }
        None => {
            tx.execute(
                "INSERT INTO client_portal_dashboard_preferences (client_id, user_id, widget_ids, widget_order, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?5)",
                params![client_id, user_id, ids_text, order_text, now],
            )?;
            let id = tx.last_insert_rowid();
            tx.log(Change::created(
                "client_portal_dashboard_preference",
                id,
                "Dashboard layout",
            ))?;
        }
    }
    Ok(DashboardPrefs {
        widget_ids: ids,
        widget_order: order,
    })
}

// ---------------------------------------------------------------------------
// Portal projects, hours and entries
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, TS)]
pub struct PortalProject {
    pub id: i64,
    pub name: String,
    pub status: String,
    pub description: Option<String>,
    pub total_hours: Dec4,
    pub entry_count: i64,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct PortalTimeEntry {
    pub id: i64,
    pub project_id: Option<i64>,
    pub project_name: Option<String>,
    pub user_name: Option<String>,
    pub work_date: Date,
    pub start_time: Instant,
    pub end_time: Option<Instant>,
    pub duration_seconds: i64,
    pub duration_hours: Dec4,
    pub billable: bool,
    pub notes: Option<String>,
    pub task_name: Option<String>,
}

fn hours_of(seconds: i64) -> Result<Dec4> {
    Dec4::hours_from_seconds(seconds)?.round_to(2)
}

/// One active project: id, name, status, description.
pub type ActiveProject = (i64, String, String, Option<String>);

/// Active projects of the client (old `Client.get_portal_data`).
pub fn active_projects(r: &Connection, client_id: i64) -> Result<Vec<ActiveProject>> {
    let mut q = r.prepare(
        "SELECT id, name, status, description FROM projects
         WHERE client_id = ?1 AND status = 'active' ORDER BY name, id",
    )?;
    let rows = q.query_map([client_id], |x| {
        Ok((x.get(0)?, x.get(1)?, x.get(2)?, x.get(3)?))
    })?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

fn entries_sql(extra_where: &str, limit: i64) -> String {
    format!(
        "SELECT t.id, t.project_id, p.name, coalesce(u.full_name, u.username), t.work_date,
                t.start_time, t.end_time, coalesce(t.duration_seconds, 0), t.billable, t.notes, k.name
         FROM time_entries t
         LEFT JOIN projects p ON p.id = t.project_id
         LEFT JOIN tasks k ON k.id = t.task_id
         LEFT JOIN users u ON u.id = t.user_id
         WHERE t.end_time IS NOT NULL AND {extra_where}
         ORDER BY t.start_time DESC, t.id DESC LIMIT {limit}"
    )
}

fn read_entry(x: &Row) -> twb_core::rusqlite::Result<PortalTimeEntry> {
    let seconds: i64 = x.get(7)?;
    Ok(PortalTimeEntry {
        id: x.get(0)?,
        project_id: x.get(1)?,
        project_name: x.get(2)?,
        user_name: x.get(3)?,
        work_date: x.get(4)?,
        start_time: x.get(5)?,
        end_time: x.get(6)?,
        duration_seconds: seconds,
        duration_hours: hours_of(seconds)
            .map_err(|e| twb_core::rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?,
        billable: x.get(8)?,
        notes: x.get(9)?,
        task_name: x.get(10)?,
    })
}

/// Finished entries of the active projects of a client, newest first, at most 100.
pub fn web_entries(
    r: &Connection,
    client_id: i64,
    project_id: Option<i64>,
    date_from: Option<Date>,
    date_to: Option<Date>,
) -> Result<Vec<PortalTimeEntry>> {
    let sql = entries_sql(
        "t.project_id IN (SELECT id FROM projects WHERE client_id = ?1 AND status = 'active')
         AND (?2 IS NULL OR t.project_id = ?2)
         AND (?3 IS NULL OR t.work_date >= ?3)
         AND (?4 IS NULL OR t.work_date <= ?4)",
        100,
    );
    let mut q = r.prepare(&sql)?;
    let rows = q.query_map(
        params![client_id, project_id, date_from, date_to],
        read_entry,
    )?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

/// Finished entries of every project of a client, newest first, at most 200 (old API v1).
pub fn api_entries(
    r: &Connection,
    client_id: i64,
    billable: Option<bool>,
) -> Result<Vec<PortalTimeEntry>> {
    let sql = entries_sql(
        "t.project_id IN (SELECT id FROM projects WHERE client_id = ?1)
         AND (?2 IS NULL OR t.billable = ?2)",
        200,
    );
    let mut q = r.prepare(&sql)?;
    let rows = q.query_map(params![client_id, billable], read_entry)?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

pub fn portal_projects(r: &Connection, client_id: i64) -> Result<Vec<PortalProject>> {
    let projects = active_projects(r, client_id)?;
    let entries = web_entries(r, client_id, None, None, None)?;
    let mut out = Vec::new();
    for (id, name, status, description) in projects {
        let mine: Vec<&PortalTimeEntry> = entries
            .iter()
            .filter(|e| e.project_id == Some(id))
            .collect();
        let seconds: i64 = mine.iter().map(|e| e.duration_seconds).sum();
        out.push(PortalProject {
            id,
            name,
            status,
            description,
            total_hours: hours_of(seconds)?,
            entry_count: mine.len() as i64,
        });
    }
    Ok(out)
}

pub fn project_of_client(r: &Connection, client_id: i64, project_id: i64) -> Result<(i64, String)> {
    r.query_row(
        "SELECT id, name FROM projects WHERE id = ?1 AND client_id = ?2",
        [project_id, client_id],
        |x| Ok((x.get(0)?, x.get(1)?)),
    )
    .optional()?
    .ok_or_else(|| Error::not_found("Project not found"))
}

// ---------------------------------------------------------------------------
// Invoices
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, TS)]
pub struct PortalInvoice {
    pub id: i64,
    pub invoice_number: String,
    pub display_number: String,
    pub status: String,
    pub payment_status: String,
    pub is_overdue: bool,
    pub days_overdue: i64,
    pub issue_date: Date,
    pub due_date: Date,
    pub total_amount: Dec4,
    pub outstanding_amount: Dec4,
    pub currency_code: String,
    pub client_name: String,
}

pub fn portal_invoice(
    r: &Reader,
    inv: &twb_bills::store::Invoice,
    today: Date,
) -> Result<PortalInvoice> {
    let overdue = twb_bills::math::is_overdue(inv.status(), inv.due_date, today);
    let open = twb_bills::math::owed(inv.status(), twb_bills::calc::open_amount(r, inv)?);
    Ok(PortalInvoice {
        id: inv.id,
        invoice_number: inv.invoice_number.clone(),
        display_number: inv.display_number().to_owned(),
        status: inv.status.clone(),
        payment_status: inv.payment_status.clone(),
        is_overdue: overdue,
        days_overdue: if overdue {
            today.days_since(inv.due_date)
        } else {
            0
        },
        issue_date: inv.issue_date,
        due_date: inv.due_date,
        total_amount: inv.total_amount,
        outstanding_amount: open,
        currency_code: inv.currency_code.clone(),
        client_name: inv.client_name.clone(),
    })
}

/// The bills of a client, newest issue first, at most 50 (old `get_portal_data` / list page).
pub fn invoices_of_client(r: &Reader, client_id: i64) -> Result<Vec<PortalInvoice>> {
    let today = r.today()?;
    let ids: Vec<i64> = {
        let mut q = r.prepare(
            "SELECT id FROM invoices WHERE client_id = ?1 ORDER BY issue_date DESC, id DESC LIMIT 50",
        )?;
        let rows = q.query_map([client_id], |x| x.get(0))?;
        rows.collect::<twb_core::rusqlite::Result<_>>()?
    };
    let mut out = Vec::new();
    for id in ids {
        let inv = twb_bills::store::get(r, id)?;
        out.push(portal_invoice(r, &inv, today)?);
    }
    Ok(out)
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct InvoiceItemView {
    pub id: i64,
    pub description: String,
    pub quantity: Dec4,
    pub unit_price: Dec4,
    pub total_amount: Dec4,
    pub tax2_applies: bool,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct TaxLineView {
    pub kind: String,
    pub rate: Dec4,
    pub rate_text: String,
    pub compound: bool,
    pub taxable: Dec4,
    pub amount: Dec4,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct PortalInvoiceDetail {
    pub id: i64,
    pub invoice_number: String,
    pub display_number: String,
    pub status: String,
    pub payment_status: String,
    pub is_overdue: bool,
    pub days_overdue: i64,
    pub client_name: String,
    pub client_email: Option<String>,
    pub client_address: Option<String>,
    pub issue_date: Date,
    pub due_date: Date,
    pub payment_date: Option<Date>,
    pub payment_method: Option<String>,
    pub subtotal: Dec4,
    pub total_amount: Dec4,
    pub amount_paid: Dec4,
    pub outstanding_amount: Dec4,
    pub late_fee_amount: Dec4,
    pub discount_amount: Dec4,
    pub tax_rate: Dec4,
    pub tax2_rate: Option<Dec4>,
    pub tax2_compound: bool,
    pub tax_amount: Dec4,
    pub tax2_amount: Dec4,
    pub tax_lines: Vec<TaxLineView>,
    pub currency_code: String,
    pub notes: Option<String>,
    pub terms: Option<String>,
    pub items: Vec<InvoiceItemView>,
}

/// One bill of the client with its lines and tax rows; a bill of another client is "not found".
pub fn invoice_detail(r: &Reader, client_id: i64, invoice_id: i64) -> Result<PortalInvoiceDetail> {
    let inv = twb_bills::store::find(r, invoice_id)?
        .filter(|i| i.client_id == client_id)
        .ok_or_else(|| Error::not_found("Invoice not found."))?;
    let today = r.today()?;
    let overdue = twb_bills::math::is_overdue(inv.status(), inv.due_date, today);
    let open = twb_bills::math::owed(inv.status(), twb_bills::calc::open_amount(r, &inv)?);
    let totals = twb_bills::calc::totals(r, &inv)?;
    let items = twb_bills::store::items(r, inv.id)?
        .into_iter()
        .map(|item| InvoiceItemView {
            id: item.id,
            description: item.description,
            quantity: item.quantity,
            unit_price: item.unit_price,
            total_amount: item.total_amount,
            tax2_applies: item.tax2_applies,
        })
        .collect();
    let tax_lines = totals
        .tax_lines
        .iter()
        .map(|line| TaxLineView {
            kind: match line.kind {
                twb_taxes::math::Kind::Second => "second".to_owned(),
                twb_taxes::math::Kind::First => "first".to_owned(),
            },
            rate: line.rate,
            rate_text: rules::format_rate(line.rate),
            compound: line.compound,
            taxable: line.taxable,
            amount: line.amount,
        })
        .collect();
    Ok(PortalInvoiceDetail {
        id: inv.id,
        invoice_number: inv.invoice_number.clone(),
        display_number: inv.display_number().to_owned(),
        status: inv.status.clone(),
        payment_status: inv.payment_status.clone(),
        is_overdue: overdue,
        days_overdue: if overdue {
            today.days_since(inv.due_date)
        } else {
            0
        },
        client_name: inv.client_name.clone(),
        client_email: inv.client_email.clone(),
        client_address: inv.client_address.clone(),
        issue_date: inv.issue_date,
        due_date: inv.due_date,
        payment_date: inv.payment_date,
        payment_method: inv.payment_method.clone(),
        subtotal: inv.subtotal,
        total_amount: inv.total_amount,
        amount_paid: inv.amount_paid,
        outstanding_amount: open,
        late_fee_amount: inv.late_fee_amount,
        discount_amount: inv.discount_amount,
        tax_rate: inv.tax_rate,
        tax2_rate: inv.tax2_rate,
        tax2_compound: inv.tax2_compound,
        tax_amount: inv.tax_amount,
        tax2_amount: inv.tax2_amount,
        tax_lines,
        currency_code: inv.currency_code.clone(),
        notes: inv.notes.clone(),
        terms: inv.terms.clone(),
        items,
    })
}

// ---------------------------------------------------------------------------
// Approvals
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, TS)]
pub struct ApprovalEntry {
    pub id: i64,
    pub project_id: Option<i64>,
    pub project_name: Option<String>,
    pub task_id: Option<i64>,
    pub task_name: Option<String>,
    pub work_date: Date,
    pub start_time: Instant,
    pub end_time: Option<Instant>,
    pub duration_seconds: i64,
    pub duration_hours: Dec4,
    pub billable: bool,
    pub notes: Option<String>,
    pub tags: Option<String>,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct ApprovalView {
    pub id: i64,
    pub time_entry_id: i64,
    pub project_id: i64,
    pub project_name: Option<String>,
    pub client_id: i64,
    pub status: String,
    pub requested_by: i64,
    pub requester_name: Option<String>,
    pub approved_by: Option<i64>,
    pub requested_at: Instant,
    pub approved_at: Option<Instant>,
    pub rejected_at: Option<Instant>,
    pub request_comment: Option<String>,
    pub approval_comment: Option<String>,
    pub rejection_reason: Option<String>,
    pub entry: Option<ApprovalEntry>,
}

#[allow(clippy::type_complexity)]
fn read_approval(r: &Connection, x: &Row) -> twb_core::rusqlite::Result<(ApprovalView, i64)> {
    let (
        id,
        time_entry_id,
        project_id,
        client_id,
        status,
        requested_by,
        approved_by,
        requested_at,
        approved_at,
        rejected_at,
        request_comment,
        approval_comment,
        rejection_reason,
    ): (
        i64,
        i64,
        i64,
        i64,
        String,
        i64,
        Option<i64>,
        Instant,
        Option<Instant>,
        Option<Instant>,
        Option<String>,
        Option<String>,
        Option<String>,
    ) = (
        x.get(0)?,
        x.get(1)?,
        x.get(2)?,
        x.get(3)?,
        x.get(4)?,
        x.get(5)?,
        x.get(6)?,
        x.get(7)?,
        x.get(8)?,
        x.get(9)?,
        x.get(10)?,
        x.get(11)?,
        x.get(12)?,
    );
    let project_name: Option<String> = r
        .query_row(
            "SELECT name FROM projects WHERE id = ?1",
            [project_id],
            |p| p.get(0),
        )
        .optional()?;
    let requester_name: Option<String> = r
        .query_row(
            "SELECT coalesce(full_name, username) FROM users WHERE id = ?1",
            [requested_by],
            |u| u.get(0),
        )
        .optional()?;
    Ok((
        ApprovalView {
            id,
            time_entry_id,
            project_id,
            project_name,
            client_id,
            status,
            requested_by,
            requester_name,
            approved_by,
            requested_at,
            approved_at,
            rejected_at,
            request_comment,
            approval_comment,
            rejection_reason,
            entry: None,
        },
        time_entry_id,
    ))
}

fn approval_entry(r: &Connection, entry_id: i64) -> Result<Option<ApprovalEntry>> {
    let found = r
        .query_row(
            "SELECT t.id, t.project_id, p.name, t.task_id, k.name, t.work_date, t.start_time, t.end_time,
                    coalesce(t.duration_seconds, 0), t.billable, t.notes, t.tags
             FROM time_entries t
             LEFT JOIN projects p ON p.id = t.project_id
             LEFT JOIN tasks k ON k.id = t.task_id
             WHERE t.id = ?1",
            [entry_id],
            |x| {
                let seconds: i64 = x.get(8)?;
                Ok(ApprovalEntry {
                    id: x.get(0)?,
                    project_id: x.get(1)?,
                    project_name: x.get(2)?,
                    task_id: x.get(3)?,
                    task_name: x.get(4)?,
                    work_date: x.get(5)?,
                    start_time: x.get(6)?,
                    end_time: x.get(7)?,
                    duration_seconds: seconds,
                    duration_hours: hours_of(seconds)
                        .map_err(|e| twb_core::rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?,
                    billable: x.get(9)?,
                    notes: x.get(10)?,
                    tags: x.get(11)?,
                })
            },
        )
        .optional()?;
    Ok(found)
}

const APPROVAL_COLS: &str =
    "id, time_entry_id, project_id, client_id, status, requested_by, approved_by,
    requested_at, approved_at, rejected_at, request_comment, approval_comment, rejection_reason";

fn finish_approval(r: &Connection, mut view: ApprovalView, entry_id: i64) -> Result<ApprovalView> {
    view.entry = approval_entry(r, entry_id)?;
    Ok(view)
}

pub fn pending_count(r: &Connection, client_id: i64) -> Result<i64> {
    Ok(r.query_row(
        "SELECT count(*) FROM client_time_approvals WHERE client_id = ?1 AND status = 'pending'",
        [client_id],
        |x| x.get(0),
    )?)
}

pub fn approvals_of_client(
    r: &Connection,
    client_id: i64,
    status: &str,
) -> Result<Vec<ApprovalView>> {
    let (clause, order) = match status {
        "pending" => ("status = 'pending'", "requested_at ASC, id ASC"),
        "approved" => ("status = 'approved'", "requested_at DESC, id DESC"),
        "rejected" => ("status = 'rejected'", "requested_at DESC, id DESC"),
        _ => ("1=1", "requested_at DESC, id DESC"),
    };
    let sql = format!(
        "SELECT {APPROVAL_COLS} FROM client_time_approvals WHERE client_id = ?1 AND {clause} ORDER BY {order} LIMIT 100"
    );
    let mut q = r.prepare(&sql)?;
    let rows = q.query_map([client_id], |x| read_approval(r, x))?;
    let mut out = Vec::new();
    for row in rows {
        let (view, entry_id) = row?;
        out.push(finish_approval(r, view, entry_id)?);
    }
    Ok(out)
}

pub fn approval_of_client(
    r: &Connection,
    client_id: i64,
    approval_id: i64,
) -> Result<ApprovalView> {
    let found = r
        .query_row(
            &format!(
                "SELECT {APPROVAL_COLS} FROM client_time_approvals WHERE id = ?1 AND client_id = ?2"
            ),
            [approval_id, client_id],
            |x| read_approval(r, x),
        )
        .optional()?
        .ok_or_else(|| Error::not_found("Approval not found."))?;
    finish_approval(r, found.0, found.1)
}

/// The active contact of a client for portal actions; made when the client has none
/// (`_resolve_portal_contact`).
pub fn resolve_portal_contact(
    tx: &Tx,
    client_id: i64,
) -> Result<Option<twb_clients::store::Contact>> {
    let active = twb_clients::store::active_contacts(tx, Some(client_id))?;
    if !active.is_empty() {
        let primary = twb_clients::store::primary_contact(tx, client_id)?;
        return Ok(Some(primary.unwrap_or_else(|| active[0].clone())));
    }
    let creator_id: Option<i64> = tx
        .query_row(
            "SELECT u.id FROM users u WHERE u.is_active = 1
             ORDER BY (u.role = 'admin') DESC,
               EXISTS (SELECT 1 FROM user_roles ur JOIN roles r ON r.id = ur.role_id
                       WHERE ur.user_id = u.id AND r.name IN ('admin', 'super_admin')) DESC,
               u.id ASC LIMIT 1",
            [],
            |x| x.get(0),
        )
        .optional()?;
    let Some(creator_id) = creator_id else {
        return Ok(None);
    };
    let Some(creator) = User::load(tx, creator_id)? else {
        return Ok(None);
    };
    let info = client_info(tx, client_id)?;
    let name = if info.name.trim().is_empty() {
        "Portal".to_owned()
    } else {
        info.name.trim().to_owned()
    };
    let mut parts = name.splitn(2, char::is_whitespace);
    let first = parts.next().unwrap_or("Portal").to_owned();
    let last = parts
        .next()
        .map(str::to_owned)
        .unwrap_or_else(|| "Contact".to_owned());
    let contact = twb_clients::store::create_contact(
        tx,
        &creator,
        client_id,
        twb_clients::store::ContactFields {
            first_name: first,
            last_name: last,
            email: None,
            phone: None,
            mobile: None,
            title: None,
            department: None,
            role: Some("portal".to_owned()),
            is_primary: true,
            address: None,
            notes: Some("Auto-created for client portal access".to_owned()),
            tags: None,
        },
    )?;
    Ok(Some(contact))
}

/// `ClientApprovalService.approve`.
pub fn approve(
    tx: &Tx,
    client_id: i64,
    approval_id: i64,
    contact_id: i64,
    comment: Option<String>,
) -> Result<ApprovalView> {
    let before = approval_of_client(tx, client_id, approval_id)?;
    if before.status != "pending" {
        return Err(Error::conflict("Approval is not pending").with("error", "invalid_status"));
    }
    let comment = rules::clean(comment.as_deref());
    twb_clients::helpers::approve_approval(tx, approval_id, contact_id, comment.as_deref())?;
    let after = approval_of_client(tx, client_id, approval_id)?;
    tx.log(
        Change::updated(
            "client_time_approval",
            approval_id,
            format!("Time entry #{}", before.time_entry_id),
        )
        .before(&before)
        .after(&after),
    )?;
    tx.event_for(
        "client_approval.updated",
        json!({"id": approval_id, "approval_id": approval_id, "status": "approved", "event": "approved", "client_id": client_id}),
        &Audience::new().client(client_id),
    )?;
    Ok(after)
}

/// `ClientApprovalService.reject`.
pub fn reject(
    tx: &Tx,
    client_id: i64,
    approval_id: i64,
    contact_id: i64,
    reason: &str,
) -> Result<ApprovalView> {
    let reason = reason.trim();
    if reason.is_empty() {
        return Err(Error::field("reason", "Rejection reason is required."));
    }
    let before = approval_of_client(tx, client_id, approval_id)?;
    if before.status != "pending" {
        return Err(Error::conflict("Approval is not pending").with("error", "invalid_status"));
    }
    twb_clients::helpers::reject_approval(tx, approval_id, contact_id, reason)?;
    let after = approval_of_client(tx, client_id, approval_id)?;
    tx.log(
        Change::updated(
            "client_time_approval",
            approval_id,
            format!("Time entry #{}", before.time_entry_id),
        )
        .before(&before)
        .after(&after),
    )?;
    tx.event_for(
        "client_approval.updated",
        json!({"id": approval_id, "approval_id": approval_id, "status": "rejected", "event": "rejected", "client_id": client_id}),
        &Audience::new().client(client_id),
    )?;
    Ok(after)
}

/// `ClientApprovalService.request_approval`: asks the client to approve a time entry.
/// The `client_time_approvals` table belongs to `approvals`, which has no client function yet.
pub fn request_approval(
    tx: &Tx,
    time_entry_id: i64,
    requested_by: i64,
    comment: Option<&str>,
) -> Result<ApprovalView> {
    let row: Option<(Option<i64>, Option<i64>, Option<String>)> = tx
        .query_row(
            "SELECT t.project_id, p.client_id, p.name FROM time_entries t
             LEFT JOIN projects p ON p.id = t.project_id WHERE t.id = ?1",
            [time_entry_id],
            |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?)),
        )
        .optional()?;
    let Some((project_id, Some(client_id), project_name)) = row else {
        return Err(Error::not_found("Time entry not found"));
    };
    let Some(project_id) = project_id else {
        return Err(Error::conflict("Project has no associated client").with("error", "no_client"));
    };
    let pending: bool = tx.query_row(
        "SELECT EXISTS (SELECT 1 FROM client_time_approvals WHERE time_entry_id = ?1 AND status = 'pending')",
        [time_entry_id],
        |x| x.get(0),
    )?;
    if pending {
        return Err(Error::conflict("Approval already pending").with("error", "already_pending"));
    }
    let now = tx.now();
    tx.execute(
        "INSERT INTO client_time_approvals (time_entry_id, project_id, client_id, status, requested_by,
             requested_at, request_comment, created_at, updated_at)
         VALUES (?1, ?2, ?3, 'pending', ?4, ?5, ?6, ?5, ?5)",
        params![time_entry_id, project_id, client_id, requested_by, now, rules::clean(comment)],
    )?;
    let id = tx.last_insert_rowid();
    tx.log(Change::created(
        "client_time_approval",
        id,
        format!("Time entry #{time_entry_id}"),
    ))?;
    tx.event_for(
        "client_approval.updated",
        json!({"id": id, "approval_id": id, "status": "pending", "event": "requested", "client_id": client_id}),
        &Audience::new().client(client_id),
    )?;
    let project_label = project_name.unwrap_or_else(|| "project".to_owned());
    let _ = notify(
        tx,
        NewNotification {
            client_id,
            kind: "time_entry_approval".to_owned(),
            title: "Time Entry Approval Requested".to_owned(),
            message: format!("A time entry for {project_label} requires your approval."),
            link_url: Some(format!("/client-portal/approvals/{id}")),
            link_text: Some("Review Approval".to_owned()),
            metadata: json!({"approval_id": id, "time_entry_id": time_entry_id}),
            send_email: true,
        },
    )?;
    approval_of_client(tx, client_id, id)
}

// ---------------------------------------------------------------------------
// Notifications
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, TS)]
pub struct PortalNotification {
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

fn read_notification(x: &Row) -> twb_core::rusqlite::Result<PortalNotification> {
    let extra: Option<String> = x.get(9)?;
    Ok(PortalNotification {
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

pub struct NewNotification {
    pub client_id: i64,
    pub kind: String,
    pub title: String,
    pub message: String,
    pub link_url: Option<String>,
    pub link_text: Option<String>,
    pub metadata: Value,
    pub send_email: bool,
}

fn absolutize(base: &str, link: &str) -> String {
    if link.starts_with("http://") || link.starts_with("https://") {
        return link.to_owned();
    }
    let base = base.trim_end_matches('/');
    if base.is_empty() {
        link.to_owned()
    } else {
        format!("{base}/{}", link.trim_start_matches('/'))
    }
}

fn mail_text(title: &str, message: &str, link: Option<(&str, &str)>) -> (String, String) {
    let mut text = format!("{title}\n\n{message}\n");
    if let Some((url, label)) = link {
        text.push_str(&format!("\n{label}: {url}\n"));
    }
    text.push_str("\nThis is an automated notification from Time Will Bill.\nIf you have any questions, please contact us directly.\n");
    let button = match link {
        Some((url, label)) => format!(
            "<div style=\"margin-top: 20px;\"><a href=\"{}\" style=\"display:inline-block;background-color:#3498db;color:#fff;padding:10px 20px;text-decoration:none;border-radius:5px;\">{}</a></div>",
            html_escape(url),
            html_escape(label)
        ),
        None => String::new(),
    };
    let html = format!(
        "<!DOCTYPE html><html><head><meta charset=\"UTF-8\"><title>{}</title></head><body style=\"font-family: Arial, sans-serif; line-height: 1.6; color: #333; max-width: 600px; margin: 0 auto; padding: 20px;\"><div style=\"background-color: #f4f4f4; padding: 20px; border-radius: 5px; margin-bottom: 20px;\"><h1 style=\"color: #2c3e50; margin-top: 0;\">{}</h1></div><div style=\"background-color: #fff; padding: 20px; border-radius: 5px; border: 1px solid #ddd;\"><p>{}</p>{button}</div><div style=\"margin-top: 20px; padding-top: 20px; border-top: 1px solid #ddd; font-size: 12px; color: #777;\"><p>This is an automated notification from Time Will Bill.</p><p>If you have any questions, please contact us directly.</p></div></body></html>",
        html_escape(title),
        html_escape(title),
        html_escape(message)
    );
    (text, html)
}

fn html_escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn notification_reloads(kind: &str) -> bool {
    matches!(
        kind,
        "invoice_created"
            | "invoice_paid"
            | "invoice_overdue"
            | "budget_alert"
            | "time_entry_approval"
            | "quote_available"
            | "project_milestone"
    )
}

/// The one public function for `client_notifications`: writes a notification for a client, tells
/// its live screens and, when the client's preferences allow it, mails the client's contacts.
/// Safe to call twice for the same thing: callers check `already_notified` first.
pub fn notify(tx: &Tx, new: NewNotification) -> Result<PortalNotification> {
    let now = tx.now();
    let metadata = if new.metadata.is_null() {
        json!({})
    } else {
        new.metadata
    };
    tx.execute(
        "INSERT INTO client_notifications (client_id, type, title, message, link_url, link_text, is_read,
             extra_data, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, 0, ?7, ?8)",
        params![
            new.client_id,
            new.kind,
            new.title,
            new.message,
            new.link_url,
            new.link_text,
            metadata.to_string(),
            now
        ],
    )?;
    let id = tx.last_insert_rowid();
    let stored = tx.query_row(
        &format!("SELECT {NOTIFICATION_COLS} FROM client_notifications WHERE id = ?1"),
        [id],
        read_notification,
    )?;
    tx.log(Change::created("client_notification", id, &stored.title).after(&stored))?;
    tx.event_for(
        "client_notification.created",
        json!({"id": id, "client_id": new.client_id, "type": new.kind, "title": new.title,
               "message": new.message, "link_url": new.link_url, "link_text": new.link_text}),
        &Audience::new().client(new.client_id),
    )?;
    tx.event_for(
        "portal.refresh",
        json!({"id": id, "client_id": new.client_id, "title": new.title, "message": new.message,
               "type": new.kind, "reload": notification_reloads(&new.kind)}),
        &Audience::new().client(new.client_id),
    )?;
    if new.send_email
        && let Some(prefs) = twb_clients::helpers::notification_prefs(tx, new.client_id)?
        && twb_clients::helpers::prefs_send_email(&prefs, &new.kind)
    {
        let base: String = tx.setting("app_base_url")?;
        let absolute = new.link_url.as_deref().map(|link| absolutize(&base, link));
        let label = new.link_text.as_deref().unwrap_or("View Details");
        let link = absolute.as_deref().map(|url| (url, label));
        let (text, html) = mail_text(&new.title, &new.message, link);
        let mut q = tx.prepare(
            "SELECT email FROM contacts WHERE client_id = ?1 AND is_active = 1 ORDER BY id",
        )?;
        let mut emails: Vec<String> = Vec::new();
        for row in q.query_map([new.client_id], |x| x.get::<_, Option<String>>(0))? {
            if let Some(email) = row? {
                let email = email.trim().to_owned();
                if !email.is_empty() {
                    emails.push(email);
                }
            }
        }
        drop(q);
        for email in emails {
            let mut mail = Mail::to(email, new.title.clone(), text.clone());
            mail.html = Some(html.clone());
            if mail.check().is_ok() {
                tx.mail(&mail)?;
            }
        }
    }
    Ok(stored)
}

/// True when the client already has a notification of this kind about this row (an id inside
/// `extra_data`, or the link that names it).
pub fn already_notified(
    r: &Connection,
    client_id: i64,
    kind: &str,
    key: &str,
    value: i64,
    link: Option<&str>,
) -> Result<bool> {
    let mut q = r.prepare(
        "SELECT link_url, extra_data FROM client_notifications WHERE client_id = ?1 AND type = ?2",
    )?;
    let rows = q.query_map(params![client_id, kind], |x| {
        Ok((
            x.get::<_, Option<String>>(0)?,
            x.get::<_, Option<String>>(1)?,
        ))
    })?;
    for row in rows {
        let (row_link, extra) = row?;
        if let Some(link) = link
            && row_link.as_deref() == Some(link)
        {
            return Ok(true);
        }
        if let Some(extra) = extra
            && let Ok(parsed) = serde_json::from_str::<Value>(&extra)
            && parsed.get(key).and_then(Value::as_i64) == Some(value)
        {
            return Ok(true);
        }
    }
    Ok(false)
}

pub fn unread_notifications(r: &Connection, client_id: i64) -> Result<i64> {
    Ok(r.query_row(
        "SELECT count(*) FROM client_notifications WHERE client_id = ?1 AND is_read = 0",
        [client_id],
        |x| x.get(0),
    )?)
}

pub fn notifications_of_client(
    r: &Connection,
    client_id: i64,
    unread_only: bool,
    limit: i64,
) -> Result<Vec<PortalNotification>> {
    let sql = if unread_only {
        format!(
            "SELECT {NOTIFICATION_COLS} FROM client_notifications WHERE client_id = ?1 AND is_read = 0
             ORDER BY created_at DESC, id DESC LIMIT ?2"
        )
    } else {
        format!(
            "SELECT {NOTIFICATION_COLS} FROM client_notifications WHERE client_id = ?1
             ORDER BY created_at DESC, id DESC LIMIT ?2"
        )
    };
    let mut q = r.prepare(&sql)?;
    let rows = q.query_map(params![client_id, limit.clamp(1, 500)], read_notification)?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

/// `ClientNotificationService.mark_as_read`: false when the row is not of this client.
pub fn mark_notification_read(tx: &Tx, client_id: i64, id: i64) -> Result<bool> {
    let changed = tx.execute(
        "UPDATE client_notifications SET is_read = 1, read_at = ?1 WHERE id = ?2 AND client_id = ?3",
        params![tx.now(), id, client_id],
    )?;
    Ok(changed == 1)
}

pub fn mark_all_notifications_read(tx: &Tx, client_id: i64) -> Result<usize> {
    Ok(tx.execute(
        "UPDATE client_notifications SET is_read = 1, read_at = ?1 WHERE client_id = ?2 AND is_read = 0",
        params![tx.now(), client_id],
    )?)
}

// ---------------------------------------------------------------------------
// Messages
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, TS)]
pub struct MessageView {
    pub id: i64,
    pub client_id: i64,
    pub sender_type: String,
    pub sender_id: Option<i64>,
    pub sender_name: Option<String>,
    pub body: String,
    #[ts(type = "unknown[]")]
    pub attachments: Value,
    pub read_at: Option<Instant>,
    pub created_at: Instant,
}

fn from_client_message(m: twb_clients::store::ClientMessage) -> MessageView {
    MessageView {
        id: m.id,
        client_id: m.client_id,
        sender_type: m.sender_type,
        sender_id: m.sender_id,
        sender_name: m.sender_name,
        body: m.body,
        attachments: m.attachments,
        read_at: m.read_at,
        created_at: m.created_at,
    }
}

pub fn messages_of_client(
    r: &Connection,
    client_id: i64,
    after_id: Option<i64>,
) -> Result<Vec<MessageView>> {
    let reader = r;
    // `twb_clients::store::messages_of` takes a `Reader`; read with the same SQL here so that a
    // plain connection (inside a write) works too.
    let mut out = Vec::new();
    if let Some(after) = after_id {
        let mut q = reader.prepare(
            "SELECT id, client_id, sender_type, sender_id, sender_name, body, attachments, read_at, created_at
             FROM client_messages WHERE client_id = ?1 AND id > ?2 ORDER BY created_at ASC, id ASC LIMIT 500",
        )?;
        let rows = q.query_map(params![client_id, after], |x| {
            let attachments: Option<String> = x.get(6)?;
            Ok(MessageView {
                id: x.get(0)?,
                client_id: x.get(1)?,
                sender_type: x.get(2)?,
                sender_id: x.get(3)?,
                sender_name: x.get(4)?,
                body: x.get(5)?,
                attachments: attachments
                    .and_then(|s| serde_json::from_str(&s).ok())
                    .unwrap_or_else(|| json!([])),
                read_at: x.get(7)?,
                created_at: x.get(8)?,
            })
        })?;
        for row in rows {
            out.push(row?);
        }
    } else {
        let mut q = reader.prepare(
            "SELECT id, client_id, sender_type, sender_id, sender_name, body, attachments, read_at, created_at
             FROM client_messages WHERE client_id = ?1 ORDER BY created_at ASC, id ASC LIMIT 500",
        )?;
        let rows = q.query_map([client_id], |x| {
            let attachments: Option<String> = x.get(6)?;
            Ok(MessageView {
                id: x.get(0)?,
                client_id: x.get(1)?,
                sender_type: x.get(2)?,
                sender_id: x.get(3)?,
                sender_name: x.get(4)?,
                body: x.get(5)?,
                attachments: attachments
                    .and_then(|s| serde_json::from_str(&s).ok())
                    .unwrap_or_else(|| json!([])),
                read_at: x.get(7)?,
                created_at: x.get(8)?,
            })
        })?;
        for row in rows {
            out.push(row?);
        }
    }
    Ok(out)
}

/// Marks the messages of the team as read for the client (`mark_thread_read for_sender_type='client'`).
pub fn mark_client_thread_read(tx: &Tx, client_id: i64) -> Result<usize> {
    Ok(tx.execute(
        "UPDATE client_messages SET read_at = ?1 WHERE client_id = ?2 AND sender_type = 'team' AND read_at IS NULL",
        params![tx.now(), client_id],
    )?)
}

pub fn unread_for_client(r: &Connection, client_id: i64) -> Result<i64> {
    Ok(r.query_row(
        "SELECT count(*) FROM client_messages WHERE client_id = ?1 AND sender_type = 'team' AND read_at IS NULL",
        [client_id],
        |x| x.get(0),
    )?)
}

pub fn send_client_message(
    tx: &Tx,
    client_id: i64,
    client_name: &str,
    body: &str,
    attachments: Option<Value>,
) -> Result<MessageView> {
    let body = body.trim();
    if body.is_empty() {
        return Err(Error::field("body", "Message cannot be empty."));
    }
    let attachments = attachments.unwrap_or_else(|| json!([]));
    let attachment_text = serde_json::to_string(&attachments)?;
    let now = tx.now();
    tx.execute(
        "INSERT INTO client_messages (client_id, sender_type, sender_id, sender_name, body, attachments,
             created_at, updated_at) VALUES (?1, 'client', ?1, ?2, ?3, ?4, ?5, ?5)",
        params![client_id, client_name, body, attachment_text, now],
    )?;
    let id = tx.last_insert_rowid();
    tx.log(Change::created("client_message", id, "Client message"))?;
    tx.event_for(
        "client_message.sent",
        json!({"id": id, "client_id": client_id}),
        &Audience::new().client(client_id),
    )?;
    let stored = tx.query_row(
        "SELECT id, client_id, sender_type, sender_id, sender_name, body, attachments, read_at, created_at
         FROM client_messages WHERE id = ?1",
        [id],
        |x| {
            let attachments: Option<String> = x.get(6)?;
            Ok(MessageView {
                id: x.get(0)?,
                client_id: x.get(1)?,
                sender_type: x.get(2)?,
                sender_id: x.get(3)?,
                sender_name: x.get(4)?,
                body: x.get(5)?,
                attachments: attachments
                    .and_then(|s| serde_json::from_str(&s).ok())
                    .unwrap_or_else(|| json!([])),
                read_at: x.get(7)?,
                created_at: x.get(8)?,
            })
        },
    )?;
    Ok(stored)
}

// ---------------------------------------------------------------------------
// Documents
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, TS)]
pub struct DocumentView {
    pub id: i64,
    #[serde(rename = "type")]
    pub kind: String,
    pub project_id: Option<i64>,
    pub project_name: Option<String>,
    pub filename: String,
    pub original_filename: String,
    pub file_size: i64,
    pub mime_type: Option<String>,
    pub uploaded_at: Instant,
}

/// The files a client may see: its own visible attachments and those of its projects.
pub fn documents_of_client(r: &Connection, client_id: i64) -> Result<Vec<DocumentView>> {
    let mut out = Vec::new();
    {
        let mut q = r.prepare(
            "SELECT id, original_filename, file_size, mime_type, uploaded_at
             FROM client_attachments WHERE client_id = ?1 AND is_visible_to_client = 1",
        )?;
        let rows = q.query_map([client_id], |x| {
            let name: String = x.get(1)?;
            Ok(DocumentView {
                id: x.get(0)?,
                kind: "client".to_owned(),
                project_id: None,
                project_name: None,
                filename: name.clone(),
                original_filename: name,
                file_size: x.get(2)?,
                mime_type: x.get(3)?,
                uploaded_at: x.get(4)?,
            })
        })?;
        for row in rows {
            out.push(row?);
        }
    }
    {
        let mut q = r.prepare(
            "SELECT a.id, a.project_id, p.name, a.original_filename, a.file_size, a.mime_type, a.uploaded_at
             FROM project_attachments a JOIN projects p ON p.id = a.project_id
             WHERE p.client_id = ?1 AND a.is_visible_to_client = 1",
        )?;
        let rows = q.query_map([client_id], |x| {
            let name: String = x.get(3)?;
            Ok(DocumentView {
                id: x.get(0)?,
                kind: "project".to_owned(),
                project_id: x.get(1)?,
                project_name: x.get(2)?,
                filename: name.clone(),
                original_filename: name,
                file_size: x.get(4)?,
                mime_type: x.get(5)?,
                uploaded_at: x.get(6)?,
            })
        })?;
        for row in rows {
            out.push(row?);
        }
    }
    out.sort_by_key(|a| std::cmp::Reverse(a.uploaded_at));
    Ok(out)
}

// ---------------------------------------------------------------------------
// Issues
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, TS)]
pub struct PortalIssue {
    pub id: i64,
    pub client_id: i64,
    pub project_id: Option<i64>,
    pub project_name: Option<String>,
    pub task_id: Option<i64>,
    pub task_name: Option<String>,
    pub title: String,
    pub description: Option<String>,
    pub status: String,
    pub status_display: String,
    pub priority: String,
    pub priority_display: String,
    pub submitted_by_client: bool,
    pub client_submitter_name: Option<String>,
    pub client_submitter_email: Option<String>,
    pub created_at: Instant,
    pub updated_at: Instant,
    pub resolved_at: Option<Instant>,
}

fn read_portal_issue(x: &Row) -> twb_core::rusqlite::Result<PortalIssue> {
    let status: String = x.get(8)?;
    let priority: String = x.get(9)?;
    Ok(PortalIssue {
        id: x.get(0)?,
        client_id: x.get(1)?,
        project_id: x.get(2)?,
        project_name: x.get(3)?,
        task_id: x.get(4)?,
        task_name: x.get(5)?,
        title: x.get(6)?,
        description: x.get(7)?,
        status_display: twb_issues::rules::status_display(&status),
        priority_display: twb_issues::rules::priority_display(&priority),
        status,
        priority,
        submitted_by_client: x.get(10)?,
        client_submitter_name: x.get(11)?,
        client_submitter_email: x.get(12)?,
        created_at: x.get(13)?,
        updated_at: x.get(14)?,
        resolved_at: x.get(15)?,
    })
}

const ISSUE_SELECT: &str =
    "SELECT i.id, i.client_id, i.project_id, p.name, i.task_id, k.name, i.title,
    i.description, i.status, i.priority, i.submitted_by_client, i.client_submitter_name,
    i.client_submitter_email, i.created_at, i.updated_at, i.resolved_at
  FROM issues i LEFT JOIN projects p ON p.id = i.project_id LEFT JOIN tasks k ON k.id = i.task_id";

pub fn issues_of_client(
    r: &Connection,
    client_id: i64,
    status: Option<&str>,
) -> Result<Vec<PortalIssue>> {
    let sql = match status.filter(|s| !s.is_empty() && *s != "all") {
        Some(_) => format!(
            "{ISSUE_SELECT} WHERE i.client_id = ?1 AND i.status = ?2 ORDER BY i.priority DESC, i.created_at DESC, i.id DESC"
        ),
        None => format!(
            "{ISSUE_SELECT} WHERE i.client_id = ?1 ORDER BY i.priority DESC, i.created_at DESC, i.id DESC"
        ),
    };
    let mut q = r.prepare(&sql)?;
    let rows = match status.filter(|s| !s.is_empty() && *s != "all") {
        Some(status) => q.query_map(params![client_id, status], read_portal_issue)?,
        None => q.query_map([client_id], read_portal_issue)?,
    };
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

pub fn issue_of_client(r: &Connection, client_id: i64, issue_id: i64) -> Result<PortalIssue> {
    r.query_row(
        &format!("{ISSUE_SELECT} WHERE i.id = ?1 AND i.client_id = ?2"),
        [issue_id, client_id],
        read_portal_issue,
    )
    .optional()?
    .ok_or_else(|| Error::not_found("Issue not found."))
}

// ---------------------------------------------------------------------------
// Comments on a project
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, TS)]
pub struct CommentView {
    pub id: i64,
    pub content: String,
    pub created_at: Instant,
    pub is_client_comment: bool,
    pub author_name: Option<String>,
}

pub fn project_comments(r: &Connection, project_id: i64) -> Result<Vec<CommentView>> {
    let mut q = r.prepare(
        "SELECT c.id, c.content, c.created_at, c.is_client_comment,
                coalesce(nullif(trim(u.full_name), ''), nullif(trim(u.username), '')),
                nullif(trim(coalesce(cc.first_name, '') || ' ' || coalesce(cc.last_name, '')), '')
         FROM comments c
         LEFT JOIN users u ON u.id = c.user_id
         LEFT JOIN contacts cc ON cc.id = c.client_contact_id
         WHERE c.project_id = ?1 AND (c.is_internal = 0 OR c.is_client_comment = 1)
         ORDER BY c.created_at DESC, c.id DESC",
    )?;
    let rows = q.query_map([project_id], |x| {
        let user: Option<String> = x.get(4)?;
        let contact: Option<String> = x.get(5)?;
        Ok(CommentView {
            id: x.get(0)?,
            content: x.get(1)?,
            created_at: x.get(2)?,
            is_client_comment: x.get(3)?,
            author_name: contact.or(user),
        })
    })?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

/// Adds a comment of the client on its project (the old portal comment route).
pub fn add_project_comment(
    tx: &Tx,
    client_id: i64,
    project_id: i64,
    content: &str,
) -> Result<CommentView> {
    let (_, project_name) = project_of_client(tx, client_id, project_id)?;
    let content = content.trim();
    if content.is_empty() {
        return Err(Error::field("comment", "Comment cannot be empty."));
    }
    let contact = resolve_portal_contact(tx, client_id)?
        .ok_or_else(|| Error::conflict("Unable to post comment. Please contact support."))?;
    let now = tx.now();
    tx.execute(
        "INSERT INTO comments (content, project_id, client_contact_id, is_internal, is_client_comment,
             created_at, updated_at) VALUES (?1, ?2, ?3, 0, 1, ?4, ?4)",
        params![content, project_id, contact.id, now],
    )?;
    let id = tx.last_insert_rowid();
    tx.log(
        Change::created("comment", id, &project_name)
            .describe(format!("Added a comment on project \"{project_name}\"")),
    )?;
    Ok(CommentView {
        id,
        content: content.to_owned(),
        created_at: now,
        is_client_comment: true,
        author_name: Some(contact.full_name.clone()),
    })
}

// ---------------------------------------------------------------------------
// Activity feed
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, TS)]
pub struct FeedItem {
    pub feed_type: String,
    pub created_at: Instant,
    pub description: String,
    pub action: String,
    pub project_name: Option<String>,
    pub project_id: Option<i64>,
    pub link_url: String,
    pub user_display_name: Option<String>,
    pub entity_type: String,
    pub entity_id: i64,
}

/// `get_client_activity_feed`: activities on the client's projects and time entries, and its
/// non-internal comments, newest first.
pub fn activity_feed(
    r: &Connection,
    client_id: i64,
    limit: i64,
    since: Option<Instant>,
) -> Result<Vec<FeedItem>> {
    let limit = limit.clamp(1, 200);
    let project_ids: Vec<i64> = {
        let mut q = r.prepare("SELECT id FROM projects WHERE client_id = ?1")?;
        let rows = q.query_map([client_id], |x| x.get(0))?;
        rows.collect::<twb_core::rusqlite::Result<_>>()?
    };
    if project_ids.is_empty() {
        return Ok(Vec::new());
    }
    let list = project_ids
        .iter()
        .map(i64::to_string)
        .collect::<Vec<_>>()
        .join(", ");
    let project_names: BTreeMap<i64, String> = {
        let mut q = r.prepare("SELECT id, name FROM projects WHERE client_id = ?1")?;
        let rows = q.query_map([client_id], |x| {
            Ok((x.get::<_, i64>(0)?, x.get::<_, String>(1)?))
        })?;
        let mut map = BTreeMap::new();
        for row in rows {
            let (id, name) = row?;
            map.insert(id, name);
        }
        map
    };
    let mut items: Vec<FeedItem> = Vec::new();
    {
        let sql = format!(
            "SELECT a.id, a.created_at, a.description, a.action, a.entity_type, a.entity_id,
                    coalesce(nullif(trim(u.full_name), ''), u.username)
             FROM activities a LEFT JOIN users u ON u.id = a.user_id
             WHERE a.entity_type = 'project' AND a.entity_id IN ({list})
             ORDER BY a.created_at DESC LIMIT ?"
        );
        let mut q = r.prepare(&sql)?;
        let rows = q.query_map([limit * 2], |x| {
            let entity_id: i64 = x.get(5)?;
            let description: Option<String> = x.get(2)?;
            let action: String = x.get(3)?;
            Ok(FeedItem {
                feed_type: "activity".to_owned(),
                created_at: x.get(1)?,
                description: description.unwrap_or_else(|| format!("{action} project")),
                action,
                project_name: project_names.get(&entity_id).cloned(),
                project_id: Some(entity_id),
                link_url: "/client-portal/projects".to_owned(),
                user_display_name: x.get(6)?,
                entity_type: "project".to_owned(),
                entity_id,
            })
        })?;
        for row in rows {
            items.push(row?);
        }
    }
    {
        let sql = format!(
            "SELECT a.id, a.created_at, a.description, a.action, a.entity_id, t.project_id,
                    coalesce(nullif(trim(u.full_name), ''), u.username)
             FROM activities a
             JOIN time_entries t ON t.id = a.entity_id AND t.project_id IN ({list})
             LEFT JOIN users u ON u.id = a.user_id
             WHERE a.entity_type = 'time_entry'
             ORDER BY a.created_at DESC LIMIT ?"
        );
        let mut q = r.prepare(&sql)?;
        let rows = q.query_map([limit * 2], |x| {
            let project_id: Option<i64> = x.get(5)?;
            let description: Option<String> = x.get(2)?;
            let action: String = x.get(3)?;
            Ok(FeedItem {
                feed_type: "activity".to_owned(),
                created_at: x.get(1)?,
                description: description.unwrap_or_else(|| format!("{action} time entry")),
                action,
                project_name: project_id.and_then(|id| project_names.get(&id).cloned()),
                project_id,
                link_url: "/client-portal/time-entries".to_owned(),
                user_display_name: x.get(6)?,
                entity_type: "time_entry".to_owned(),
                entity_id: x.get(4)?,
            })
        })?;
        for row in rows {
            items.push(row?);
        }
    }
    {
        let sql = format!(
            "SELECT c.id, c.created_at, c.content, c.project_id,
                    coalesce(nullif(trim(u.full_name), ''), nullif(trim(u.username), '')),
                    nullif(trim(coalesce(cc.first_name, '') || ' ' || coalesce(cc.last_name, '')), '')
             FROM comments c
             LEFT JOIN users u ON u.id = c.user_id
             LEFT JOIN contacts cc ON cc.id = c.client_contact_id
             WHERE c.project_id IN ({list}) AND c.is_internal = 0
             ORDER BY c.created_at DESC LIMIT ?"
        );
        let mut q = r.prepare(&sql)?;
        let rows = q.query_map([limit * 2], |x| {
            let content: String = x.get(2)?;
            let project_id: Option<i64> = x.get(3)?;
            let user: Option<String> = x.get(4)?;
            let contact: Option<String> = x.get(5)?;
            let cut: String = if content.chars().count() > 200 {
                format!("{}…", content.chars().take(200).collect::<String>())
            } else {
                content
            };
            Ok(FeedItem {
                feed_type: "comment".to_owned(),
                created_at: x.get(1)?,
                description: cut,
                action: "commented".to_owned(),
                project_name: project_id.and_then(|id| project_names.get(&id).cloned()),
                project_id,
                link_url: match project_id {
                    Some(pid) => format!("/client-portal/projects/{pid}/comments"),
                    None => "/client-portal/projects".to_owned(),
                },
                user_display_name: contact.or(user),
                entity_type: "comment".to_owned(),
                entity_id: x.get(0)?,
            })
        })?;
        for row in rows {
            items.push(row?);
        }
    }
    if let Some(since) = since {
        items.retain(|item| item.created_at >= since);
    }
    items.sort_by_key(|a| std::cmp::Reverse(a.created_at));
    items.truncate(limit as usize);
    Ok(items)
}

// ---------------------------------------------------------------------------
// Reports
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, TS)]
pub struct ReportProject {
    pub id: i64,
    pub name: String,
    pub status: String,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct ReportProjectHours {
    pub project: ReportProject,
    pub hours: Dec4,
    pub billable_hours: Dec4,
    pub estimated_hours: Option<Dec4>,
    pub budget_amount: Option<Dec4>,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct InvoiceSummary {
    pub total: Dec4,
    pub paid: Dec4,
    pub unpaid: Dec4,
    pub overdue: Dec4,
    pub currency: String,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct TaskProjectSummary {
    pub project_id: i64,
    pub by_status: BTreeMap<String, i64>,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct TaskSummary {
    pub by_status: BTreeMap<String, i64>,
    pub total: i64,
    pub by_project: Vec<TaskProjectSummary>,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct TimeByDate {
    pub date: Date,
    pub hours: Dec4,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct ReportEntry {
    pub id: i64,
    pub start_time: Instant,
    pub project_name: Option<String>,
    pub duration_seconds: i64,
    pub duration_hours: Dec4,
    pub user_name: Option<String>,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct ReportData {
    pub total_hours: Dec4,
    pub project_hours: Vec<ReportProjectHours>,
    pub invoice_summary: InvoiceSummary,
    pub task_summary: TaskSummary,
    pub time_by_date: Vec<TimeByDate>,
    pub recent_entries: Vec<ReportEntry>,
    pub date_range_days: i64,
    pub currency: String,
}

/// `build_report_data` of the old client report service (app/services/client_report_service.py).
pub fn report_data(r: &Reader, client_id: i64, days: i64) -> Result<ReportData> {
    let days = days.clamp(1, 365);
    let entries = web_entries(r, client_id, None, None, None)?;
    let invoices = invoices_of_client(r, client_id)?;
    let total_hours = hours_of(entries.iter().map(|e| e.duration_seconds).sum())?;
    type ProjectRow = (i64, String, String, Option<Dec4>, Option<Dec4>);
    let project_rows: Vec<ProjectRow> = {
        let mut q = r.prepare(
            "SELECT id, name, status, estimated_hours, budget_amount FROM projects
             WHERE client_id = ?1 AND status = 'active' ORDER BY name, id",
        )?;
        let rows = q.query_map([client_id], |x| {
            Ok((x.get(0)?, x.get(1)?, x.get(2)?, x.get(3)?, x.get(4)?))
        })?;
        rows.collect::<twb_core::rusqlite::Result<_>>()?
    };
    let mut sums: BTreeMap<i64, (Dec4, Dec4, i64)> = BTreeMap::new();
    for entry in &entries {
        if let Some(pid) = entry.project_id {
            let slot = sums.entry(pid).or_insert((Dec4::ZERO, Dec4::ZERO, 0));
            let hours = entry.duration_hours;
            slot.0 = slot.0.add(hours)?;
            if entry.billable {
                slot.1 = slot.1.add(hours)?;
            }
            slot.2 += entry.duration_seconds;
        }
    }
    let mut project_hours = Vec::new();
    for (id, name, status, estimated_hours, budget_amount) in project_rows {
        let (hours, billable_hours, seconds) =
            sums.get(&id)
                .copied()
                .unwrap_or((Dec4::ZERO, Dec4::ZERO, 0));
        let hours = if seconds == 0 { Dec4::ZERO } else { hours };
        project_hours.push(ReportProjectHours {
            project: ReportProject { id, name, status },
            hours,
            billable_hours,
            estimated_hours,
            budget_amount,
        });
    }
    let currency = invoices
        .first()
        .map(|i| i.currency_code.clone())
        .unwrap_or_else(|| r.setting("currency").unwrap_or_else(|_| "EUR".to_owned()));
    let invoice_summary = InvoiceSummary {
        total: Dec4::sum(invoices.iter().map(|i| i.total_amount))?,
        paid: Dec4::sum(
            invoices
                .iter()
                .filter(|i| i.payment_status == "fully_paid" || i.payment_status == "overpaid")
                .map(|i| i.total_amount),
        )?,
        unpaid: Dec4::sum(
            invoices
                .iter()
                .filter(|i| i.payment_status == "unpaid" || i.payment_status == "partially_paid")
                .map(|i| i.outstanding_amount),
        )?,
        overdue: Dec4::sum(
            invoices
                .iter()
                .filter(|i| i.is_overdue)
                .map(|i| i.outstanding_amount),
        )?,
        currency: currency.clone(),
    };
    let project_ids: Vec<i64> = project_hours.iter().map(|p| p.project.id).collect();
    let mut task_summary = TaskSummary {
        by_status: BTreeMap::new(),
        total: 0,
        by_project: Vec::new(),
    };
    if !project_ids.is_empty() {
        let list = project_ids
            .iter()
            .map(i64::to_string)
            .collect::<Vec<_>>()
            .join(", ");
        let mut q = r.prepare(&format!(
            "SELECT project_id, coalesce(nullif(status, ''), 'todo') FROM tasks WHERE project_id IN ({list})"
        ))?;
        let rows = q.query_map([], |x| Ok((x.get::<_, i64>(0)?, x.get::<_, String>(1)?)))?;
        let mut by_project: BTreeMap<i64, BTreeMap<String, i64>> = BTreeMap::new();
        for row in rows {
            let (pid, status) = row?;
            *task_summary.by_status.entry(status.clone()).or_insert(0) += 1;
            *by_project
                .entry(pid)
                .or_default()
                .entry(status)
                .or_insert(0) += 1;
            task_summary.total += 1;
        }
        task_summary.by_project = by_project
            .into_iter()
            .map(|(project_id, by_status)| TaskProjectSummary {
                project_id,
                by_status,
            })
            .collect();
    }
    let now = r.now();
    let cutoff = now.add_seconds(-days * 86_400);
    let mut by_date: BTreeMap<Date, Dec4> = BTreeMap::new();
    for entry in &entries {
        if entry.start_time >= cutoff {
            let slot = by_date.entry(entry.work_date).or_insert(Dec4::ZERO);
            *slot = slot.add(entry.duration_hours)?;
        }
    }
    let mut time_by_date: Vec<TimeByDate> = by_date
        .into_iter()
        .map(|(date, hours)| TimeByDate { date, hours })
        .collect();
    time_by_date.sort_by_key(|a| std::cmp::Reverse(a.date));
    time_by_date.truncate(31);
    let cutoff30 = now.add_seconds(-30 * 86_400);
    let recent_entries: Vec<ReportEntry> = entries
        .iter()
        .filter(|e| e.start_time >= cutoff30)
        .map(|e| ReportEntry {
            id: e.id,
            start_time: e.start_time,
            project_name: e.project_name.clone(),
            duration_seconds: e.duration_seconds,
            duration_hours: e.duration_hours,
            user_name: e.user_name.clone(),
        })
        .collect();
    Ok(ReportData {
        total_hours,
        project_hours,
        invoice_summary,
        task_summary,
        time_by_date,
        recent_entries,
        date_range_days: days,
        currency,
    })
}

// ---------------------------------------------------------------------------
// Surveys
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, TS)]
pub struct SurveyView {
    pub id: i64,
    pub client_id: i64,
    pub project_id: Option<i64>,
    pub invoice_id: Option<i64>,
    pub trigger: String,
    pub token: String,
    pub nps_score: Option<i64>,
    pub comment: Option<String>,
    pub sent_at: Instant,
    pub responded_at: Option<Instant>,
    pub expires_at: Option<Instant>,
    pub is_completed: bool,
    pub is_expired: bool,
}

const SURVEY_COLS: &str =
    "id, client_id, project_id, invoice_id, trigger, token, nps_score, comment,
    sent_at, responded_at, expires_at, created_at, updated_at";

fn read_survey(x: &Row, now: Instant) -> twb_core::rusqlite::Result<SurveyView> {
    let expires_at: Option<Instant> = x.get(10)?;
    let responded_at: Option<Instant> = x.get(9)?;
    Ok(SurveyView {
        id: x.get(0)?,
        client_id: x.get(1)?,
        project_id: x.get(2)?,
        invoice_id: x.get(3)?,
        trigger: x.get(4)?,
        token: x.get(5)?,
        nps_score: x.get(6)?,
        comment: x.get(7)?,
        sent_at: x.get(8)?,
        responded_at,
        expires_at,
        is_completed: responded_at.is_some(),
        is_expired: expires_at.is_some_and(|e| e < now),
    })
}

pub fn survey_by_token(r: &Reader, token: &str) -> Result<Option<SurveyView>> {
    let now = r.now();
    Ok(r.query_row(
        &format!("SELECT {SURVEY_COLS} FROM client_surveys WHERE token = ?1"),
        [token],
        |x| read_survey(x, now),
    )
    .optional()?)
}

pub fn submit_survey(
    tx: &Tx,
    token: &str,
    score: i64,
    comment: Option<&str>,
) -> Result<SurveyView> {
    if !(0..=10).contains(&score) {
        return Err(Error::field(
            "nps_score",
            "NPS score must be between 0 and 10",
        ));
    }
    let now = tx.now();
    let survey = tx
        .query_row(
            &format!("SELECT {SURVEY_COLS} FROM client_surveys WHERE token = ?1"),
            [token],
            |x| read_survey(x, now),
        )
        .optional()?
        .ok_or_else(|| Error::not_found("Survey not found"))?;
    if survey.is_completed || survey.is_expired {
        return Ok(survey);
    }
    let comment = rules::clean(comment);
    tx.execute(
        "UPDATE client_surveys SET nps_score = ?1, comment = ?2, responded_at = ?3, updated_at = ?3 WHERE id = ?4",
        params![score, comment, now, survey.id],
    )?;
    tx.log(
        Change::updated("client_survey", survey.id, &survey.trigger)
            .after(&json!({"nps_score": score})),
    )?;
    tx.query_row(
        &format!("SELECT {SURVEY_COLS} FROM client_surveys WHERE id = ?1"),
        [survey.id],
        |x| read_survey(x, now),
    )
    .map_err(Into::into)
}

/// `ClientSurveyService.create_and_send` for a paid bill or a closed project.
/// Returns the id of the survey; an open one for the same trigger and row is reused.
pub fn create_survey(
    tx: &Tx,
    client_id: i64,
    trigger: &str,
    project_id: Option<i64>,
    invoice_id: Option<i64>,
    recipient_email: Option<&str>,
) -> Result<Option<i64>> {
    let now = tx.now();
    let existing: Option<(i64, Option<Instant>)> = tx
        .query_row(
            "SELECT id, expires_at FROM client_surveys
             WHERE client_id = ?1 AND trigger = ?2 AND project_id IS ?3 AND invoice_id IS ?4
               AND responded_at IS NULL ORDER BY id DESC LIMIT 1",
            params![client_id, trigger, project_id, invoice_id],
            |x| Ok((x.get(0)?, x.get(1)?)),
        )
        .optional()?;
    if let Some((id, expires)) = existing
        && expires.is_none_or(|e| e >= now)
    {
        return Ok(Some(id));
    }
    let client_name: Option<String> = tx
        .query_row("SELECT name FROM clients WHERE id = ?1", [client_id], |x| {
            x.get(0)
        })
        .optional()?;
    let Some(client_name) = client_name else {
        return Ok(None);
    };
    let token = twb_core::auth::random_token();
    let expires = now.add_seconds(30 * 86_400);
    tx.execute(
        "INSERT INTO client_surveys (client_id, project_id, invoice_id, trigger, token, sent_at,
             expires_at, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?6, ?6)",
        params![
            client_id, project_id, invoice_id, trigger, token, now, expires
        ],
    )?;
    let id = tx.last_insert_rowid();
    tx.log(Change::created("client_survey", id, trigger))?;
    let mut emails: Vec<String> = Vec::new();
    if let Some(email) = recipient_email.map(str::trim).filter(|e| !e.is_empty()) {
        emails.push(email.to_owned());
    } else {
        if let Some(email) = tx
            .query_row(
                "SELECT email FROM clients WHERE id = ?1",
                [client_id],
                |x| x.get::<_, Option<String>>(0),
            )
            .optional()?
            .flatten()
            .map(|e| e.trim().to_owned())
            .filter(|e| !e.is_empty())
        {
            emails.push(email);
        }
        let mut q = tx.prepare(
            "SELECT email FROM contacts WHERE client_id = ?1 AND is_active = 1 ORDER BY id LIMIT 10",
        )?;
        let rows = q.query_map([client_id], |x| x.get::<_, Option<String>>(0))?;
        for row in rows {
            if let Some(email) = row?.map(|e| e.trim().to_owned()).filter(|e| !e.is_empty())
                && !emails.contains(&email)
            {
                emails.push(email);
            }
        }
    }
    let base: String = tx.setting("app_base_url")?;
    let base = base.trim().trim_end_matches('/');
    let survey_url = if base.is_empty() {
        format!("/client-portal/survey/{token}")
    } else {
        format!("{base}/client-portal/survey/{token}")
    };
    let subject = "How did we do? Quick feedback";
    let text = format!(
        "Hi {client_name},\n\nWe would love to know how we did. Please take 30 seconds to rate your experience (0 = not likely, 10 = extremely likely).\n\nLeave feedback: {survey_url}\n\nThis is an automated message from Time Will Bill.\n"
    );
    let html = format!(
        "<!DOCTYPE html><html><head><meta charset=\"UTF-8\"><title>How did we do?</title></head><body style=\"font-family: Arial, sans-serif; line-height: 1.6; color: #333; max-width: 600px; margin: 0 auto; padding: 20px;\"><div style=\"background-color: #f4f4f4; padding: 20px; border-radius: 5px; margin-bottom: 20px;\"><h1 style=\"color: #2c3e50; margin-top: 0;\">Quick feedback</h1></div><div style=\"background-color: #fff; padding: 20px; border-radius: 5px; border: 1px solid #ddd;\"><p>Hi {},</p><p>We would love to know how we did. Please take 30 seconds to rate your experience (0 = not likely, 10 = extremely likely).</p><div style=\"margin-top: 20px;\"><a href=\"{}\" style=\"display:inline-block;background-color:#3498db;color:#fff;padding:10px 20px;text-decoration:none;border-radius:5px;\">Leave feedback</a></div></div><div style=\"margin-top: 20px; padding-top: 20px; border-top: 1px solid #ddd; font-size: 12px; color: #777;\"><p>This is an automated message from Time Will Bill.</p></div></body></html>",
        html_escape(&client_name),
        html_escape(&survey_url)
    );
    for email in emails {
        let mut mail = Mail::to(email, subject, text.clone());
        mail.html = Some(html.clone());
        if mail.check().is_ok() {
            tx.mail(&mail)?;
        }
    }
    Ok(Some(id))
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct SurveyAdminRow {
    pub id: i64,
    pub client_id: i64,
    pub client_name: Option<String>,
    pub project_id: Option<i64>,
    pub invoice_id: Option<i64>,
    pub trigger: String,
    pub nps_score: Option<i64>,
    pub comment: Option<String>,
    pub sent_at: Instant,
    pub responded_at: Option<Instant>,
    pub expires_at: Option<Instant>,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct SurveyAdminStats {
    pub responses: i64,
    pub avg_score: Option<Dec4>,
    pub nps: Option<i64>,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct SurveyAdminReply {
    pub surveys: Vec<SurveyAdminRow>,
    pub stats: SurveyAdminStats,
}

/// The admin page of client feedback (old `/admin/client-surveys`).
pub fn admin_surveys(r: &Connection) -> Result<SurveyAdminReply> {
    let mut q = r.prepare(
        "SELECT s.id, s.client_id, c.name, s.project_id, s.invoice_id, s.trigger, s.nps_score,
                s.comment, s.sent_at, s.responded_at, s.expires_at
         FROM client_surveys s LEFT JOIN clients c ON c.id = s.client_id
         ORDER BY s.sent_at DESC, s.id DESC LIMIT 200",
    )?;
    let rows = q.query_map([], |x| {
        Ok(SurveyAdminRow {
            id: x.get(0)?,
            client_id: x.get(1)?,
            client_name: x.get(2)?,
            project_id: x.get(3)?,
            invoice_id: x.get(4)?,
            trigger: x.get(5)?,
            nps_score: x.get(6)?,
            comment: x.get(7)?,
            sent_at: x.get(8)?,
            responded_at: x.get(9)?,
            expires_at: x.get(10)?,
        })
    })?;
    let surveys: Vec<SurveyAdminRow> = rows.collect::<twb_core::rusqlite::Result<_>>()?;
    let scores: Vec<i64> = surveys.iter().filter_map(|s| s.nps_score).collect();
    let responses = scores.len() as i64;
    let stats = if responses == 0 {
        SurveyAdminStats {
            responses: 0,
            avg_score: None,
            nps: None,
        }
    } else {
        let sum: i64 = scores.iter().sum();
        let avg = Dec4::from_int(sum)?.div_to(Dec4::from_int(responses)?, 1)?;
        let promoters = scores.iter().filter(|s| **s >= 9).count() as i64;
        let detractors = scores.iter().filter(|s| **s <= 6).count() as i64;
        let diff = promoters - detractors;
        // Half away from zero, as Python's round.
        let scaled = diff * 100;
        let nps = if scaled >= 0 {
            (scaled + responses / 2) / responses
        } else {
            (scaled - responses / 2) / responses
        };
        SurveyAdminStats {
            responses,
            avg_score: Some(avg),
            nps: Some(nps),
        }
    };
    Ok(SurveyAdminReply { surveys, stats })
}

// ---------------------------------------------------------------------------
// Profile and dashboard
// ---------------------------------------------------------------------------

/// How the portal prints money, dates and hours: the office settings (no user settings row for a client).
#[derive(Debug, Clone, Serialize, TS)]
pub struct PortalSettings {
    pub office_name: String,
    pub currency: String,
    pub timezone: String,
    pub date_format: String,
    pub time_format: String,
    pub week_start_day: i64,
    pub hours_format: String,
    pub language: String,
}

pub fn portal_settings(r: &Reader) -> PortalSettings {
    let language = if r.registry().settings.contains_key("default_locale") {
        let value = r
            .setting::<String>("default_locale")
            .unwrap_or_else(|_| String::new());
        if value.trim().is_empty() {
            "en".to_owned()
        } else {
            value
        }
    } else {
        "en".to_owned()
    };
    PortalSettings {
        office_name: r
            .setting::<String>("company_name")
            .unwrap_or_else(|_| String::new()),
        currency: r
            .setting::<String>("currency")
            .unwrap_or_else(|_| "EUR".to_owned()),
        timezone: r
            .setting::<String>("timezone")
            .unwrap_or_else(|_| "UTC".to_owned()),
        date_format: r
            .setting::<String>("date_format")
            .unwrap_or_else(|_| "YYYY-MM-DD".to_owned()),
        time_format: r
            .setting::<String>("time_format")
            .unwrap_or_else(|_| "24h".to_owned()),
        week_start_day: 1,
        hours_format: "decimal".to_owned(),
        language,
    }
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct PortalProfile {
    pub client: ClientInfo,
    pub customization: Customization,
    pub css_variables: String,
    pub settings: PortalSettings,
    pub unread_notifications: i64,
    pub pending_approvals: i64,
    pub unread_messages: i64,
    pub links: Vec<PortalLink>,
    pub widgets: DashboardPrefs,
}

pub fn profile(r: &Reader, client_id: i64, user_id: Option<i64>) -> Result<PortalProfile> {
    let client = client_info(r, client_id)?;
    let customization = customization_or_default(r, client_id)?;
    let css = rules::css_variables(
        customization.primary_color.as_deref(),
        customization.secondary_color.as_deref(),
        customization.accent_color.as_deref(),
        customization.font_family.as_deref(),
        customization.heading_font.as_deref(),
    );
    let links = twb_clients::helpers::rendered_links(r, client_id)?
        .into_iter()
        .map(|l| PortalLink {
            id: l.id,
            name: l.name,
            url: l.url,
            icon: l.icon,
            description: l.description,
        })
        .collect();
    Ok(PortalProfile {
        client,
        customization,
        css_variables: css,
        settings: portal_settings(r),
        unread_notifications: unread_notifications(r, client_id)?,
        pending_approvals: pending_count(r, client_id)?,
        unread_messages: unread_for_client(r, client_id)?,
        links,
        widgets: effective_widgets(r, client_id, user_id)?,
    })
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct ProjectHours {
    pub project_id: i64,
    pub project_name: String,
    pub hours: Dec4,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct Dashboard {
    pub client: ClientInfo,
    pub customization: Customization,
    pub css_variables: String,
    pub total_projects: i64,
    pub total_invoices: i64,
    pub total_time_entries: i64,
    pub total_hours: Dec4,
    pub total_invoice_amount: Dec4,
    pub paid_invoice_amount: Dec4,
    pub unpaid_invoice_amount: Dec4,
    pub display_currency: String,
    pub projects: Vec<PortalProject>,
    pub invoices: Vec<PortalInvoice>,
    pub time_entries: Vec<PortalTimeEntry>,
    pub recent_time_entries: Vec<PortalTimeEntry>,
    pub project_hours: Vec<ProjectHours>,
    pub pending_approvals_count: i64,
    pub unread_notifications_count: i64,
    pub unread_messages_count: i64,
    pub widgets: DashboardPrefs,
}

pub fn dashboard(r: &Reader, client_id: i64, user_id: Option<i64>) -> Result<Dashboard> {
    let client = client_info(r, client_id)?;
    let customization = customization_or_default(r, client_id)?;
    let css = rules::css_variables(
        customization.primary_color.as_deref(),
        customization.secondary_color.as_deref(),
        customization.accent_color.as_deref(),
        customization.font_family.as_deref(),
        customization.heading_font.as_deref(),
    );
    let projects = portal_projects(r, client_id)?;
    let invoices = invoices_of_client(r, client_id)?;
    let entries = web_entries(r, client_id, None, None, None)?;
    let total_hours = hours_of(entries.iter().map(|e| e.duration_seconds).sum())?;
    let total_invoice_amount = Dec4::sum(invoices.iter().map(|i| i.total_amount))?;
    let paid_invoice_amount = Dec4::sum(
        invoices
            .iter()
            .filter(|i| i.payment_status == "fully_paid" || i.payment_status == "overpaid")
            .map(|i| i.total_amount),
    )?;
    let unpaid_invoice_amount = Dec4::sum(
        invoices
            .iter()
            .filter(|i| i.payment_status == "unpaid" || i.payment_status == "partially_paid")
            .map(|i| i.outstanding_amount),
    )?;
    let currency = invoices
        .first()
        .map(|i| i.currency_code.clone())
        .unwrap_or_else(|| r.setting("currency").unwrap_or_else(|_| "EUR".to_owned()));
    let now = r.now();
    let cutoff = now.add_seconds(-30 * 86_400);
    let recent: Vec<PortalTimeEntry> = entries
        .iter()
        .filter(|e| e.start_time >= cutoff)
        .cloned()
        .collect();
    let mut grouped: BTreeMap<i64, (String, i64)> = BTreeMap::new();
    for entry in &entries {
        if let (Some(pid), Some(name)) = (entry.project_id, entry.project_name.as_ref()) {
            let slot = grouped.entry(pid).or_insert_with(|| (name.clone(), 0));
            slot.1 += entry.duration_seconds;
        }
    }
    let project_hours = grouped
        .into_iter()
        .map(|(pid, (name, seconds))| {
            Ok(ProjectHours {
                project_id: pid,
                project_name: name,
                hours: hours_of(seconds)?,
            })
        })
        .collect::<Result<Vec<_>>>()?;
    let widgets = effective_widgets(r, client_id, user_id)?;
    Ok(Dashboard {
        client,
        customization,
        css_variables: css,
        total_projects: projects.len() as i64,
        total_invoices: invoices.len() as i64,
        total_time_entries: entries.len() as i64,
        total_hours,
        total_invoice_amount,
        paid_invoice_amount,
        unpaid_invoice_amount,
        display_currency: currency,
        projects,
        invoices,
        time_entries: entries,
        recent_time_entries: recent,
        project_hours,
        pending_approvals_count: pending_count(r, client_id)?,
        unread_notifications_count: unread_notifications(r, client_id)?,
        unread_messages_count: unread_for_client(r, client_id)?,
        widgets,
    })
}

/// Used by the old `ClientMessageService` conversion helper (kept for tests).
pub fn to_message_view(m: twb_clients::store::ClientMessage) -> MessageView {
    from_client_message(m)
}
