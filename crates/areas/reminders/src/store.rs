//! Reminder policies, the levels of a policy, the reminder schedule of a bill, and the work of the
//! two jobs: overdue notices (old `check_overdue_invoices`) and due reminder mails with late fees
//! (old `invoice_reminder_service`).

use serde::Serialize;
use serde_json::{Value, json};
use ts_rs::TS;
use twb_core::mail::Attachment;
use twb_core::rusqlite::{OptionalExtension, Row, params};
use twb_core::{App, Change, Date, Dec4, Error, Instant, Reader, Result, Tx};

use crate::rules;

/// One level of a reminder policy.
#[derive(Debug, Clone, Serialize, TS)]
pub struct PolicyLevel {
    pub id: i64,
    pub policy_id: i64,
    /// Negative: before the due date. Positive: after it.
    pub days_offset: i64,
    pub template_name: Option<String>,
    /// `fixed`, `percent_annual`, or none.
    pub late_fee_type: Option<String>,
    pub late_fee_value: Option<Dec4>,
    pub sort_order: i64,
    pub active: bool,
}

/// A named set of reminder levels.
#[derive(Debug, Clone, Serialize, TS)]
pub struct Policy {
    pub id: i64,
    pub name: String,
    pub active: bool,
    pub is_default: bool,
    pub created_at: Instant,
    pub updated_at: Instant,
    pub levels: Vec<PolicyLevel>,
}

fn read_level(x: &Row) -> twb_core::rusqlite::Result<PolicyLevel> {
    Ok(PolicyLevel {
        id: x.get(0)?,
        policy_id: x.get(1)?,
        days_offset: x.get(2)?,
        template_name: x.get(3)?,
        late_fee_type: x.get(4)?,
        late_fee_value: x.get(5)?,
        sort_order: x.get(6)?,
        active: x.get(7)?,
    })
}

const LEVEL_COLUMNS: &str =
    "id, policy_id, days_offset, template_name, late_fee_type, late_fee_value, sort_order, active";

