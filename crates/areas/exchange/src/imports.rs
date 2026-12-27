//! Importing rows with a column mapping, the old one-shot CSV imports, and the Toggl import.
//! Every created row is recorded so that the whole load can be taken back.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use rusqlite::{OptionalExtension, params};
use serde_json::{Map, Value, json};
use twb_core::axum::http::StatusCode;
use twb_core::{Audience, Date, Dec4, Error, Instant, Reader, Result, Tx, Tz, User};

use crate::history::{self, ImportRecord};
use crate::rules;

// ---------------------------------------------------------------------------
// Field descriptions per import type
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Text,
    Bool,
    Dec,
    Int,
    Date,
    DateTime,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Text => "text",
            Kind::Bool => "bool",
            Kind::Dec => "dec",
            Kind::Int => "int",
            Kind::Date => "date",
            Kind::DateTime => "datetime",
        }
    }
}

pub struct FieldDef {
    pub key: &'static str,
    pub label: &'static str,
    pub required: bool,
    pub kind: Kind,
}

const fn f(key: &'static str, label: &'static str, required: bool, kind: Kind) -> FieldDef {
    FieldDef {
        key,
        label,
        required,
        kind,
    }
}

pub const TYPES: &[(&str, &str)] = &[
    ("clients", "Clients"),
    ("projects", "Projects"),
    ("tasks", "Tasks"),
    ("people", "People"),
    ("hours", "Time entries"),
    ("expenses", "Expenses"),
];

pub fn fields(import_type: &str) -> Option<&'static [FieldDef]> {
    const CLIENTS: &[FieldDef] = &[
        f("name", "Name", true, Kind::Text),
        f("description", "Description", false, Kind::Text),
        f("contact_person", "Contact person", false, Kind::Text),
        f("email", "Email", false, Kind::Text),
        f("phone", "Phone", false, Kind::Text),
        f("address", "Address", false, Kind::Text),
        f("street", "Street", false, Kind::Text),
        f("postcode", "Postcode", false, Kind::Text),
        f("city", "City", false, Kind::Text),
        f("country", "Country", false, Kind::Text),
        f("vat_id", "VAT number", false, Kind::Text),
        f("leitweg_id", "Leitweg ID", false, Kind::Text),
        f("sdi_codice_destinatario", "SDI code", false, Kind::Text),
        f("pec_email", "PEC email", false, Kind::Text),
        f("codice_fiscale", "Tax code", false, Kind::Text),
        f("provincia", "Province", false, Kind::Text),
        f(
            "default_hourly_rate",
            "Default hourly rate",
            false,
            Kind::Dec,
        ),
        f("billable", "Billable", false, Kind::Bool),
        f("status", "Status", false, Kind::Text),
        f(
            "prepaid_hours_monthly",
            "Prepaid hours monthly",
            false,
            Kind::Dec,
        ),
        f("prepaid_reset_day", "Prepaid reset day", false, Kind::Int),
    ];
    const PROJECTS: &[FieldDef] = &[
        f("name", "Name", true, Kind::Text),
        f("client_name", "Client", true, Kind::Text),
        f("description", "Description", false, Kind::Text),
        f("billable", "Billable", false, Kind::Bool),
        f("hourly_rate", "Hourly rate", false, Kind::Dec),
        f("code", "Code", false, Kind::Text),
        f("status", "Status", false, Kind::Text),
        f("estimated_hours", "Estimated hours", false, Kind::Dec),
        f("budget_amount", "Budget amount", false, Kind::Dec),
        f("billing_ref", "Billing reference", false, Kind::Text),
    ];
    const TASKS: &[FieldDef] = &[
        f("name", "Name", true, Kind::Text),
        f("project_name", "Project", true, Kind::Text),
        f("client_name", "Client", false, Kind::Text),
        f("description", "Description", false, Kind::Text),
        f("status", "Status", false, Kind::Text),
        f("priority", "Priority", false, Kind::Text),
        f("due_date", "Due date", false, Kind::Date),
        f("estimated_hours", "Estimated hours", false, Kind::Dec),
        f("hourly_rate", "Hourly rate", false, Kind::Dec),
        f("tags", "Tags", false, Kind::Text),
        f("assignees", "Assignees", false, Kind::Text),
        f("default_billable", "Default billable", false, Kind::Text),
    ];
    const PEOPLE: &[FieldDef] = &[
        f("username", "Username", true, Kind::Text),
        f("email", "Email", false, Kind::Text),
        f("full_name", "Full name", false, Kind::Text),
        f("role", "Role", false, Kind::Text),
        f("active", "Active", false, Kind::Bool),
        f("invite", "Send invite", false, Kind::Bool),
    ];
    const HOURS: &[FieldDef] = &[
        f("user", "Person", false, Kind::Text),
        f("project_name", "Project", true, Kind::Text),
        f("client_name", "Client", false, Kind::Text),
        f("task_name", "Task", false, Kind::Text),
        f("start_time", "Start", true, Kind::DateTime),
        f("end_time", "End", false, Kind::DateTime),
        f("duration_hours", "Duration (hours)", false, Kind::Dec),
        f("notes", "Notes", false, Kind::Text),
        f("tags", "Tags", false, Kind::Text),
        f("billable", "Billable", false, Kind::Bool),
    ];
    const EXPENSES: &[FieldDef] = &[
        f("user", "Person", false, Kind::Text),
        f("title", "Title", true, Kind::Text),
        f("category", "Category", true, Kind::Text),
        f("amount", "Amount", true, Kind::Dec),
        f("currency_code", "Currency", false, Kind::Text),
        f("expense_date", "Date", false, Kind::Date),
        f("description", "Description", false, Kind::Text),
        f("project_name", "Project", false, Kind::Text),
        f("client_name", "Client", false, Kind::Text),
        f("billable", "Billable", false, Kind::Bool),
        f("reimbursable", "Reimbursable", false, Kind::Bool),
        f("tax_amount", "Tax amount", false, Kind::Dec),
        f("tax_rate", "Tax rate", false, Kind::Dec),
        f("quantity", "Quantity", false, Kind::Dec),
        f("unit", "Unit", false, Kind::Text),
        f("unit_price", "Unit price", false, Kind::Dec),
        f("payment_method", "Payment method", false, Kind::Text),
        f("payment_date", "Payment date", false, Kind::Date),
        f("vendor", "Vendor", false, Kind::Text),
        f("receipt_number", "Receipt number", false, Kind::Text),
        f("notes", "Notes", false, Kind::Text),
        f("tags", "Tags", false, Kind::Text),
    ];
    match import_type {
        "clients" => Some(CLIENTS),
        "projects" => Some(PROJECTS),
        "tasks" => Some(TASKS),
        "people" => Some(PEOPLE),
        "hours" => Some(HOURS),
        "expenses" => Some(EXPENSES),
        _ => None,
    }
}

fn aliases(import_type: &str, key: &str) -> &'static [&'static str] {
    match (import_type, key) {
        ("clients", "name") => &["name", "client", "client_name", "company"],
        ("clients", "default_hourly_rate") => &["default_hourly_rate", "hourly_rate", "rate"],
        ("clients", "status") => &["status"],
        ("projects", "name") => &["name", "project", "project_name", "title"],
        ("projects", "client_name") => &["client_name", "client", "customer"],
        ("projects", "billable") => &["billable", "billable_project"],
        ("tasks", "name") => &["name", "task", "task_name", "title"],
        ("tasks", "project_name") => &["project_name", "project"],
        ("tasks", "assignees") => &["assignees", "assignee", "assigned_to", "users", "people"],
        ("tasks", "default_billable") => &["default_billable", "billable"],
        ("people", "username") => &["username", "user_name", "user", "login"],
        ("people", "full_name") => &["full_name", "name", "display_name"],
        ("people", "active") => &["active", "is_active", "enabled"],
        ("people", "invite") => &["invite", "send_invite"],
        ("hours", "user") => &["user", "user_name", "username", "email", "person"],
        ("hours", "project_name") => &["project_name", "project"],
        ("hours", "client_name") => &["client_name", "client"],
        ("hours", "task_name") => &["task_name", "task"],
        ("hours", "start_time") => &["start_time", "start", "date", "datetime", "begin"],
        ("hours", "end_time") => &["end_time", "end", "stop", "finish"],
        ("hours", "duration_hours") => &["duration_hours", "duration", "hours"],
        ("hours", "notes") => &["notes", "note", "description"],
        ("hours", "tags") => &["tags", "tag"],
        ("expenses", "user") => &["user", "user_name", "username", "email", "person"],
        ("expenses", "title") => &["title", "expense", "item", "description"],
        ("expenses", "category") => &["category", "expense_category", "type"],
        ("expenses", "amount") => &["amount", "total", "cost", "sum"],
        ("expenses", "currency_code") => &["currency_code", "currency"],
        ("expenses", "expense_date") => &["expense_date", "date", "day"],
        ("expenses", "project_name") => &["project_name", "project"],
        ("expenses", "client_name") => &["client_name", "client"],
        ("expenses", "notes") => &["notes", "note"],
        ("expenses", "description") => &["description", "details"],
        ("expenses", "tags") => &["tags", "tag"],
        _ => &[],
    }
}

fn normalize_header(text: &str) -> String {
    let mut out = String::new();
    let mut last_sep = true;
    for ch in text.trim().chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            last_sep = false;
        } else if !last_sep {
            out.push('_');
            last_sep = true;
        }
    }
    out.trim_end_matches('_').to_owned()
}

pub fn is_price_field(import_type: &str, key: &str) -> bool {
    matches!(
        (import_type, key),
        ("clients", "default_hourly_rate")
            | ("projects", "hourly_rate")
            | ("projects", "budget_amount")
            | ("tasks", "hourly_rate")
            | ("expenses", "amount")
            | ("expenses", "tax_amount")
            | ("expenses", "unit_price")
    )
}

/// Guess the type the file holds from its headings, and the column for each field.
pub fn map_columns(import_type: &str, columns: &[String]) -> BTreeMap<String, Option<usize>> {
    let norm: Vec<String> = columns.iter().map(|c| normalize_header(c)).collect();
    let mut out = BTreeMap::new();
    let mut used: BTreeSet<usize> = BTreeSet::new();
    for field in fields(import_type).unwrap_or(&[]) {
        let mut found = None;
        for candidate in
            std::iter::once(field.key).chain(aliases(import_type, field.key).iter().copied())
        {
            let candidate = normalize_header(candidate);
            if let Some(index) = norm
                .iter()
                .enumerate()
                .find(|(i, h)| !used.contains(i) && **h == candidate)
                .map(|(i, _)| i)
            {
                found = Some(index);
                break;
            }
        }
        if let Some(index) = found {
            used.insert(index);
        }
        out.insert(field.key.to_owned(), found);
    }
    out
}

pub fn guess(columns: &[String]) -> (Option<String>, BTreeMap<String, Option<usize>>) {
    let mut best: Option<(i32, usize, String)> = None;
    for (key, _) in TYPES {
        let mapping = map_columns(key, columns);
        let defs = fields(key).unwrap_or(&[]);
        let required_ok = defs
            .iter()
            .filter(|d| d.required)
            .all(|d| mapping.get(d.key).copied().flatten().is_some());
        let mapped = mapping.values().filter(|v| v.is_some()).count();
        let mut score = mapped as i32;
        if required_ok {
            score += 20;
        } else {
            score -= 10;
        }
        let better = match &best {
            None => true,
            Some((s, m, _)) => (score, mapped) > (*s, *m),
        };
        if better {
            best = Some((score, mapped, (*key).to_owned()));
        }
    }
    match best {
        Some((score, _, key)) if score > 0 => {
            let mapping = map_columns(&key, columns);
            (Some(key), mapping)
        }
        _ => (None, BTreeMap::new()),
    }
}

pub fn mapping_from_value(value: &Value, columns: &[String]) -> BTreeMap<String, Option<usize>> {
    let mut out = BTreeMap::new();
    if let Some(map) = value.as_object() {
        for (key, raw) in map {
            let index = match raw {
                Value::Number(n) => n
                    .as_i64()
                    .and_then(|v| if v >= 0 { Some(v as usize) } else { None }),
                Value::String(s) => {
                    let wanted = normalize_header(s);
                    columns
                        .iter()
                        .position(|c| normalize_header(c) == wanted || c.trim() == s.trim())
                }
                _ => None,
            };
            let valid = index.filter(|i| *i < columns.len());
            let key = key.strip_suffix("_column").unwrap_or(key);
            out.insert(key.to_owned(), valid);
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Row values and parsing
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub enum Val {
    Text(String),
    Bool(bool),
    Dec(Dec4),
    Int(i64),
    Date(Date),
    Instant(Instant),
}

impl Val {
    fn as_text(&self) -> Option<&str> {
        match self {
            Val::Text(t) => Some(t),
            _ => None,
        }
    }
    fn as_bool(&self) -> bool {
        match self {
            Val::Bool(b) => *b,
            _ => false,
        }
    }
    fn as_dec(&self) -> Option<Dec4> {
        match self {
            Val::Dec(d) => Some(*d),
            _ => None,
        }
    }
    fn as_int(&self) -> Option<i64> {
        match self {
            Val::Int(i) => Some(*i),
            _ => None,
        }
    }
    fn as_date(&self) -> Option<Date> {
        match self {
            Val::Date(d) => Some(*d),
            _ => None,
        }
    }
    fn as_instant(&self) -> Option<Instant> {
        match self {
            Val::Instant(i) => Some(*i),
            _ => None,
        }
    }
    fn to_json(&self, tz: Tz, hidden: bool) -> Value {
        if hidden {
            return Value::Null;
        }
        match self {
            Val::Text(t) => Value::String(t.clone()),
            Val::Bool(b) => Value::Bool(*b),
            Val::Dec(d) => serde_json::to_value(d).unwrap_or(Value::Null),
            Val::Int(i) => Value::from(*i),
            Val::Date(d) => Value::String(d.to_string()),
            Val::Instant(i) => Value::String(rules::local_stamp(*i, tz)),
        }
    }
}

pub type ParsedRow = BTreeMap<String, Val>;

fn bool_import(text: Option<&str>, default: bool) -> std::result::Result<bool, String> {
    let Some(raw) = text.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(default);
    };
    match raw.to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" | "y" => Ok(true),
        "0" | "false" | "no" | "n" => Ok(false),
        _ => Err("Enter yes or no.".to_owned()),
    }
}

fn parse_row(
    import_type: &str,
    headers: &[String],
    row: &[String],
    mapping: &BTreeMap<String, Option<usize>>,
    tz: Tz,
) -> std::result::Result<ParsedRow, Vec<String>> {
    let defs = fields(import_type).unwrap_or(&[]);
    let _ = headers;
    let mut parsed = ParsedRow::new();
    let mut errors: Vec<String> = Vec::new();
    for def in defs {
        let Some(Some(index)) = mapping.get(def.key) else {
            if def.required {
                errors.push(format!("{} is required", def.label));
            }
            continue;
        };
        let raw = row.get(*index).map(String::as_str).unwrap_or("").trim();
        if raw.is_empty() {
            match def.kind {
                Kind::Bool => {
                    let default = matches!(
                        (import_type, def.key),
                        ("clients", "billable")
                            | ("projects", "billable")
                            | ("hours", "billable")
                            | ("expenses", "reimbursable")
                            | ("people", "active")
                    );
                    parsed.insert(def.key.to_owned(), Val::Bool(default));
                }
                _ if def.required => errors.push(format!("{} is required", def.label)),
                _ => {}
            }
            continue;
        }
        match def.kind {
            Kind::Text => {
                parsed.insert(def.key.to_owned(), Val::Text(raw.to_owned()));
            }
            Kind::Bool => match bool_import(Some(raw), false) {
                Ok(value) => {
                    parsed.insert(def.key.to_owned(), Val::Bool(value));
                }
                Err(text) => errors.push(format!("{}: {text}", def.label)),
            },
            Kind::Dec => match rules::parse_dec(raw) {
                Ok(value) => {
                    if value.is_negative() && def.key != "tax_amount" {
                        errors.push(format!("{} cannot be negative", def.label));
                    } else {
                        parsed.insert(def.key.to_owned(), Val::Dec(value));
                    }
                }
                Err(_) => errors.push(format!("{}: Enter a number, like 12.50", def.label)),
            },
            Kind::Int => match rules::parse_int(raw) {
                Some(value) => {
                    if def.key == "prepaid_reset_day" && !(1..=28).contains(&value) {
                        errors.push(format!("{} must be from 1 to 28", def.label));
                    } else {
                        parsed.insert(def.key.to_owned(), Val::Int(value));
                    }
                }
                None => errors.push(format!("{}: Enter a whole number", def.label)),
            },
            Kind::Date => match rules::parse_date_flex(raw) {
                Some(value) => {
                    parsed.insert(def.key.to_owned(), Val::Date(value));
                }
                None => errors.push(format!("{} is not a valid date", def.label)),
            },
            Kind::DateTime => match rules::parse_instant(raw, tz) {
                Some(value) => {
                    parsed.insert(def.key.to_owned(), Val::Instant(value));
                }
                None => errors.push(format!("{} is not a valid date and time", def.label)),
            },
        }
    }
    if errors.is_empty() {
        Ok(parsed)
    } else {
        Err(errors)
    }
}

// ---------------------------------------------------------------------------
// Reading uploads
// ---------------------------------------------------------------------------

pub struct UploadRow {
    pub file_name: String,
    pub headers: Vec<String>,
    pub rows: Vec<Vec<String>>,
}

pub fn store_upload(
    tx: &Tx,
    user: &User,
    file_name: &str,
    kind: &str,
    headers: &[String],
    rows: &[Vec<String>],
) -> Result<String> {
    let id = twb_core::auth::random_token();
    let now = tx.now();
    // Old drafts are not needed after a day.
    tx.execute(
        "DELETE FROM exchange_import_uploads WHERE user_id = ?1 AND created_at < ?2",
        params![user.id, now.add_seconds(-86400)],
    )?;
    tx.execute(
        "INSERT INTO exchange_import_uploads (id, user_id, file_name, kind, headers, rows, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![
            id,
            user.id,
            file_name,
            kind,
            serde_json::to_string(headers)?,
            serde_json::to_string(rows)?,
            now
        ],
    )?;
    Ok(id)
}

pub fn read_upload(r: &Reader, user: &User, id: &str) -> Result<UploadRow> {
    let row: Option<(String, String, String, i64)> = r
        .query_row(
            "SELECT file_name, headers, rows, user_id FROM exchange_import_uploads WHERE id = ?1",
            [id],
            |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?, x.get(3)?)),
        )
        .optional()?;
    let Some((file_name, headers, rows, owner_id)) = row else {
        return Err(Error::not_found(
            "This upload was not found. Choose the file again.",
        ));
    };
    if owner_id != user.id {
        return Err(Error::not_found(
            "This upload was not found. Choose the file again.",
        ));
    }
    Ok(UploadRow {
        file_name,
        headers: serde_json::from_str(&headers).map_err(Error::internal)?,
        rows: serde_json::from_str(&rows).map_err(Error::internal)?,
    })
}

// ---------------------------------------------------------------------------
// Options, outcomes and checks
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Default)]
pub struct Options {
    pub skip_duplicates: bool,
    pub duplicate_fields: Option<Vec<String>>,
}

pub struct Eval {
    pub parsed: Option<ParsedRow>,
    pub errors: Vec<String>,
    pub skipped: Option<String>,
    pub data: Value,
}

fn custom_columns(headers: &[String], row: &[String]) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for (i, header) in headers.iter().enumerate() {
        let lower = header.trim().to_ascii_lowercase();
        if let Some(rest) = lower.strip_prefix("custom_field_") {
            let value = row.get(i).map(|s| s.trim()).unwrap_or("");
            if !value.is_empty() {
                out.insert(rest.to_owned(), value.to_owned());
            }
        }
    }
    out
}