pub fn levels_of(r: &Reader, policy_id: i64) -> Result<Vec<PolicyLevel>> {
    let mut q = r.prepare(&format!(
        "SELECT {LEVEL_COLUMNS} FROM reminder_policy_levels WHERE policy_id = ?1 ORDER BY sort_order, id"
    ))?;
    let rows = q.query_map([policy_id], read_level)?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

fn policy_row(x: &Row) -> twb_core::rusqlite::Result<(i64, String, bool, bool, Instant, Instant)> {
    Ok((
        x.get(0)?,
        x.get(1)?,
        x.get(2)?,
        x.get(3)?,
        x.get(4)?,
        x.get(5)?,
    ))
}

fn with_levels(r: &Reader, row: (i64, String, bool, bool, Instant, Instant)) -> Result<Policy> {
    let (id, name, active, is_default, created_at, updated_at) = row;
    let levels = levels_of(r, id)?;
    Ok(Policy {
        id,
        name,
        active,
        is_default,
        created_at,
        updated_at,
        levels,
    })
}

fn find_policy(c: &Reader, id: i64) -> Result<Option<Policy>> {
    let row = c
        .query_row(
            "SELECT id, name, active, is_default, created_at, updated_at FROM reminder_policies WHERE id = ?1",
            [id],
            policy_row,
        )
        .optional()?;
    match row {
        Some(row) => Ok(Some(with_levels(c, row)?)),
        None => Ok(None),
    }
}

pub fn get_policy(r: &Reader, id: i64) -> Result<Policy> {
    find_policy(r, id)?.ok_or_else(|| Error::not_found("Reminder policy not found"))
}

/// Every policy, the default first, then by name (old list order).
pub fn list_policies(r: &Reader) -> Result<Vec<Policy>> {
    let rows: Vec<(i64, String, bool, bool, Instant, Instant)> = {
        let mut q = r.prepare(
            "SELECT id, name, active, is_default, created_at, updated_at FROM reminder_policies
             ORDER BY is_default DESC, name, id",
        )?;
        let rows = q.query_map([], policy_row)?;
        rows.collect::<twb_core::rusqlite::Result<_>>()?
    };
    rows.into_iter().map(|row| with_levels(r, row)).collect()
}

/// The first active default policy, or none.
pub fn default_policy(r: &Reader) -> Result<Option<Policy>> {
    let id: Option<i64> = r
        .query_row(
            "SELECT id FROM reminder_policies WHERE is_default = 1 AND active = 1 ORDER BY id LIMIT 1",
            [],
            |x| x.get(0),
        )
        .optional()?;
    match id {
        Some(id) => find_policy(r, id),
        None => Ok(None),
    }
}

fn active_policy(c: &Reader, id: i64) -> Result<Option<Policy>> {
    let found = find_policy(c, id)?;
    Ok(found.filter(|policy| policy.active))
}

/// The policy of a bill: its own, else its client's, else the system default (old `resolve_policy`).
pub fn resolve_policy(r: &Reader, invoice_id: i64) -> Result<Option<Policy>> {
    let row: Option<(Option<i64>, Option<i64>)> = r
        .query_row(
            "SELECT reminder_policy_id, client_id FROM invoices WHERE id = ?1",
            [invoice_id],
            |x| Ok((x.get(0)?, x.get(1)?)),
        )
        .optional()?;
    let Some((invoice_policy, client_id)) = row else {
        return Ok(None);
    };
    if let Some(id) = invoice_policy
        && let Some(policy) = active_policy(r, id)?
    {
        return Ok(Some(policy));
    }
    if let Some(client) = client_id {
        let client_policy: Option<i64> = r
            .query_row(
                "SELECT reminder_policy_id FROM clients WHERE id = ?1",
                [client],
                |x| x.get(0),
            )
            .optional()?
            .flatten();
        if let Some(id) = client_policy
            && let Some(policy) = active_policy(r, id)?
        {
            return Ok(Some(policy));
        }
    }
    default_policy(r)
}

// ---------------------------------------------------------------------------
// Input of the policy doors
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
struct NewLevel {
    days_offset: i64,
    template_name: Option<String>,
    late_fee_type: Option<String>,
    late_fee_value: Option<Dec4>,
    sort_order: i64,
    active: bool,
}

fn clean_text(value: Option<&Value>) -> Option<String> {
    match value {
        Some(Value::String(text)) if !text.trim().is_empty() => Some(text.trim().to_owned()),
        Some(Value::Number(number)) => Some(number.to_string()),
        _ => None,
    }
}

fn bool_value(value: Option<&Value>, default: bool) -> Result<bool> {
    match value {
        None | Some(Value::Null) => Ok(default),
        Some(Value::Bool(flag)) => Ok(*flag),
        Some(Value::Number(n)) if n.as_i64() == Some(0) => Ok(false),
        Some(Value::Number(n)) if n.as_i64() == Some(1) => Ok(true),
        Some(Value::String(text)) => match text.trim().to_ascii_lowercase().as_str() {
            "1" | "on" | "true" | "yes" => Ok(true),
            "0" | "off" | "false" | "no" | "" => Ok(false),
            _ => Err(Error::invalid("Value must be true, false, 1, or 0")),
        },
        _ => Err(Error::invalid("Value must be true, false, 1, or 0")),
    }
}

fn whole_value(value: &Value) -> Option<i64> {
    match value {
        Value::Number(n) => n.as_i64().or_else(|| {
            n.as_f64()
                .filter(|f| f.fract() == 0.0 && *f >= i64::MIN as f64 && *f <= i64::MAX as f64)
                .map(|f| f as i64)
        }),
        Value::String(text) => text.trim().parse::<i64>().ok(),
        _ => None,
    }
}

fn dec_value(value: &Value) -> Option<Dec4> {
    match value {
        Value::Null => None,
        Value::String(text) => {
            let text = text.trim();
            if text.is_empty() {
                return None;
            }
            let text = if text.contains(',') && !text.contains('.') {
                text.replace(',', ".")
            } else {
                text.to_owned()
            };
            Dec4::parse(&text).ok()
        }
        Value::Number(_) => serde_json::from_value::<Dec4>(value.clone()).ok(),
        _ => None,
    }
}

fn parse_level_object(value: &Value) -> Result<Option<NewLevel>> {
    let Some(object) = value.as_object() else {
        return Err(Error::invalid("Each level must be an object."));
    };
    let Some(offset) = object.get("days_offset").and_then(whole_value) else {
        return Ok(None);
    };
    let template_name = clean_text(object.get("template_name"));
    let fee_type_text = clean_text(object.get("late_fee_type"));
    let late_fee_type = rules::clean_late_fee_type(fee_type_text.as_deref())?;
    let late_fee_value = object.get("late_fee_value").and_then(dec_value);
    let sort_order = object.get("sort_order").and_then(whole_value).unwrap_or(0);
    let active = bool_value(object.get("active"), true)?;
    Ok(Some(NewLevel {
        days_offset: offset,
        template_name,
        late_fee_type,
        late_fee_value,
        sort_order,
        active,
    }))
}

fn parse_legacy_levels(body: &Value) -> Result<Vec<NewLevel>> {
    let list = |keys: &[&str]| -> Vec<Value> {
        for key in keys {
            if let Some(Value::Array(items)) = body.get(*key) {
                return items.clone();
            }
        }
        Vec::new()
    };
    let offsets = list(&["level_days_offset[]", "level_days_offset"]);
    let templates = list(&["level_template_name[]", "level_template_name"]);
    let fee_types = list(&["level_late_fee_type[]", "level_late_fee_type"]);
    let fee_values = list(&["level_late_fee_value[]", "level_late_fee_value"]);
    let sort_orders = list(&["level_sort_order[]", "level_sort_order"]);
    let actives = list(&["level_active[]", "level_active"]);
    let mut out = Vec::new();
    for (idx, offset_value) in offsets.iter().enumerate() {
        let Some(offset) = whole_value(offset_value) else {
            continue;
        };
        let template_name = templates.get(idx).and_then(|v| clean_text(Some(v)));
        let fee_type = fee_types.get(idx).and_then(|v| clean_text(Some(v)));
        let late_fee_type = rules::clean_late_fee_type(fee_type.as_deref())?;
        let late_fee_value = fee_values.get(idx).and_then(dec_value);
        let sort_order = sort_orders
            .get(idx)
            .and_then(whole_value)
            .unwrap_or(idx as i64);
        let active = match actives.get(idx) {
            None => false,
            Some(value) => bool_value(Some(value), false)?,
        };
        out.push(NewLevel {
            days_offset: offset,
            template_name,
            late_fee_type,
            late_fee_value,
            sort_order,
            active,
        });
    }
    Ok(out)
}

/// The levels of a body, or `None` when the body says nothing about levels.
fn parse_levels(body: &Value) -> Result<Option<Vec<NewLevel>>> {
    if let Some(Value::Array(items)) = body.get("levels") {
        let mut out = Vec::new();
        for item in items {
            if let Some(level) = parse_level_object(item)? {
                out.push(level);
            }
        }
        return Ok(Some(out));
    }
    let legacy_keys = [
        "level_days_offset[]",
        "level_days_offset",
        "level_template_name[]",
        "level_late_fee_type[]",
        "level_late_fee_value[]",
        "level_sort_order[]",
        "level_active[]",
    ];
    if legacy_keys.iter().any(|key| body.get(*key).is_some()) {
        return parse_legacy_levels(body).map(Some);
    }
    Ok(None)
}

fn insert_levels(tx: &Tx, policy_id: i64, levels: &[NewLevel]) -> Result<()> {
    let now = tx.now();
    for level in levels {
        tx.execute(
            "INSERT INTO reminder_policy_levels (policy_id, days_offset, template_name, late_fee_type,
                 late_fee_value, sort_order, active, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?8)",
            params![
                policy_id,
                level.days_offset,
                level.template_name,
                level.late_fee_type,
                level.late_fee_value,
                level.sort_order,
                level.active,
                now
            ],
        )?;
    }
    Ok(())
}