fn cell_by_header(headers: &[String], row: &[String], wanted: &str) -> String {
    headers
        .iter()
        .position(|h| h.trim().eq_ignore_ascii_case(wanted))
        .and_then(|i| row.get(i))
        .map(|s| s.trim().to_owned())
        .unwrap_or_default()
}

pub fn find_client_id(r: &Reader, name: &str) -> Result<Option<i64>> {
    Ok(r.query_row(
        "SELECT id FROM clients WHERE name = ?1 LIMIT 1",
        [name],
        |x| x.get(0),
    )
    .optional()?)
}

fn duplicate_client_id(
    r: &Reader,
    user_id: i64,
    name: &str,
    custom: &BTreeMap<String, String>,
    opts: &Options,
    headers: &[String],
) -> Result<Option<i64>> {
    if !opts.skip_duplicates {
        return Ok(None);
    }
    let mut detection: Vec<String> = match opts.duplicate_fields.as_ref() {
        Some(list) if !list.is_empty() => list.clone(),
        _ => {
            let mut fields = vec!["name".to_owned()];
            for header in headers {
                let lower = header.trim().to_ascii_lowercase();
                if let Some(rest) = lower.strip_prefix("custom_field_")
                    && !rest.is_empty()
                    && !fields.contains(&rest.to_owned())
                {
                    fields.push(rest.to_owned());
                }
            }
            fields
        }
    };
    detection.retain(|f| !f.is_empty());
    for field in detection {
        if field.eq_ignore_ascii_case("name") {
            if let Some(id) = find_client_id(r, name)? {
                return Ok(Some(id));
            }
        } else if let Some(value) = custom
            .get(&field.to_ascii_lowercase())
            .or_else(|| custom.get(&field))
        {
            let mut q =
                r.prepare("SELECT id, custom_fields FROM clients WHERE custom_fields IS NOT NULL")?;
            let rows = q.query_map([], |x| {
                Ok((x.get::<_, i64>(0)?, x.get::<_, Option<String>>(1)?))
            })?;
            for row in rows {
                let (id, fields) = row?;
                if let Some(fields) = fields
                    && let Ok(Value::Object(map)) = serde_json::from_str::<Value>(&fields)
                    && map
                        .get(&field.to_ascii_lowercase())
                        .or_else(|| map.get(&field))
                        .and_then(Value::as_str)
                        == Some(value.as_str())
                {
                    return Ok(Some(id));
                }
            }
        }
    }
    let _ = (user_id, name);
    Ok(None)
}

fn resolve_user(
    r: &Reader,
    actor: &User,
    username: Option<&str>,
) -> Result<std::result::Result<User, String>> {
    let Some(name) = username.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(Ok(actor.clone()));
    };
    let id: Option<i64> = r
        .query_row(
            "SELECT id FROM users WHERE username = ?1 OR (email IS NOT NULL AND twb_lower(email) = twb_lower(?1)) LIMIT 1",
            [name],
            |x| x.get(0),
        )
        .optional()?;
    let Some(id) = id else {
        return Ok(Err(format!("Person '{name}' was not found.")));
    };
    if id != actor.id && !actor.is_admin {
        return Ok(Err("Only admins can import for other people.".to_owned()));
    }
    match User::load(r, id)? {
        Some(found) => Ok(Ok(found)),
        None => Ok(Err(format!("Person '{name}' was not found."))),
    }
}

fn find_project_by_name(
    r: &Reader,
    name: &str,
    client_name: Option<&str>,
) -> Result<Option<(i64, i64, String, bool)>> {
    let sql = match client_name.map(str::trim).filter(|s| !s.is_empty()) {
        Some(_) => {
            "SELECT p.id, p.client_id, p.name, p.billable FROM projects p JOIN clients c ON c.id = p.client_id
             WHERE p.name = ?1 AND c.name = ?2 ORDER BY p.id LIMIT 1"
        }
        None => "SELECT p.id, p.client_id, p.name, p.billable FROM projects p WHERE p.name = ?1 ORDER BY p.id LIMIT 1",
    };
    Ok(
        if let Some(client) = client_name.map(str::trim).filter(|s| !s.is_empty()) {
            r.query_row(sql, [name, client], |x| {
                Ok((x.get(0)?, x.get(1)?, x.get(2)?, x.get(3)?))
            })
            .optional()?
        } else {
            r.query_row(sql, [name], |x| {
                Ok((x.get(0)?, x.get(1)?, x.get(2)?, x.get(3)?))
            })
            .optional()?
        },
    )
}

/// Checks one row: the pure parse, then what the tables say. Gives the fault list, or "skip".
#[allow(clippy::too_many_arguments)]
pub fn evaluate(
    r: &Reader,
    actor: &User,
    import_type: &str,
    headers: &[String],
    row: &[String],
    mapping: &BTreeMap<String, Option<usize>>,
    opts: &Options,
    tz: Tz,
) -> Result<Eval> {
    let parsed = match parse_row(import_type, headers, row, mapping, tz) {
        Ok(p) => p,
        Err(errors) => {
            return Ok(Eval {
                parsed: None,
                errors,
                skipped: None,
                data: Value::Null,
            });
        }
    };
    let mut errors: Vec<String> = Vec::new();
    let mut skipped: Option<String> = None;
    let text = |key: &str| -> String {
        parsed
            .get(key)
            .and_then(Val::as_text)
            .unwrap_or("")
            .trim()
            .to_owned()
    };
    match import_type {
        "clients" => {
            let name = text("name");
            if let Some(email) = parsed.get("email").and_then(Val::as_text)
                && !email.trim().is_empty()
                && !twb_clients::rules::valid_email(email)
            {
                errors.push("Email is not a valid e-mail address".to_owned());
            }
            if let Some(status) = parsed.get("status").and_then(Val::as_text) {
                let s = status.trim().to_ascii_lowercase();
                if !matches!(s.as_str(), "active" | "inactive" | "archived") {
                    errors.push("Status: Choose active, inactive or archived".to_owned());
                }
            }
            let custom = custom_columns(headers, row);
            if errors.is_empty()
                && let Some(existing) =
                    duplicate_client_id(r, actor.id, &name, &custom, opts, headers)?
            {
                let _ = existing;
                skipped = Some(format!("Client '{name}' already exists (skipped)"));
            }
        }
        "projects" => {
            let name = text("name");
            let client_name = text("client_name");
            if let Some(status) = parsed.get("status").and_then(Val::as_text)
                && !status.trim().is_empty()
                && twb_projects::rules::Status::parse(status).is_err()
            {
                errors.push("Status: Choose active, inactive or archived".to_owned());
            }
            if let Some(rate) = parsed.get("hourly_rate").and_then(Val::as_dec)
                && rate.is_negative()
            {
                errors.push("Hourly rate cannot be negative".to_owned());
            }
            if errors.is_empty()
                && !actor.is_admin
                && !actor.can("create_clients")
                && find_client_id(r, &client_name)?.is_none()
            {
                errors.push("You do not have permission to create clients.".to_owned());
            }
            if errors.is_empty()
                && let Some(cid) = find_client_id(r, &client_name)?
            {
                let exists: Option<i64> = r
                    .query_row(
                        "SELECT id FROM projects WHERE client_id = ?1 AND name = ?2 LIMIT 1",
                        params![cid, name],
                        |x| x.get(0),
                    )
                    .optional()?;
                if exists.is_some() {
                    errors.push(
                        "A project with this name already exists for this client".to_string(),
                    );
                }
            }
        }
        "tasks" => {
            let project_name = text("project_name");
            let client_name = text("client_name");
            let project = find_project_by_name(r, &project_name, Some(&client_name))?;
            if project.is_none() {
                errors.push(format!("Project '{project_name}' was not found."));
            }
            if let Some((pid, _, _, _)) = project {
                if let Some(status) = parsed.get("status").and_then(Val::as_text)
                    && !status.trim().is_empty()
                {
                    let columns = twb_tasks::store::status_columns(r)?;
                    let valid = twb_tasks::rules::valid_statuses(&columns, pid);
                    if !valid.iter().any(|v| v == status.trim()) {
                        errors.push(format!(
                            "Status '{status}' is not one of the task statuses."
                        ));
                    }
                }
                if let Some(priority) = parsed.get("priority").and_then(Val::as_text) {
                    let p = priority.trim().to_ascii_lowercase();
                    if !p.is_empty() && !matches!(p.as_str(), "low" | "medium" | "high" | "urgent")
                    {
                        errors.push("Priority: Choose low, medium, high or urgent".to_owned());
                    }
                }
                if let Some(list) = parsed.get("assignees").and_then(Val::as_text) {
                    for item in list.split(',').map(str::trim).filter(|s| !s.is_empty()) {
                        let found: Option<i64> = r
                            .query_row(
                                "SELECT id FROM users WHERE username = ?1 OR (email IS NOT NULL AND twb_lower(email) = twb_lower(?1)) LIMIT 1",
                                [item],
                                |x| x.get(0),
                            )
                            .optional()?;
                        if found.is_none() {
                            errors.push(format!("Assignee '{item}' was not found."));
                        }
                    }
                }
            }
        }
        "people" => {
            let username = text("username");
            let cleaned = twb_users::rules::clean_username(&username);
            if let Err(e) = twb_users::rules::check_username(&cleaned) {
                errors.push(e.message);
            }
            let taken: bool = r.query_row(
                "SELECT EXISTS (SELECT 1 FROM users WHERE username = ?1)",
                [&cleaned],
                |x| x.get(0),
            )?;
            if taken {
                errors.push("User already exists".to_owned());
            }
            if let Some(email) = parsed.get("email").and_then(Val::as_text)
                && !email.trim().is_empty()
                && let Err(e) = twb_users::rules::check_email(email)
            {
                errors.push(e.message);
            }
            if let Some(role) = parsed.get("role").and_then(Val::as_text)
                && !role.trim().is_empty()
            {
                let found: bool = r.query_row(
                    "SELECT EXISTS (SELECT 1 FROM roles WHERE name = ?1)",
                    [role.trim()],
                    |x| x.get(0),
                )?;
                if !found {
                    errors.push(format!("There is no role {}.", role.trim()));
                }
            }
        }
        "hours" => {
            let owner = resolve_user(r, actor, parsed.get("user").and_then(Val::as_text))?;
            match owner {
                Err(message) => errors.push(message),
                Ok(owner) => {
                    let start = parsed.get("start_time").and_then(Val::as_instant);
                    let end = parsed.get("end_time").and_then(Val::as_instant);
                    let duration = parsed.get("duration_hours").and_then(Val::as_dec);
                    if start.is_none() {
                        errors.push("Start is required".to_owned());
                    }
                    if end.is_none() && duration.is_none() {
                        errors.push("Enter an end time or the duration in hours".to_owned());
                    }
                    if end.is_none()
                        && let (Some(_), Some(d)) = (start, duration)
                        && d <= Dec4::ZERO
                    {
                        errors.push("Duration (hours) must be greater than zero".to_owned());
                    }
                    if let (Some(s), Some(e)) = (start, end)
                        && e <= s
                    {
                        errors.push("End time must be after start time".to_owned());
                    }
                    let project_name = text("project_name");
                    let client_name = {
                        let given = text("client_name");
                        if given.is_empty() {
                            project_name.clone()
                        } else {
                            given
                        }
                    };
                    if let Some(client_id) = find_client_id(r, &client_name)?
                        && let Some((pid, _, _, _)) =
                            find_project_by_name(r, &project_name, Some(&client_name))?
                    {
                        if !twb_projects::may_track(r, owner.id, pid)? {
                            errors.push("You do not have access to this project".to_owned());
                        }
                        let _ = client_id;
                    }
                    if find_client_id(r, &client_name)?.is_none()
                        && !actor.is_admin
                        && !actor.can("create_clients")
                    {
                        errors.push("You do not have permission to create clients.".to_owned());
                    }
                    if find_project_by_name(r, &project_name, Some(&client_name))?.is_none()
                        && !actor.is_admin
                        && !actor.can("create_projects")
                    {
                        errors.push("You do not have permission to create projects.".to_owned());
                    }
                    if let Some(task_name) = parsed.get("task_name").and_then(Val::as_text)
                        && task_name.trim().is_empty()
                    {
                        // no task column value
                    }
                }
            }
        }
        "expenses" => {
            let owner = resolve_user(r, actor, parsed.get("user").and_then(Val::as_text))?;
            match owner {
                Err(message) => errors.push(message),
                Ok(_) => {
                    if let Some(amount) = parsed.get("amount").and_then(Val::as_dec)
                        && amount <= Dec4::ZERO
                    {
                        errors.push("Amount must be greater than zero".to_owned());
                    }
                    if let Some(tax) = parsed.get("tax_amount").and_then(Val::as_dec)
                        && tax.is_negative()
                    {
                        errors.push("Tax amount cannot be negative".to_owned());
                    }
                    if let Some(rate) = parsed.get("tax_rate").and_then(Val::as_dec)
                        && rate.is_negative()
                    {
                        errors.push("Tax rate cannot be negative".to_owned());
                    }
                    let project_name = text("project_name");
                    let scope = actor.scope(r)?;
                    if !project_name.is_empty() {
                        let client_name = text("client_name");
                        match find_project_by_name(r, &project_name, Some(&client_name))? {
                            Some((pid, cid, _, _))
                                if scope.allows_project(pid) && scope.allows_client(cid) => {}
                            _ => errors.push(format!("Project '{project_name}' was not found.")),
                        }
                    }
                    let client_name = text("client_name");
                    if !client_name.is_empty() {
                        match find_client_id(r, &client_name)? {
                            Some(cid) if scope.allows_client(cid) => {}
                            _ => errors.push(format!("Client '{client_name}' was not found.")),
                        }
                    }
                    if let Some(currency) = parsed.get("currency_code").and_then(Val::as_text)
                        && (currency.trim().len() != 3
                            || !currency.trim().chars().all(|c| c.is_ascii_alphabetic()))
                    {
                        errors.push("Currency: Enter a three letter code, like EUR".to_owned());
                    }
                }
            }
        }
        _ => errors.push("Choose what to import.".to_owned()),
    }
    if !errors.is_empty() && skipped.is_some() {
        skipped = None;
    }
    let data = if errors.is_empty() && skipped.is_none() {
        let hidden_price = !actor.see_prices();
        let mut map = Map::new();
        for (key, value) in &parsed {
            let hidden = hidden_price && is_price_field(import_type, key);
            map.insert(key.clone(), value.to_json(tz, hidden));
        }
        Value::Object(map)
    } else {
        Value::Null
    };
    Ok(Eval {
        parsed: if errors.is_empty() && skipped.is_none() {
            Some(parsed)
        } else {
            None
        },
        errors,
        skipped,
        data,
    })
}

// ---------------------------------------------------------------------------
// Applying a row
// ---------------------------------------------------------------------------

fn val_text<'a>(parsed: &'a ParsedRow, key: &str) -> Option<&'a str> {
    parsed
        .get(key)
        .and_then(Val::as_text)
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

fn val_bool(parsed: &ParsedRow, key: &str, default: bool) -> bool {
    parsed.get(key).map(Val::as_bool).unwrap_or(default)
}

fn client_snapshot(r: &Reader, id: i64) -> Result<Value> {
    let row = r.query_row(
        "SELECT name, description, contact_person, email, phone, address, street, postcode, city, country,
                vat_id, leitweg_id, sdi_codice_destinatario, pec_email, codice_fiscale, provincia,
                default_hourly_rate, billable, status, prepaid_hours_monthly, prepaid_reset_day, custom_fields
         FROM clients WHERE id = ?1",
        [id],
        |x| {
            Ok(json!({
                "name": x.get::<_, Option<String>>(0)?,
                "description": x.get::<_, Option<String>>(1)?,
                "contact_person": x.get::<_, Option<String>>(2)?,
                "email": x.get::<_, Option<String>>(3)?,
                "phone": x.get::<_, Option<String>>(4)?,
                "address": x.get::<_, Option<String>>(5)?,
                "street": x.get::<_, Option<String>>(6)?,
                "postcode": x.get::<_, Option<String>>(7)?,
                "city": x.get::<_, Option<String>>(8)?,
                "country": x.get::<_, Option<String>>(9)?,
                "vat_id": x.get::<_, Option<String>>(10)?,
                "leitweg_id": x.get::<_, Option<String>>(11)?,
                "sdi_codice_destinatario": x.get::<_, Option<String>>(12)?,
                "pec_email": x.get::<_, Option<String>>(13)?,
                "codice_fiscale": x.get::<_, Option<String>>(14)?,
                "provincia": x.get::<_, Option<String>>(15)?,
                "default_hourly_rate": x.get::<_, Option<Dec4>>(16)?,
                "billable": x.get::<_, bool>(17)?,
                "status": x.get::<_, String>(18)?,
                "prepaid_hours_monthly": x.get::<_, Option<Dec4>>(19)?,
                "prepaid_reset_day": x.get::<_, i64>(20)?,
                "custom_fields": x.get::<_, Option<String>>(21)?,
            }))
        },
    )?;
    Ok(row)
}

fn contact_snapshot(r: &Reader, id: i64) -> Result<Value> {
    let row = r.query_row(
        "SELECT first_name, last_name, email, phone, mobile, title, department, role, is_primary,
                address, notes, tags
         FROM contacts WHERE id = ?1",
        [id],
        |x| {
            Ok(json!({
                "first_name": x.get::<_, String>(0)?,
                "last_name": x.get::<_, String>(1)?,
                "email": x.get::<_, Option<String>>(2)?,
                "phone": x.get::<_, Option<String>>(3)?,
                "mobile": x.get::<_, Option<String>>(4)?,
                "title": x.get::<_, Option<String>>(5)?,
                "department": x.get::<_, Option<String>>(6)?,
                "role": x.get::<_, Option<String>>(7)?,
                "is_primary": x.get::<_, bool>(8)?,
                "address": x.get::<_, Option<String>>(9)?,
                "notes": x.get::<_, Option<String>>(10)?,
                "tags": x.get::<_, Option<String>>(11)?,
            }))
        },
    )?;
    Ok(row)
}

fn status_of_client(text: Option<&str>) -> Option<twb_clients::rules::ClientStatus> {
    match text?.trim().to_ascii_lowercase().as_str() {
        "active" => Some(twb_clients::rules::ClientStatus::Active),
        "inactive" => Some(twb_clients::rules::ClientStatus::Inactive),
        "archived" => Some(twb_clients::rules::ClientStatus::Archived),
        _ => None,
    }
}