fn clear_default(tx: &Tx, except: Option<i64>) -> Result<()> {
    tx.execute(
        "UPDATE reminder_policies SET is_default = 0, updated_at = ?1 WHERE is_default = 1 AND id IS NOT ?2",
        params![tx.now(), except],
    )?;
    Ok(())
}

pub fn create_policy(tx: &Tx, body: &Value) -> Result<Policy> {
    let name = clean_text(body.get("name"))
        .ok_or_else(|| Error::field("name", "Policy name is required."))?;
    let is_default = bool_value(body.get("is_default"), false)?;
    let active = bool_value(body.get("active"), true)?;
    let levels = parse_levels(body)?.unwrap_or_default();
    if is_default {
        clear_default(tx, None)?;
    }
    let now = tx.now();
    tx.execute(
        "INSERT INTO reminder_policies (name, active, is_default, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?4)",
        params![name, active, is_default, now],
    )?;
    let id = tx.last_insert_rowid();
    insert_levels(tx, id, &levels)?;
    let policy = get_policy(tx, id)?;
    tx.log(Change::created("reminder_policy", id, &policy.name).after(&policy))?;
    tx.event("reminder_policy.created", json!({ "id": id }))?;
    Ok(policy)
}

pub fn update_policy(tx: &Tx, id: i64, body: &Value) -> Result<Policy> {
    let old = get_policy(tx, id)?;
    let name = match body.get("name") {
        Some(_) => clean_text(body.get("name"))
            .ok_or_else(|| Error::field("name", "Policy name is required."))?,
        None => old.name.clone(),
    };
    let is_default = if body.get("is_default").is_some() {
        bool_value(body.get("is_default"), false)?
    } else {
        old.is_default
    };
    let active = if body.get("active").is_some() {
        bool_value(body.get("active"), true)?
    } else {
        old.active
    };
    if is_default && !old.is_default {
        clear_default(tx, Some(id))?;
    }
    tx.execute(
        "UPDATE reminder_policies SET name = ?1, active = ?2, is_default = ?3, updated_at = ?4 WHERE id = ?5",
        params![name, active, is_default, tx.now(), id],
    )?;
    if let Some(levels) = parse_levels(body)? {
        tx.execute(
            "DELETE FROM reminder_policy_levels WHERE policy_id = ?1",
            [id],
        )?;
        insert_levels(tx, id, &levels)?;
    }
    let new = get_policy(tx, id)?;
    tx.log(
        Change::updated("reminder_policy", id, &new.name)
            .before(&old)
            .after(&new),
    )?;
    tx.event("reminder_policy.updated", json!({ "id": id }))?;
    Ok(new)
}