fn apply_clients(
    tx: &Tx,
    actor: &User,
    import_id: i64,
    parsed: &ParsedRow,
    headers: &[String],
    row: &[String],
) -> Result<()> {
    let name = val_text(parsed, "name").unwrap_or("").to_owned();
    let custom = custom_columns(headers, row);
    let existing = find_client_id(tx, &name)?;
    let client_id;
    if let Some(id) = existing {
        let before = client_snapshot(tx, id)?;
        history::record_updated(tx, import_id, "client", id, &before)?;
        let mut edit = twb_clients::store::ClientEdit::default();
        let set = |field: &str| -> Option<Option<String>> {
            val_text(parsed, field).map(|s| Some(s.to_owned()))
        };
        edit.description = set("description");
        edit.contact_person = set("contact_person");
        edit.email = set("email");
        edit.phone = set("phone");
        edit.address = set("address");
        edit.street = set("street");
        edit.postcode = set("postcode");
        edit.city = set("city");
        edit.country = set("country");
        edit.vat_id = set("vat_id");
        edit.leitweg_id = set("leitweg_id");
        edit.sdi_codice_destinatario = set("sdi_codice_destinatario");
        edit.pec_email = set("pec_email");
        edit.codice_fiscale = set("codice_fiscale");
        edit.provincia = set("provincia");
        if let Some(rate) = parsed.get("default_hourly_rate").and_then(Val::as_dec) {
            edit.default_hourly_rate = Some(Some(rate));
        }
        if let Some(hours) = parsed.get("prepaid_hours_monthly").and_then(Val::as_dec) {
            edit.prepaid_hours_monthly = Some(Some(hours));
        }
        if let Some(day) = parsed.get("prepaid_reset_day").and_then(Val::as_int) {
            edit.prepaid_reset_day = Some(day.clamp(1, 28));
        }
        if !custom.is_empty() {
            let before_fields: twb_clients::store::CustomFields = before
                .get("custom_fields")
                .and_then(Value::as_str)
                .and_then(|s| serde_json::from_str(s).ok())
                .unwrap_or_default();
            let mut merged = before_fields;
            for (k, v) in &custom {
                merged.insert(k.clone(), v.clone());
            }
            edit.custom_fields = Some(Some(merged));
        }
        twb_clients::store::update(tx, actor, id, edit)?;
        if let Some(status) = status_of_client(val_text(parsed, "status")) {
            // Only change a status the row names; an empty cell leaves it.
            if val_text(parsed, "status").is_some() {
                twb_clients::store::set_status(tx, actor, id, status)?;
            }
        }
        client_id = id;
    } else {
        let mut fields = twb_clients::store::CustomFields::new();
        for (k, v) in &custom {
            fields.insert(k.clone(), v.clone());
        }
        let new = twb_clients::store::NewClient {
            name: name.clone(),
            description: val_text(parsed, "description").map(str::to_owned),
            contact_person: val_text(parsed, "contact_person").map(str::to_owned),
            email: val_text(parsed, "email").map(str::to_owned),
            phone: val_text(parsed, "phone").map(str::to_owned),
            address: val_text(parsed, "address").map(str::to_owned),
            street: val_text(parsed, "street").map(str::to_owned),
            postcode: val_text(parsed, "postcode").map(str::to_owned),
            city: val_text(parsed, "city").map(str::to_owned),
            country: val_text(parsed, "country").map(str::to_owned),
            vat_id: val_text(parsed, "vat_id").map(str::to_owned),
            leitweg_id: val_text(parsed, "leitweg_id").map(str::to_owned),
            sdi_codice_destinatario: val_text(parsed, "sdi_codice_destinatario").map(str::to_owned),
            pec_email: val_text(parsed, "pec_email").map(str::to_owned),
            codice_fiscale: val_text(parsed, "codice_fiscale").map(str::to_owned),
            provincia: val_text(parsed, "provincia").map(str::to_owned),
            default_hourly_rate: parsed.get("default_hourly_rate").and_then(Val::as_dec),
            billable: Some(val_bool(parsed, "billable", true)),
            prepaid_hours_monthly: parsed.get("prepaid_hours_monthly").and_then(Val::as_dec),
            prepaid_reset_day: parsed
                .get("prepaid_reset_day")
                .and_then(Val::as_int)
                .map(|d| d.clamp(1, 28)),
            custom_fields: (!fields.is_empty()).then_some(fields),
        };
        let created = twb_clients::store::create(tx, actor, new)?;
        client_id = created.id;
        history::record_created(tx, import_id, "client", client_id)?;
        if let Some(status) = status_of_client(val_text(parsed, "status"))
            && status != twb_clients::rules::ClientStatus::Active
        {
            twb_clients::store::set_status(tx, actor, client_id, status)?;
        }
    }
    // Contacts from contact_N_* columns.
    let mut numbers: BTreeSet<usize> = BTreeSet::new();
    for header in headers {
        let lower = header.trim().to_ascii_lowercase();
        if let Some(rest) = lower.strip_prefix("contact_")
            && let Some((num, _)) = rest.split_once('_')
            && let Ok(n) = num.parse::<usize>()
        {
            numbers.insert(n);
        }
    }
    for num in numbers {
        let get = |field: &str| -> String {
            cell_by_header(headers, row, &format!("contact_{num}_{field}"))
        };
        let mut first = get("first_name");
        let mut last = get("last_name");
        if first.is_empty() && last.is_empty() {
            continue;
        }
        if first.is_empty() {
            first = last.clone();
        }
        if last.is_empty() {
            last = first.clone();
        }
        let existing: Option<i64> = tx
            .query_row(
                "SELECT id FROM contacts WHERE client_id = ?1 AND first_name = ?2 AND last_name = ?3 LIMIT 1",
                params![client_id, first, last],
                |x| x.get(0),
            )
            .optional()?;
        let email = get("email");
        let phone = get("phone");
        let mobile = get("mobile");
        let title = get("title");
        let department = get("department");
        let role = get("role");
        let primary_raw = get("is_primary");
        let primary = if primary_raw.is_empty() {
            None
        } else {
            Some(rules::bool_true(&primary_raw))
        };
        let address = get("address");
        let notes = get("notes");
        let tags = get("tags");
        let opt = |s: String| if s.is_empty() { None } else { Some(s) };
        if let Some(contact_id) = existing {
            let before = contact_snapshot(tx, contact_id)?;
            history::record_updated(tx, import_id, "contact", contact_id, &before)?;
            let edit = twb_clients::store::ContactEdit {
                first_name: Some(first.clone()),
                last_name: Some(last.clone()),
                email: opt(email).map(Some),
                phone: opt(phone).map(Some),
                mobile: opt(mobile).map(Some),
                title: opt(title).map(Some),
                department: opt(department).map(Some),
                role: opt(role).map(Some),
                is_primary: primary,
                address: opt(address).map(Some),
                notes: opt(notes).map(Some),
                tags: opt(tags).map(Some),
            };
            twb_clients::store::update_contact(tx, actor, contact_id, edit)?;
        } else {
            let fields = twb_clients::store::ContactFields {
                first_name: first,
                last_name: last,
                email: opt(email),
                phone: opt(phone),
                mobile: opt(mobile),
                title: opt(title),
                department: opt(department),
                role: opt(role),
                is_primary: primary.unwrap_or(false),
                address: opt(address),
                notes: opt(notes),
                tags: opt(tags),
            };
            let contact = twb_clients::store::create_contact(tx, actor, client_id, fields)?;
            history::record_created(tx, import_id, "contact", contact.id)?;
        }
    }
    Ok(())
}

fn get_or_create_client(
    tx: &Tx,
    actor: &User,
    import_id: i64,
    name: &str,
    billable: bool,
) -> Result<i64> {
    if let Some(id) = find_client_id(tx, name)? {
        return Ok(id);
    }
    if !actor.is_admin && !actor.can("create_clients") {
        return Err(Error::new(
            StatusCode::FORBIDDEN,
            "forbidden",
            "You do not have permission to create clients.",
        ));
    }
    let client = twb_clients::store::create(
        tx,
        actor,
        twb_clients::store::NewClient {
            name: name.to_owned(),
            billable: Some(billable),
            ..twb_clients::store::NewClient::default()
        },
    )?;
    history::record_created(tx, import_id, "client", client.id)?;
    Ok(client.id)
}

fn apply_projects(tx: &Tx, actor: &User, import_id: i64, parsed: &ParsedRow) -> Result<()> {
    let name = val_text(parsed, "name").unwrap_or("").to_owned();
    let client_name = val_text(parsed, "client_name").unwrap_or("").to_owned();
    if !actor.is_admin && !actor.can("create_projects") {
        return Err(Error::new(
            StatusCode::FORBIDDEN,
            "forbidden",
            "You do not have permission to create projects.",
        ));
    }
    let client_id = get_or_create_client(tx, actor, import_id, &client_name, true)?;
    let status = val_text(parsed, "status")
        .map(twb_projects::rules::Status::parse)
        .transpose()?;
    let project = twb_projects::store::create(
        tx,
        actor,
        twb_projects::store::NewProject {
            name,
            client_id: Some(client_id),
            quote_id: None,
            description: val_text(parsed, "description").map(str::to_owned),
            billing_type: None,
            billable: Some(val_bool(parsed, "billable", true)),
            is_fixed_fee: None,
            hourly_rate: parsed.get("hourly_rate").and_then(Val::as_dec),
            billing_ref: val_text(parsed, "billing_ref").map(str::to_owned),
            code: val_text(parsed, "code").map(str::to_owned),
            status,
            estimated_hours: parsed.get("estimated_hours").and_then(Val::as_dec),
            budget_amount: parsed.get("budget_amount").and_then(Val::as_dec),
            budget_threshold_percent: None,
            color: None,
            custom_fields: None,
        },
    )?;
    history::record_created(tx, import_id, "project", project.id)?;
    Ok(())
}

fn apply_tasks(tx: &Tx, actor: &User, import_id: i64, parsed: &ParsedRow) -> Result<()> {
    let name = val_text(parsed, "name").unwrap_or("").to_owned();
    let project_name = val_text(parsed, "project_name").unwrap_or("").to_owned();
    let client_name = val_text(parsed, "client_name").unwrap_or("").to_owned();
    let Some((project_id, _, _, _)) = find_project_by_name(tx, &project_name, Some(&client_name))?
    else {
        return Err(Error::field(
            "project_name",
            format!("Project '{project_name}' was not found."),
        ));
    };
    let mut assignees: Vec<i64> = Vec::new();
    if let Some(list) = val_text(parsed, "assignees") {
        for item in list.split(',').map(str::trim).filter(|s| !s.is_empty()) {
            let id: Option<i64> = tx
                .query_row(
                    "SELECT id FROM users WHERE username = ?1 OR (email IS NOT NULL AND twb_lower(email) = twb_lower(?1)) LIMIT 1",
                    [item],
                    |x| x.get(0),
                )
                .optional()?;
            match id {
                Some(id) => assignees.push(id),
                None => {
                    return Err(Error::field(
                        "assignees",
                        format!("Assignee '{item}' was not found."),
                    ));
                }
            }
        }
    }
    let priority = val_text(parsed, "priority")
        .map(twb_tasks::rules::Priority::parse)
        .transpose()?
        .unwrap_or(twb_tasks::rules::Priority::Medium);
    let default_billable = match val_text(parsed, "default_billable")
        .map(|s| s.to_ascii_lowercase())
    {
        Some(v) if v == "yes" || v == "true" || v == "1" => twb_tasks::rules::DefaultBillable::Yes,
        Some(v) if v == "no" || v == "false" || v == "0" => twb_tasks::rules::DefaultBillable::No,
        _ => twb_tasks::rules::DefaultBillable::Project,
    };
    let task = twb_tasks::store::create_task(
        tx,
        actor,
        twb_tasks::store::NewTask {
            name,
            project_id,
            description: val_text(parsed, "description").map(str::to_owned),
            priority,
            status: val_text(parsed, "status").map(str::to_owned),
            estimated_hours: parsed.get("estimated_hours").and_then(Val::as_dec),
            hourly_rate: parsed.get("hourly_rate").and_then(Val::as_dec),
            due_date: parsed.get("due_date").and_then(Val::as_date),
            assignee_ids: assignees,
            tags: val_text(parsed, "tags").map(str::to_owned),
            color: None,
            milestone_id: None,
            default_billable,
            custom_fields: None,
            created_by: Some(actor.id),
        },
    )?;
    history::record_created(tx, import_id, "task", task.id)?;
    Ok(())
}

fn apply_people(tx: &Tx, actor: &User, import_id: i64, parsed: &ParsedRow) -> Result<()> {
    let username = val_text(parsed, "username").unwrap_or("").to_owned();
    let role = val_text(parsed, "role").map(str::to_owned);
    let row = twb_users::store::create_user(
        tx,
        actor,
        twb_users::store::NewUser {
            username,
            full_name: val_text(parsed, "full_name").map(str::to_owned),
            email: val_text(parsed, "email").map(str::to_owned),
            role,
            roles: None,
            password_hash: None,
            force_password_change: true,
            is_active: val_bool(parsed, "active", true),
            invite: val_bool(parsed, "invite", false),
        },
    )?;
    history::record_created(tx, import_id, "user", row.id)?;
    Ok(())
}

fn apply_hours(tx: &Tx, actor: &User, import_id: i64, parsed: &ParsedRow) -> Result<()> {
    let owner = match resolve_user(tx, actor, val_text(parsed, "user"))? {
        Ok(u) => u,
        Err(message) => return Err(Error::field("user", message)),
    };
    let project_name = val_text(parsed, "project_name").unwrap_or("").to_owned();
    let client_name = {
        let given = val_text(parsed, "client_name").unwrap_or("");
        if given.is_empty() {
            project_name.clone()
        } else {
            given.to_owned()
        }
    };
    let billable = val_bool(parsed, "billable", true);
    let client_id = get_or_create_client(tx, actor, import_id, &client_name, true)?;
    let project_id = match find_project_by_name(tx, &project_name, Some(&client_name))? {
        Some((id, _, _, _)) => id,
        None => {
            if !actor.is_admin && !actor.can("create_projects") {
                return Err(Error::new(
                    StatusCode::FORBIDDEN,
                    "forbidden",
                    "You do not have permission to create projects.",
                ));
            }
            let project = twb_projects::store::create(
                tx,
                actor,
                twb_projects::store::NewProject {
                    name: project_name.clone(),
                    client_id: Some(client_id),
                    quote_id: None,
                    description: None,
                    billing_type: None,
                    billable: Some(billable),
                    is_fixed_fee: None,
                    hourly_rate: None,
                    billing_ref: None,
                    code: None,
                    status: None,
                    estimated_hours: None,
                    budget_amount: None,
                    budget_threshold_percent: None,
                    color: None,
                    custom_fields: None,
                },
            )?;
            history::record_created(tx, import_id, "project", project.id)?;
            project.id
        }
    };
    let task_id = match val_text(parsed, "task_name") {
        Some(task_name) => {
            let existing: Option<i64> = tx
                .query_row(
                    "SELECT id FROM tasks WHERE project_id = ?1 AND name = ?2 LIMIT 1",
                    params![project_id, task_name],
                    |x| x.get(0),
                )
                .optional()?;
            match existing {
                Some(id) => Some(id),
                None => {
                    let task = twb_tasks::save_task(
                        tx,
                        None,
                        twb_tasks::store::TaskSave {
                            id: None,
                            name: Some(task_name.to_owned()),
                            project_id: Some(project_id),
                            status: Some("in_progress".to_owned()),
                            created_by: Some(actor.id),
                            ..twb_tasks::store::TaskSave::default()
                        },
                    )?;
                    history::record_created(tx, import_id, "task", task.id)?;
                    Some(task.id)
                }
            }
        }
        None => None,
    };
    let start = parsed
        .get("start_time")
        .and_then(Val::as_instant)
        .ok_or_else(|| Error::field("start_time", "Start is required"))?;
    let end = match parsed.get("end_time").and_then(Val::as_instant) {
        Some(end) => end,
        None => {
            let hours = parsed
                .get("duration_hours")
                .and_then(Val::as_dec)
                .ok_or_else(|| Error::field("duration_hours", "Enter the duration in hours"))?;
            let seconds = (hours.raw() as i128 * 3600 + 5000) / 10000;
            start.add_seconds(seconds as i64)
        }
    };
    let entry = twb_time::store::save_entry(
        tx,
        actor,
        twb_time::store::NewEntry {
            user_id: (owner.id != actor.id).then_some(owner.id),
            project_id: Some(project_id),
            client_id: None,
            task_id,
            start_time: start,
            end_time: Some(end),
            duration_seconds: None,
            break_seconds: 0,
            notes: val_text(parsed, "notes").map(str::to_owned),
            tags: val_text(parsed, "tags").map(str::to_owned),
            source: "import".to_owned(),
            billable: Some(billable),
            paid: false,
            invoice_number: None,
            custom_fields: None,
            skip_requirements: true,
            skip_overlap: true,
            template_id: None,
        },
    )?;
    history::record_created(tx, import_id, "time_entry", entry.id)?;
    Ok(())
}

fn apply_expenses(tx: &Tx, actor: &User, import_id: i64, parsed: &ParsedRow) -> Result<()> {
    let owner = match resolve_user(tx, actor, val_text(parsed, "user"))? {
        Ok(u) => u,
        Err(message) => return Err(Error::field("user", message)),
    };
    let project_name = val_text(parsed, "project_name").unwrap_or("");
    let client_name = val_text(parsed, "client_name").unwrap_or("");
    let project_id = if project_name.is_empty() {
        None
    } else {
        find_project_by_name(tx, project_name, Some(client_name))?
            .map(|(id, _, _, _)| id)
            .or_else(|| {
                if client_name.is_empty() {
                    find_project_by_name(tx, project_name, None)
                        .ok()
                        .flatten()
                        .map(|(id, _, _, _)| id)
                } else {
                    None
                }
            })
    };
    let client_id = if client_name.is_empty() {
        None
    } else {
        find_client_id(tx, client_name)?
    };
    {
        let scope = actor.scope(tx)?;
        if let Some(pid) = project_id
            && !scope.allows_project(pid)
        {
            return Err(Error::not_found("Project not found"));
        }
        if let Some(cid) = client_id
            && !scope.allows_client(cid)
        {
            return Err(Error::not_found("Client not found"));
        }
    }
    let owner_today = tx.today_for(&owner)?;
    let expense_date = parsed
        .get("expense_date")
        .and_then(Val::as_date)
        .unwrap_or(owner_today);
    let currency = match val_text(parsed, "currency_code") {
        Some(code) => code.to_ascii_uppercase(),
        None => tx.setting::<String>("currency")?,
    };
    let tags: Vec<String> = val_text(parsed, "tags")
        .map(|s| {
            s.split(',')
                .map(str::trim)
                .filter(|t| !t.is_empty())
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    let values = twb_expenses::store::ExpenseValues {
        title: val_text(parsed, "title").unwrap_or("").to_owned(),
        description: val_text(parsed, "description").map(str::to_owned),
        category: val_text(parsed, "category").unwrap_or("").to_owned(),
        amount: parsed
            .get("amount")
            .and_then(Val::as_dec)
            .ok_or_else(|| Error::field("amount", "Amount is required"))?,
        currency_code: currency,
        tax_amount: parsed
            .get("tax_amount")
            .and_then(Val::as_dec)
            .unwrap_or(Dec4::ZERO),
        tax_rate: parsed
            .get("tax_rate")
            .and_then(Val::as_dec)
            .unwrap_or(Dec4::ZERO),
        quantity: parsed.get("quantity").and_then(Val::as_dec),
        unit: val_text(parsed, "unit").map(str::to_owned),
        unit_price: parsed.get("unit_price").and_then(Val::as_dec),
        payment_method: val_text(parsed, "payment_method").map(str::to_owned),
        payment_date: parsed.get("payment_date").and_then(Val::as_date),
        billable: val_bool(parsed, "billable", false),
        reimbursable: val_bool(parsed, "reimbursable", true),
        project_id,
        client_id,
        expense_date,
        receipt_path: None,
        receipt_number: val_text(parsed, "receipt_number").map(str::to_owned),
        vendor: val_text(parsed, "vendor").map(str::to_owned),
        notes: val_text(parsed, "notes").map(str::to_owned),
        tags,
    };
    let expense = twb_expenses::store::create(tx, owner.id, &values, None)?;
    history::record_created(tx, import_id, "expense", expense.id)?;
    Ok(())
}

fn apply_row(
    tx: &Tx,
    actor: &User,
    import_id: i64,
    import_type: &str,
    parsed: &ParsedRow,
    headers: &[String],
    row: &[String],
) -> Result<()> {
    match import_type {
        "clients" => apply_clients(tx, actor, import_id, parsed, headers, row),
        "projects" => apply_projects(tx, actor, import_id, parsed),
        "tasks" => apply_tasks(tx, actor, import_id, parsed),
        "people" => apply_people(tx, actor, import_id, parsed),
        "hours" => apply_hours(tx, actor, import_id, parsed),
        "expenses" => apply_expenses(tx, actor, import_id, parsed),
        _ => Err(Error::invalid("Choose what to import.")),
    }
}

// ---------------------------------------------------------------------------
// Preview and load
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, serde::Serialize, ts_rs::TS)]
pub struct PreviewRow {
    pub row_number: i64,
    pub ok: bool,
    pub skipped: bool,
    pub errors: Vec<String>,
    pub data: Value,
}