/// Deletes a policy that no client or bill uses.
pub fn delete_policy(tx: &Tx, id: i64) -> Result<Policy> {
    let old = get_policy(tx, id)?;
    let clients: i64 = tx.query_row(
        "SELECT count(*) FROM clients WHERE reminder_policy_id = ?1",
        [id],
        |x| x.get(0),
    )?;
    let invoices: i64 = tx.query_row(
        "SELECT count(*) FROM invoices WHERE reminder_policy_id = ?1",
        [id],
        |x| x.get(0),
    )?;
    if clients > 0 || invoices > 0 {
        return Err(Error::conflict(
            "This reminder policy is used by a client or a bill. Choose another policy for them first.",
        ));
    }
    tx.execute(
        "DELETE FROM reminder_policy_levels WHERE policy_id = ?1",
        [id],
    )?;
    tx.execute("DELETE FROM reminder_policies WHERE id = ?1", [id])?;
    tx.log(Change::deleted("reminder_policy", id, &old.name).before(&old))?;
    tx.event("reminder_policy.deleted", json!({ "id": id }))?;
    Ok(old)
}

// ---------------------------------------------------------------------------
// Bills that get a reminder
// ---------------------------------------------------------------------------

/// The facts of a bill that the reminder work needs.
#[derive(Debug, Clone)]
pub struct Bill {
    pub id: i64,
    pub invoice_number: String,
    pub display_number: String,
    pub client_id: i64,
    pub client_name: String,
    pub client_email: Option<String>,
    pub status: String,
    pub payment_status: String,
    pub due_date: Option<Date>,
    pub total_amount: Dec4,
    pub late_fee_amount: Dec4,
    pub amount_paid: Dec4,
    pub currency_code: String,
    pub created_by: i64,
}

const BILL_SELECT: &str =
    "SELECT i.id, i.invoice_number, coalesce(nullif(i.printed_number, ''), i.invoice_number),
    i.client_id, i.client_name, i.client_email, i.status, coalesce(i.payment_status, 'unpaid'),
    i.due_date, i.total_amount, coalesce(i.late_fee_amount, 0), coalesce(i.amount_paid, 0),
    i.currency_code, i.created_by FROM invoices i";

fn read_bill(x: &Row) -> twb_core::rusqlite::Result<Bill> {
    Ok(Bill {
        id: x.get(0)?,
        invoice_number: x.get(1)?,
        display_number: x.get(2)?,
        client_id: x.get(3)?,
        client_name: x.get(4)?,
        client_email: x.get(5)?,
        status: x.get(6)?,
        payment_status: x.get(7)?,
        due_date: x.get(8)?,
        total_amount: x.get(9)?,
        late_fee_amount: x.get(10)?,
        amount_paid: x.get(11)?,
        currency_code: x.get(12)?,
        created_by: x.get(13)?,
    })
}

fn load_bill(r: &Reader, id: i64) -> Result<Bill> {
    r.query_row(&format!("{BILL_SELECT} WHERE i.id = ?1"), [id], read_bill)
        .optional()?
        .ok_or_else(|| Error::not_found("Bill not found"))
}

fn credits_of(r: &Reader, invoice_id: i64) -> Result<Dec4> {
    let total: i64 = r.query_row(
        "SELECT coalesce(sum(amount), 0) FROM credit_notes WHERE invoice_id = ?1 AND coalesce(status, '') <> 'cancelled'",
        [invoice_id],
        |x| x.get(0),
    )?;
    Ok(Dec4::from_raw(total))
}

/// What the client still owes, with the late fee.
pub fn outstanding(r: &Reader, bill: &Bill) -> Result<Dec4> {
    bill.total_amount
        .add(bill.late_fee_amount)?
        .sub(bill.amount_paid)?
        .sub(credits_of(r, bill.id)?)
}

fn money_text(value: Dec4, currency: &str) -> Result<String> {
    value.format(twb_core::currency_decimals(currency))
}

/// The address of the bill's reminder: the bill's own address, else the client's.
pub fn recipient(r: &Reader, bill: &Bill) -> Result<Option<String>> {
    if let Some(email) = bill
        .client_email
        .as_deref()
        .map(str::trim)
        .filter(|e| !e.is_empty())
    {
        return Ok(Some(email.to_owned()));
    }
    let email: Option<Option<String>> = r
        .query_row(
            "SELECT email FROM clients WHERE id = ?1",
            [bill.client_id],
            |x| x.get(0),
        )
        .optional()?;
    Ok(email
        .flatten()
        .map(|e| e.trim().to_owned())
        .filter(|e| !e.is_empty()))
}

fn base_url(r: &Reader) -> Result<String> {
    Ok(r.setting::<String>("app_base_url")?
        .trim()
        .trim_end_matches('/')
        .to_owned())
}