#[derive(Debug, Clone, serde::Serialize, ts_rs::TS)]
pub struct PreviewReply {
    pub upload_id: String,
    pub import_type: String,
    pub total: i64,
    pub valid: i64,
    pub invalid: i64,
    pub skipped: i64,
    pub rows: Vec<PreviewRow>,
    pub truncated: bool,
}

pub fn preview(
    r: &Reader,
    actor: &User,
    upload: &UploadRow,
    import_type: &str,
    mapping: &BTreeMap<String, Option<usize>>,
    opts: &Options,
) -> Result<PreviewReply> {
    let tz = r.office_zone()?;
    let defs =
        fields(import_type).ok_or_else(|| Error::field("import_type", "Choose what to import."))?;
    let missing: Vec<String> = defs
        .iter()
        .filter(|d| d.required && mapping.get(d.key).copied().flatten().is_none())
        .map(|d| d.label.to_owned())
        .collect();
    if !missing.is_empty() {
        let mut err = Error::field(
            "mapping",
            format!("Choose a column for: {}.", missing.join(", ")),
        );
        for field in defs
            .iter()
            .filter(|d| d.required && mapping.get(d.key).copied().flatten().is_none())
        {
            err = err.and_field(field.key, format!("{} is required", field.label));
        }
        return Err(err);
    }
    let mut rows_out = Vec::new();
    let (mut valid, mut invalid, mut skipped, mut truncated) = (0i64, 0i64, 0i64, false);
    for (i, row) in upload.rows.iter().enumerate() {
        let eval = evaluate(
            r,
            actor,
            import_type,
            &upload.headers,
            row,
            mapping,
            opts,
            tz,
        )?;
        if eval.skipped.is_some() {
            skipped += 1;
        } else if eval.errors.is_empty() {
            valid += 1;
        } else {
            invalid += 1;
        }
        if rows_out.len() < 500 {
            let mut errors = eval.errors.clone();
            if let Some(reason) = &eval.skipped {
                errors.push(reason.clone());
            }
            rows_out.push(PreviewRow {
                row_number: (i + 1) as i64,
                ok: eval.skipped.is_none() && eval.errors.is_empty(),
                skipped: eval.skipped.is_some(),
                errors,
                data: eval.data,
            });
        } else {
            truncated = true;
        }
    }
    Ok(PreviewReply {
        upload_id: String::new(),
        import_type: import_type.to_owned(),
        total: upload.rows.len() as i64,
        valid,
        invalid,
        skipped,
        rows: rows_out,
        truncated,
    })
}

#[derive(Debug, Clone, serde::Serialize, ts_rs::TS)]
pub struct ImportSummary {
    pub total: i64,
    pub successful: i64,
    pub failed: i64,
    pub skipped: i64,
    pub errors: Vec<String>,
}

#[derive(Debug, Clone, serde::Serialize, ts_rs::TS)]
pub struct LoadReply {
    pub success: bool,
    pub import_id: i64,
    pub summary: ImportSummary,
    pub record: ImportRecord,
}

#[allow(clippy::too_many_arguments)]
pub fn load_rows(
    tx: &Tx,
    actor: &User,
    stored_type: &str,
    kind: &str,
    source_file: &str,
    headers: &[String],
    rows: &[Vec<String>],
    mapping: &BTreeMap<String, Option<usize>>,
    opts: &Options,
) -> Result<LoadReply> {
    let tz = tx.office_zone()?;
    let defs = fields(kind).ok_or_else(|| Error::field("import_type", "Choose what to import."))?;
    let missing: Vec<String> = defs
        .iter()
        .filter(|d| d.required && mapping.get(d.key).copied().flatten().is_none())
        .map(|d| d.label.to_owned())
        .collect();
    if !missing.is_empty() {
        return Err(Error::field(
            "mapping",
            format!("Choose a column for: {}.", missing.join(", ")),
        ));
    }
    let import_id = history::create_import(tx, actor, stored_type, Some(source_file))?;
    history::start_import(tx, import_id)?;
    let total = rows.len() as i64;
    let mut successful = 0i64;
    let mut failed = 0i64;
    let mut skipped = 0i64;
    let mut messages: Vec<String> = Vec::new();
    for (i, row) in rows.iter().enumerate() {
        let row_number = i + 1;
        let row_json: Value = serde_json::to_value(row).unwrap_or(Value::Array(Vec::new()));
        let eval = match evaluate(tx, actor, kind, headers, row, mapping, opts, tz) {
            Ok(eval) => eval,
            Err(e) => {
                failed += 1;
                let message = format!("Row {row_number}: {}", e.message);
                history::add_import_error(tx, import_id, &message, Some(&row_json))?;
                if messages.len() < 10 {
                    messages.push(message);
                }
                continue;
            }
        };
        if let Some(reason) = eval.skipped {
            skipped += 1;
            let message = format!("Row {row_number}: {reason}");
            if messages.len() < 10 {
                messages.push(message);
            }
            continue;
        }
        if !eval.errors.is_empty() || eval.parsed.is_none() {
            failed += 1;
            let message = format!("Row {row_number}: {}", eval.errors.join("; "));
            history::add_import_error(tx, import_id, &message, Some(&row_json))?;
            if messages.len() < 10 {
                messages.push(message);
            }
            continue;
        }
        let parsed = eval.parsed.unwrap_or_default();
        tx.execute_batch("SAVEPOINT import_row")?;
        match apply_row(tx, actor, import_id, kind, &parsed, headers, row) {
            Ok(()) => {
                tx.execute_batch("RELEASE import_row")?;
                successful += 1;
            }
            Err(e) => {
                tx.execute_batch("ROLLBACK TO import_row; RELEASE import_row")?;
                failed += 1;
                let message = format!("Row {row_number}: {}", e.message);
                history::add_import_error(tx, import_id, &message, Some(&row_json))?;
                if messages.len() < 10 {
                    messages.push(message);
                }
            }
        }
    }
    history::progress_import(tx, import_id, total, successful, failed)?;
    if failed == 0 {
        history::complete_import(tx, import_id)?;
    } else if successful > 0 {
        history::partial_complete_import(tx, import_id)?;
    } else {
        history::fail_import(tx, import_id, Some("All records failed to import"))?;
    }
    let summary = ImportSummary {
        total,
        successful,
        failed,
        skipped,
        errors: messages,
    };
    history::set_import_summary(
        tx,
        import_id,
        &json!({
            "total": total,
            "successful": successful,
            "failed": failed,
            "skipped": skipped,
            "errors": summary.errors,
        }),
    )?;
    tx.event_for(
        "import.completed",
        json!({"id": import_id, "import_type": stored_type, "user_id": actor.id}),
        &Audience::new().user(actor.id),
    )?;
    let record = history::visible_import(tx, actor, import_id)?;
    Ok(LoadReply {
        success: true,
        import_id,
        summary,
        record,
    })
}

// ---------------------------------------------------------------------------
// Undo the whole load
// ---------------------------------------------------------------------------

fn restore_client(tx: &Tx, actor: &User, id: i64, before: &Value) -> Result<()> {
    let text = |key: &str| -> Option<Option<String>> {
        match before.get(key) {
            Some(Value::Null) | None => Some(None),
            Some(Value::String(s)) => Some(Some(s.clone())),
            Some(other) => Some(Some(other.to_string())),
        }
    };
    let dec = |key: &str| -> Option<Option<Dec4>> {
        match before.get(key) {
            Some(Value::Null) | None => Some(None),
            Some(Value::String(s)) => Some(Dec4::parse(s).ok()),
            Some(Value::Number(n)) => Some(Dec4::parse(&n.to_string()).ok()),
            _ => Some(None),
        }
    };
    let old_status = before.get("status").and_then(Value::as_str);
    let edit = twb_clients::store::ClientEdit {
        name: before
            .get("name")
            .and_then(Value::as_str)
            .map(str::to_owned),
        description: text("description"),
        contact_person: text("contact_person"),
        email: text("email"),
        phone: text("phone"),
        address: text("address"),
        street: text("street"),
        postcode: text("postcode"),
        city: text("city"),
        country: text("country"),
        vat_id: text("vat_id"),
        leitweg_id: text("leitweg_id"),
        sdi_codice_destinatario: text("sdi_codice_destinatario"),
        pec_email: text("pec_email"),
        codice_fiscale: text("codice_fiscale"),
        provincia: text("provincia"),
        default_hourly_rate: dec("default_hourly_rate"),
        prepaid_hours_monthly: dec("prepaid_hours_monthly"),
        prepaid_reset_day: before.get("prepaid_reset_day").and_then(Value::as_i64),
        custom_fields: Some(match before.get("custom_fields") {
            Some(Value::String(s)) => {
                serde_json::from_str::<twb_clients::store::CustomFields>(s).ok()
            }
            _ => None,
        }),
        ..twb_clients::store::ClientEdit::default()
    };
    twb_clients::store::update(tx, actor, id, edit)?;
    if let Some(status) = status_of_client(old_status) {
        twb_clients::store::set_status(tx, actor, id, status)?;
    }
    Ok(())
}

fn restore_contact(tx: &Tx, actor: &User, id: i64, before: &Value) -> Result<()> {
    let text = |key: &str| -> Option<Option<String>> {
        match before.get(key) {
            Some(Value::Null) | None => Some(None),
            Some(Value::String(s)) => Some(Some(s.clone())),
            Some(other) => Some(Some(other.to_string())),
        }
    };
    let edit = twb_clients::store::ContactEdit {
        first_name: before
            .get("first_name")
            .and_then(Value::as_str)
            .map(str::to_owned),
        last_name: before
            .get("last_name")
            .and_then(Value::as_str)
            .map(str::to_owned),
        email: text("email"),
        phone: text("phone"),
        mobile: text("mobile"),
        title: text("title"),
        department: text("department"),
        role: text("role"),
        is_primary: before.get("is_primary").and_then(Value::as_bool),
        address: text("address"),
        notes: text("notes"),
        tags: text("tags"),
    };
    twb_clients::store::update_contact(tx, actor, id, edit)?;
    Ok(())
}

pub fn undo(tx: &Tx, actor: &User, import_id: i64) -> Result<ImportRecord> {
    let record = history::visible_import(tx, actor, import_id)?;
    if record.undone_at.is_some() {
        return Err(Error::conflict("This import was already undone."));
    }
    if !record.can_undo {
        return Err(Error::conflict("This import has nothing to undo."));
    }
    struct Change {
        entity_type: String,
        entity_id: i64,
        action: String,
        before: Option<String>,
    }
    let changes: Vec<Change> = {
        let mut q = tx.prepare(
            "SELECT entity_type, entity_id, action, before_json FROM exchange_import_changes
             WHERE import_id = ?1 ORDER BY id DESC",
        )?;
        let rows = q.query_map([import_id], |x| {
            Ok(Change {
                entity_type: x.get(0)?,
                entity_id: x.get(1)?,
                action: x.get(2)?,
                before: x.get(3)?,
            })
        })?;
        rows.collect::<twb_core::rusqlite::Result<Vec<_>>>()?
    };
    let order = |kind: &str| -> i32 {
        match kind {
            "time_entry" => 0,
            "expense" => 1,
            "task" => 2,
            "project" => 3,
            "contact" => 4,
            "client" => 5,
            "user" => 6,
            _ => 7,
        }
    };
    let mut created: Vec<&Change> = changes.iter().filter(|c| c.action == "created").collect();
    created.sort_by_key(|c| (order(&c.entity_type), -c.entity_id));
    for change in created {
        match change.entity_type.as_str() {
            "time_entry" => {
                twb_time::store::delete_entry(tx, actor, change.entity_id, Some("import undo"))?;
            }
            "expense" => {
                if let Some(old) = twb_expenses::store::find(tx, change.entity_id)? {
                    twb_expenses::store::hard_delete(tx, &old)?;
                }
            }
            "task" => {
                twb_tasks::store::delete(tx, actor, change.entity_id)?;
            }
            "project" => {
                twb_projects::store::delete(tx, actor, change.entity_id)?;
            }
            "contact" => {
                twb_clients::store::delete_contact(tx, actor, change.entity_id)?;
            }
            "client" => {
                twb_clients::store::delete(tx, actor, change.entity_id)?;
            }
            "user" => {
                if !actor.is_admin {
                    return Err(Error::forbidden());
                }
                twb_users::store::delete_user(tx, actor, change.entity_id)?;
            }
            _ => {}
        }
    }
    for change in changes.iter().filter(|c| c.action == "updated") {
        let before: Value = change
            .before
            .as_deref()
            .and_then(|s| serde_json::from_str(s).ok())
            .unwrap_or(Value::Null);
        match change.entity_type.as_str() {
            "client" => restore_client(tx, actor, change.entity_id, &before)?,
            "contact" => restore_contact(tx, actor, change.entity_id, &before)?,
            _ => {}
        }
    }
    history::mark_undone(tx, import_id)?;
    tx.event_for(
        "import.undone",
        json!({"id": import_id, "import_type": record.import_type, "user_id": actor.id}),
        &Audience::new().user(actor.id),
    )?;
    history::visible_import(tx, actor, import_id)
}

// ---------------------------------------------------------------------------
// Toggl import helpers
// ---------------------------------------------------------------------------

pub fn toggl_start(tx: &Tx, actor: &User, source: &str) -> Result<i64> {
    let id = history::create_import(tx, actor, "toggl", Some(source))?;
    history::start_import(tx, id)?;
    Ok(id)
}

pub fn toggl_fail(tx: &Tx, import_id: i64, message: &str) -> Result<()> {
    history::fail_import(tx, import_id, Some(message))
}

pub fn toggl_projects_map(projects: &Value) -> HashMap<i64, Value> {
    let mut map = HashMap::new();
    if let Some(list) = projects.as_array() {
        for item in list {
            if let Some(id) = item.get("id").and_then(Value::as_i64) {
                map.insert(id, item.clone());
            }
        }
    }
    map
}

pub fn toggl_apply(
    tx: &Tx,
    actor: &User,
    import_id: i64,
    entries: &[Value],
    projects: &HashMap<i64, Value>,
) -> Result<LoadReply> {
    let tz = tx.office_zone()?;
    let total = entries.len() as i64;
    let mut successful = 0i64;
    let mut failed = 0i64;
    let mut messages: Vec<String> = Vec::new();
    for (i, entry) in entries.iter().enumerate() {
        let duration_seconds = entry.get("duration").and_then(Value::as_i64).unwrap_or(0);
        if duration_seconds < 0 {
            // A running timer is not imported.
            continue;
        }
        tx.execute_batch("SAVEPOINT toggl_row")?;
        let outcome: Result<()> = (|| {
            let start_raw = entry
                .get("start")
                .and_then(Value::as_str)
                .ok_or_else(|| Error::invalid("The entry has no start time."))?;
            let start = rules::parse_instant(start_raw, tz)
                .ok_or_else(|| Error::invalid("The entry start time cannot be read."))?;
            let stop_raw = entry.get("stop").and_then(Value::as_str);
            let end = match stop_raw {
                Some(s) if !s.is_empty() => rules::parse_instant(s, tz),
                _ if duration_seconds > 0 => Some(start.add_seconds(duration_seconds)),
                _ => None,
            };
            let Some(end) = end else {
                return Err(Error::invalid("The entry has no end time."));
            };
            let project_id = entry
                .get("project_id")
                .or_else(|| entry.get("pid"))
                .and_then(Value::as_i64);
            let toggl_project = project_id.and_then(|id| projects.get(&id));
            let project_name = toggl_project
                .and_then(|p| p.get("name"))
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
                .or_else(|| {
                    entry
                        .get("project_name")
                        .and_then(Value::as_str)
                        .filter(|s| !s.trim().is_empty())
                })
                .unwrap_or("Imported Project")
                .trim()
                .to_owned();
            let client_name = toggl_project
                .and_then(|p| p.get("client_name"))
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
                .unwrap_or(&project_name)
                .trim()
                .to_owned();
            let project_billable = toggl_project
                .and_then(|p| p.get("billable"))
                .and_then(Value::as_bool)
                .unwrap_or(true);
            let entry_billable = entry
                .get("billable")
                .and_then(Value::as_bool)
                .unwrap_or(true);
            let client_id = get_or_create_client(tx, actor, import_id, &client_name, true)?;
            let local_project_id =
                match find_project_by_name(tx, &project_name, Some(&client_name))? {
                    Some((id, _, _, _)) => id,
                    None => {
                        if !actor.is_admin && !actor.can("create_projects") {
                            return Err(Error::new(
                                StatusCode::FORBIDDEN,
                                "forbidden",
                                "You do not have permission to create projects.",
                            ));
                        }
                        let created = twb_projects::store::create(
                            tx,
                            actor,
                            twb_projects::store::NewProject {
                                name: project_name.clone(),
                                client_id: Some(client_id),
                                quote_id: None,
                                description: None,
                                billing_type: None,
                                billable: Some(project_billable),
                                is_fixed_fee: None,
                                hourly_rate: None,
                                billing_ref: None,
                                code: None,
                                status: None,
                                estimated_hours: None,
                                budget_amount: None,
                                budget_threshold_percent: None,
                                color: None,
                                custom_fields: None,
                            },
                        )?;
                        history::record_created(tx, import_id, "project", created.id)?;
                        created.id
                    }
                };
            let notes = entry
                .get("description")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned);
            let tags = entry
                .get("tags")
                .and_then(Value::as_array)
                .map(|list| {
                    list.iter()
                        .filter_map(Value::as_str)
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .collect::<Vec<_>>()
                        .join(",")
                })
                .filter(|s| !s.is_empty());
            let saved = twb_time::store::save_entry(
                tx,
                actor,
                twb_time::store::NewEntry {
                    user_id: None,
                    project_id: Some(local_project_id),
                    client_id: None,
                    task_id: None,
                    start_time: start,
                    end_time: Some(end),
                    duration_seconds: None,
                    break_seconds: 0,
                    notes,
                    tags,
                    source: "toggl".to_owned(),
                    billable: Some(entry_billable),
                    paid: false,
                    invoice_number: None,
                    custom_fields: None,
                    skip_requirements: true,
                    skip_overlap: true,
                    template_id: None,
                },
            )?;
            history::record_created(tx, import_id, "time_entry", saved.id)?;
            Ok(())
        })();
        match outcome {
            Ok(()) => {
                tx.execute_batch("RELEASE toggl_row")?;
                successful += 1;
            }
            Err(e) => {
                tx.execute_batch("ROLLBACK TO toggl_row; RELEASE toggl_row")?;
                failed += 1;
                let message = format!("Entry {}: import failed", i + 1);
                history::add_import_error(tx, import_id, &message, Some(entry))?;
                if messages.len() < 10 {
                    messages.push(message);
                }
                let _ = e;
            }
        }
    }
    history::progress_import(tx, import_id, total, successful, failed)?;
    if failed == 0 {
        history::complete_import(tx, import_id)?;
    } else if successful > 0 {
        history::partial_complete_import(tx, import_id)?;
    } else {
        history::fail_import(tx, import_id, Some("All records failed to import"))?;
    }
    let summary = ImportSummary {
        total,
        successful,
        failed,
        skipped: 0,
        errors: messages,
    };
    history::set_import_summary(
        tx,
        import_id,
        &json!({
            "total": summary.total,
            "successful": summary.successful,
            "failed": summary.failed,
            "errors": summary.errors,
        }),
    )?;
    tx.event_for(
        "import.completed",
        json!({"id": import_id, "import_type": "toggl", "user_id": actor.id}),
        &Audience::new().user(actor.id),
    )?;
    let record = history::visible_import(tx, actor, import_id)?;
    Ok(LoadReply {
        success: true,
        import_id,
        summary,
        record,
    })
}