fn escape_html(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// The plain text and HTML of a reminder mail (old `email/invoice_reminder.html`).
fn reminder_bodies(
    bill: &Bill,
    days_offset: i64,
    amount_due: Dec4,
    url: Option<&str>,
) -> Result<(String, String)> {
    let client = if bill.client_name.trim().is_empty() {
        "client".to_owned()
    } else {
        bill.client_name.trim().to_owned()
    };
    let amount = money_text(amount_due, &bill.currency_code)?;
    let late_fee = if bill.late_fee_amount > Dec4::ZERO {
        Some(money_text(bill.late_fee_amount, &bill.currency_code)?)
    } else {
        None
    };
    let heading = if days_offset >= 0 {
        "Payment Reminder"
    } else {
        "Upcoming Invoice Due"
    };
    let line = if days_offset >= 0 {
        if days_offset == 0 {
            format!(
                "This is a friendly reminder that invoice {} is due today.",
                bill.display_number
            )
        } else {
            let plural = if days_offset != 1 { "s" } else { "" };
            format!(
                "This is a friendly reminder that invoice {} is {days_offset} day{plural} overdue.",
                bill.display_number
            )
        }
    } else {
        let days = days_offset.abs();
        let plural = if days != 1 { "s" } else { "" };
        format!(
            "This is a reminder that invoice {} is due in {days} day{plural}.",
            bill.display_number
        )
    };
    let due = bill
        .due_date
        .map(|date| date.to_string())
        .unwrap_or_default();
    let mut text = format!(
        "{heading}\n\nDear {client},\n\n{line}\n\nInvoice: {}\nAmount due: {} {amount}\nDue date: {due}\n",
        bill.display_number, bill.currency_code
    );
    if let Some(fee) = &late_fee {
        text.push_str(&format!("Late fee accrued: {} {fee}\n", bill.currency_code));
    }
    if let Some(url) = url {
        text.push_str(&format!("\nView invoice: {url}\n"));
    }
    text.push_str(
        "\nPlease arrange payment at your earliest convenience. If you have already paid, please disregard this reminder.\n\nThank you,\nThe Time Will Bill Team\n",
    );
    let mut html = format!(
        "<!DOCTYPE html><html><head><meta charset=\"UTF-8\"></head><body style=\"font-family:Arial,sans-serif;line-height:1.6;color:#333;max-width:600px;margin:0 auto;padding:20px;\"><div style=\"background-color:#2563eb;color:white;padding:20px;text-align:center;border-radius:5px;\"><h2>{heading}</h2></div><div style=\"background-color:#f9fafb;padding:20px;margin-top:20px;border-radius:5px;\"><p>Dear {},</p><p>{}</p><div style=\"background-color:white;padding:15px;margin:15px 0;border-left:4px solid #2563eb;\"><strong>Invoice:</strong> {}<br><strong>Amount due:</strong> {} {}<br><strong>Due date:</strong> {}</div>",
        escape_html(&client),
        escape_html(&line),
        escape_html(&bill.display_number),
        escape_html(&bill.currency_code),
        escape_html(&amount),
        escape_html(&due)
    );
    if let Some(fee) = &late_fee {
        html.push_str(&format!(
            "<p><strong>Late fee accrued:</strong> {} {}</p>",
            escape_html(&bill.currency_code),
            escape_html(fee)
        ));
    }
    if let Some(url) = url {
        html.push_str(&format!(
            "<p><a href=\"{}\" style=\"display:inline-block;background:#2563eb;color:white;padding:10px 20px;text-decoration:none;border-radius:4px;\">View Invoice</a></p>",
            escape_html(url)
        ));
    }
    html.push_str("<p>Please arrange payment at your earliest convenience. If you have already paid, please disregard this reminder.</p><p>Thank you,<br>The Time Will Bill Team</p></div></body></html>");
    Ok((text, html))
}

/// Marks the level as sent on the bill and adds its late fee. Returns true when it was applied.
/// Safe to run twice: a schedule row with `last_sent_at` stops a second mail and a second fee.
pub fn apply_level(
    tx: &Tx,
    bill: &Bill,
    level: &PolicyLevel,
    days_since_due: i64,
    pdf: Option<&[u8]>,
) -> Result<bool> {
    let existing: Option<(i64, Option<Instant>)> = tx
        .query_row(
            "SELECT id, last_sent_at FROM invoice_reminder_schedules
             WHERE invoice_id = ?1 AND days_offset = ?2 ORDER BY id LIMIT 1",
            params![bill.id, level.days_offset],
            |x| Ok((x.get(0)?, x.get(1)?)),
        )
        .optional()?;
    if existing.as_ref().is_some_and(|(_, sent)| sent.is_some()) {
        return Ok(false);
    }
    let now = tx.now();
    let to = recipient(tx, bill)?;
    let subject = rules::reminder_subject(&bill.display_number, level.days_offset);
    if let Some(to) = to.as_deref() {
        let amount_due = outstanding(tx, bill)?;
        let base = base_url(tx)?;
        let url = if base.is_empty() {
            None
        } else {
            Some(format!("{base}/invoices/{}", bill.id))
        };
        let (text, html) = reminder_bodies(bill, level.days_offset, amount_due, url.as_deref())?;
        let mut mail = twb_core::Mail {
            to: vec![to.to_owned()],
            subject: subject.clone(),
            text,
            html: Some(html),
            ..Default::default()
        };
        if let Some(bytes) = pdf {
            mail.attachments.push(Attachment {
                filename: format!("{}.pdf", bill.display_number),
                mime: "application/pdf".into(),
                bytes: bytes.to_vec(),
            });
        }
        tx.mail(&mail)?;
        twb_bills::import::record_mail(
            tx,
            &twb_bills::import::MailRecord {
                invoice_id: bill.id,
                recipient_email: to.to_owned(),
                subject: subject.clone(),
                sent_at: Some(now),
                sent_by: bill.created_by,
                status: Some("sent".to_owned()),
            },
        )?;
    }
    match existing {
        Some((id, _)) => {
            tx.execute(
                "UPDATE invoice_reminder_schedules SET last_sent_at = ?1, template_name = ?2, updated_at = ?1 WHERE id = ?3",
                params![now, level.template_name, id],
            )?;
        }
        None => {
            tx.execute(
                "INSERT INTO invoice_reminder_schedules (invoice_id, days_offset, recipients, template_name,
                     active, last_sent_at, created_at, updated_at)
                 VALUES (?1, ?2, NULL, ?3, 1, ?4, ?4, ?4)",
                params![bill.id, level.days_offset, level.template_name, now],
            )?;
        }
    }
    let fee = rules::added_fee(
        level.late_fee_type.as_deref(),
        level.late_fee_value,
        bill.total_amount,
        days_since_due,
    )?;
    if fee > Dec4::ZERO {
        let new_fee = bill.late_fee_amount.add(fee)?;
        twb_bills::import::set_late_fee(
            tx,
            bill.id,
            new_fee,
            format!("Late fee added by reminder level {}", level.days_offset),
        )?;
    }
    Ok(true)
}

struct DueLevel {
    level: PolicyLevel,
    days_since_due: i64,
}

fn due_levels(
    r: &Reader,
    bill: &Bill,
    levels: &[PolicyLevel],
    today: Date,
) -> Result<Vec<DueLevel>> {
    let Some(due) = bill.due_date else {
        return Ok(Vec::new());
    };
    let days_since_due = today.days_since(due);
    let mut out = Vec::new();
    for level in levels.iter().filter(|level| level.active) {
        if days_since_due < level.days_offset {
            continue;
        }
        let sent: Option<i64> = r
            .query_row(
                "SELECT id FROM invoice_reminder_schedules
                 WHERE invoice_id = ?1 AND days_offset = ?2 AND last_sent_at IS NOT NULL LIMIT 1",
                params![bill.id, level.days_offset],
                |x| x.get(0),
            )
            .optional()?;
        if sent.is_none() {
            out.push(DueLevel {
                level: level.clone(),
                days_since_due,
            });
        }
    }
    Ok(out)
}

fn open_bills(r: &Reader) -> Result<Vec<Bill>> {
    let mut q = r.prepare(&format!(
        "{BILL_SELECT} WHERE i.status IN ('sent', 'issued', 'overdue')
           AND coalesce(i.payment_status, 'unpaid') <> 'fully_paid' AND i.due_date IS NOT NULL
         ORDER BY i.id"
    ))?;
    let rows = q.query_map([], read_bill)?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

/// Finds and sends every reminder level that is due today, with its late fee (old
/// `process_due_reminders`). Returns the number of levels applied.
pub async fn process_due(app: &App, today: Date) -> Result<usize> {
    let bills = app.read(open_bills).await?;
    let mut sent_total = 0usize;
    for bill in bills {
        if app.stopping() {
            break;
        }
        let work = {
            let bill = bill.clone();
            app.read(move |r| {
                let Some(policy) = resolve_policy(r, bill.id)? else {
                    return Ok(Vec::new());
                };
                due_levels(r, &bill, &policy.levels, today)
            })
            .await
        };
        let due = match work {
            Ok(due) => due,
            Err(error) => {
                tracing::warn!("reminder policy of bill {}: {error}", bill.id);
                continue;
            }
        };
        if due.is_empty() {
            continue;
        }
        let bill_for_read = bill.clone();
        let has_recipient = app
            .read(move |r| Ok(recipient(r, &bill_for_read)?.is_some()))
            .await?;
        let pdf = if has_recipient {
            match twb_bills::pdf::render(app, bill.id, true).await {
                Ok(rendered) => Some(rendered.bytes),
                Err(error) => {
                    tracing::debug!("bill {}: reminder without PDF: {error}", bill.id);
                    None
                }
            }
        } else {
            None
        };
        for item in due {
            let bill_for_tx = bill.clone();
            let pdf_for_tx = pdf.clone();
            let outcome = app
                .write(move |tx| {
                    let fresh = load_bill(tx, bill_for_tx.id)?;
                    apply_level(
                        tx,
                        &fresh,
                        &item.level,
                        item.days_since_due,
                        pdf_for_tx.as_deref(),
                    )
                })
                .await;
            match outcome {
                Ok(true) => sent_total += 1,
                Ok(false) => {}
                Err(error) => tracing::warn!("reminder of bill {}: {error}", bill.id),
            }
        }
    }
    Ok(sent_total)
}

// ---------------------------------------------------------------------------
// Overdue notices (old check_overdue_invoices, send_overdue_invoice_notification,
// ClientNotificationService.notify_invoice_overdue)
// ---------------------------------------------------------------------------

/// The people who get the office's overdue mail for a bill: its creator and every active admin
/// who asked for those mails (old `check_overdue_invoices`).
pub fn overdue_recipients(r: &Reader, _bill_id: i64, creator_id: i64) -> Result<Vec<String>> {
    let mut q = r.prepare(
        "SELECT email FROM users u
         WHERE u.is_active = 1 AND u.email IS NOT NULL AND trim(u.email) <> ''
           AND u.email_notifications = 1 AND u.notification_overdue_invoices = 1
           AND (u.id = ?1 OR u.role = 'admin'
                OR u.id IN (SELECT ur.user_id FROM user_roles ur JOIN roles ro ON ro.id = ur.role_id
                            WHERE ro.name IN ('admin', 'super_admin')))
         ORDER BY u.id",
    )?;
    let rows = q.query_map([creator_id], |x| x.get(0))?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

/// The mail to a user about an overdue bill (old `send_overdue_invoice_notification` and
/// `email/overdue_invoice.html`).
pub fn send_overdue_notification(
    tx: &Tx,
    bill: &Bill,
    email: &str,
    name: &str,
    days_overdue: i64,
    amounts: bool,
) -> Result<()> {
    // The amount goes only to a person who may see prices (the caller asks as the mail is made).
    let amount = if amounts {
        Some(money_text(bill.total_amount, &bill.currency_code)?)
    } else {
        None
    };
    let amount_line = amount
        .as_deref()
        .map(|a| format!("- Amount: {} {a}\n", bill.currency_code))
        .unwrap_or_default();
    let amount_row = amount
        .as_deref()
        .map(|a| {
            format!(
                "<tr><td style=\"padding:8px 0;font-weight:bold;\">Amount:</td><td>{} {}</td></tr>",
                escape_html(&bill.currency_code),
                escape_html(a)
            )
        })
        .unwrap_or_default();
    let due = bill
        .due_date
        .map(|date| date.to_string())
        .unwrap_or_default();
    let subject = format!(
        "Invoice {} is {days_overdue} days overdue",
        bill.invoice_number
    );
    let base = base_url(tx)?;
    let url = if base.is_empty() {
        None
    } else {
        Some(format!("{base}/invoices/{}", bill.id))
    };
    let view_line = url
        .as_deref()
        .map(|u| format!("\nView invoice: {u}\n"))
        .unwrap_or_else(|| "\n".to_owned());
    let text = format!(
        "Hello {name},\n\nInvoice {} for {} is now {days_overdue} days overdue.\n\nInvoice Details:\n- Invoice Number: {}\n- Client: {}\n{amount_line}- Due Date: {due}\n- Days Overdue: {days_overdue}\n\nPlease follow up with the client or update the invoice status.\n{view_line}\n---\nTime Will Bill - Time Tracking & Project Management\n",
        bill.invoice_number, bill.client_name, bill.invoice_number, bill.client_name
    );
    let button = url
        .as_deref()
        .map(|u| format!(
            "<center><a href=\"{}\" style=\"display:inline-block;padding:12px 24px;background-color:#1B4D89;color:white;text-decoration:none;border-radius:5px;margin-top:15px;\">View Invoice</a></center>",
            escape_html(u)
        ))
        .unwrap_or_default();
    let html = format!(
        "<!DOCTYPE html><html><head><meta charset=\"UTF-8\"></head><body style=\"font-family:Arial,sans-serif;line-height:1.6;color:#333;max-width:600px;margin:0 auto;padding:20px;\"><div style=\"background-color:#dc2626;color:white;padding:20px;text-align:center;border-radius:5px;\"><h1>Invoice Overdue</h1></div><div style=\"background-color:#f9fafb;padding:20px;margin-top:20px;border-radius:5px;\"><p>Hello {},</p><p>This is a notification that <strong>Invoice {}</strong> is now <strong>{days_overdue} days overdue</strong>.</p><div style=\"background-color:white;padding:15px;margin:15px 0;border-left:4px solid #dc2626;\"><table style=\"width:100%;border-collapse:collapse;\"><tr><td style=\"padding:8px 0;font-weight:bold;width:40%;\">Invoice Number:</td><td>{}</td></tr><tr><td style=\"padding:8px 0;font-weight:bold;\">Client:</td><td>{}</td></tr>{amount_row}<tr><td style=\"padding:8px 0;font-weight:bold;\">Due Date:</td><td>{due}</td></tr><tr><td style=\"padding:8px 0;font-weight:bold;\">Days Overdue:</td><td><strong>{days_overdue}</strong></td></tr></table></div><p><strong>Recommended Action:</strong> Please follow up with the client or update the invoice status if payment has been received.</p>{button}</div><div style=\"text-align:center;color:#6b7280;font-size:12px;margin-top:30px;\"><p>Time Will Bill - Time Tracking &amp; Project Management</p><p>This is an automated notification. To manage your notification preferences, visit your user settings.</p></div></body></html>",
        escape_html(name),
        escape_html(&bill.invoice_number),
        escape_html(&bill.invoice_number),
        escape_html(&bill.client_name)
    );
    let mut mail = twb_core::Mail::to(email, subject, text);
    mail.html = Some(html);
    tx.mail(&mail)?;
    Ok(())
}

/// The in-app notice of the client portal (old `notify_invoice_overdue`). The portal area owns
/// `client_notifications`; its public function writes the row, and its listener for
/// `invoice.overdue` may already have done so (checked once per bill).
pub fn notify_invoice_overdue(tx: &Tx, bill: &Bill, days_overdue: i64) -> Result<()> {
    if twb_portal::store::already_notified(
        tx,
        bill.client_id,
        "invoice_overdue",
        "invoice_id",
        bill.id,
        None,
    )? {
        return Ok(());
    }
    let amount = outstanding(tx, bill)?;
    let amount_text = money_text(amount, &bill.currency_code)?;
    let title = format!("Overdue Invoice: {}", bill.display_number);
    let message = format!(
        "Invoice {} is {days_overdue} days overdue. Amount: {amount_text} {}.",
        bill.display_number, bill.currency_code
    );
    twb_portal::store::notify(
        tx,
        twb_portal::store::NewNotification {
            client_id: bill.client_id,
            kind: "invoice_overdue".to_owned(),
            title,
            message,
            link_url: Some(format!("/client-portal/invoices/{}", bill.id)),
            link_text: Some("View Invoice".to_owned()),
            metadata: json!({ "invoice_id": bill.id, "days_overdue": days_overdue }),
            send_email: true,
        },
    )?;
    Ok(())
}

/// The daily job `check_overdue_invoices`: marks past-due bills overdue, tells the office and the
/// client portal once per bill, then sends the due reminders.
pub async fn check_overdue(app: App) -> Result<()> {
    let today = app.read(|r| r.today()).await?;
    // The status change and its invoice.overdue event are the bills area's.
    app.write(|tx| twb_bills::status::mark_overdue(tx).map(|_| ()))
        .await?;
    let candidates: Vec<Bill> = app
        .read(move |r| {
            let mut q = r.prepare(&format!(
                "{BILL_SELECT}
                 WHERE i.due_date IS NOT NULL AND i.due_date < ?1
                   AND i.status IN ('sent', 'issued', 'overdue')
                   AND coalesce(i.payment_status, 'unpaid') <> 'fully_paid'
                   AND NOT EXISTS (SELECT 1 FROM overdue_invoice_notices n WHERE n.invoice_id = i.id)
                 ORDER BY i.id"
            ))?;
            let rows = q.query_map([today], read_bill)?;
            Ok(rows.collect::<twb_core::rusqlite::Result<Vec<_>>>()?)
        })
        .await?;
    for bill in candidates {
        if app.stopping() {
            break;
        }
        let bill_for_tx = bill.clone();
        let outcome = app
            .write(move |tx| {
                let already: Option<i64> = tx
                    .query_row(
                        "SELECT invoice_id FROM overdue_invoice_notices WHERE invoice_id = ?1",
                        [bill_for_tx.id],
                        |x| x.get(0),
                    )
                    .optional()?;
                if already.is_some() {
                    return Ok(());
                }
                let Some(due) = bill_for_tx.due_date else {
                    return Ok(());
                };
                let days_overdue = today.days_since(due).max(0);
                // The creator and the admins.
                let people: Vec<(String, String, i64)> = {
                    let mut q = tx.prepare(
                        "SELECT email, coalesce(nullif(trim(full_name), ''), username), id FROM users u
                         WHERE u.is_active = 1 AND u.email IS NOT NULL AND trim(u.email) <> ''
                           AND u.email_notifications = 1 AND u.notification_overdue_invoices = 1
                           AND (u.id = ?1 OR u.role = 'admin'
                                OR u.id IN (SELECT ur.user_id FROM user_roles ur JOIN roles ro ON ro.id = ur.role_id
                                            WHERE ro.name IN ('admin', 'super_admin')))
                         ORDER BY u.id",
                    )?;
                    let rows = q.query_map([bill_for_tx.created_by], |x| {
                        Ok((
                            x.get::<_, String>(0)?,
                            x.get::<_, String>(1)?,
                            x.get::<_, i64>(2)?,
                        ))
                    })?;
                    rows.collect::<twb_core::rusqlite::Result<_>>()?
                };
                for (email, name, user_id) in people {
                    let amounts = twb_core::user::User::load(tx, user_id)?
                        .is_some_and(|u| u.see_prices());
                    send_overdue_notification(
                        tx,
                        &bill_for_tx,
                        &email,
                        &name,
                        days_overdue,
                        amounts,
                    )?;
                }
                // The client portal.
                notify_invoice_overdue(tx, &bill_for_tx, days_overdue)?;
                tx.execute(
                    "INSERT INTO overdue_invoice_notices (invoice_id, notified_at) VALUES (?1, ?2)",
                    params![bill_for_tx.id, tx.now()],
                )?;
                Ok(())
            })
            .await;
        if let Err(error) = outcome {
            tracing::warn!("overdue notice of bill {}: {error}", bill.id);
        }
    }
    process_due(&app, today).await?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Small helpers for the doors
// ---------------------------------------------------------------------------
