//! Load a fetched Harvest account export into the database (`app/services/harvest_move/load.py`).

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

use chrono::NaiveTime;
use serde_json::{Map, Value, json};
use twb_core::rusqlite::{OptionalExtension, params};
use twb_core::{Change, Date, Dec4, Error, Instant, Result, Tx};
use twb_expenses::harvest::{CopiedReceipt, ReceiptCopyTask};

use crate::report::{
    AmountSide, HarvestAdministrator, HoursSide, KindCounts, RateDifferenceExample,
    RateDifferences, ReceiptsSide, Report, RunningTimer, UninvoicedHours, WrongRateRow,
};

pub const HANDLED_RESOURCES: [&str; 10] = [
    "users",
    "billable_rates",
    "cost_rates",
    "clients",
    "contacts",
    "projects",
    "user_assignments",
    "task_assignments",
    "tasks",
    "time_entries",
];
pub const MONEY_HANDLED_RESOURCES: [&str; 4] = [
    "expense_categories",
    "expenses",
    "invoices",
    "invoice_payments",
];
pub const READ_ONLY_RESOURCES: [&str; 1] = ["company"];
pub const RATE_STORAGE_STEP_DECIMALS: u32 = 4;

const PROJECT_FACT_KEYS: [&str; 16] = [
    "currency",
    "starts_on",
    "ends_on",
    "fee",
    "fee_schedule",
    "milestones",
    "budget_by",
    "budget",
    "cost_budget",
    "budget_is_monthly",
    "tags",
    "bill_by",
    "notify_when_over_budget",
    "over_budget_notification_percentage",
    "is_fixed_fee",
    "code",
];
const RATE_DIFFERENCE_EXAMPLES: usize = 50;

// ---------------------------------------------------------------------------
// Small value helpers
// ---------------------------------------------------------------------------

pub fn text_value(value: Option<&Value>, trim: bool) -> Option<String> {
    let value = value?;
    let text = match value {
        Value::Null => return None,
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        Value::Bool(b) => (if *b { "True" } else { "False" }).to_owned(),
        _ => return None,
    };
    let text = if trim { text.trim().to_owned() } else { text };
    if text.is_empty() { None } else { Some(text) }
}

pub fn id_str(value: Option<&Value>) -> Option<String> {
    let value = value?;
    match value {
        Value::Null => None,
        Value::String(s) => {
            let t = s.trim();
            (!t.is_empty()).then(|| t.to_owned())
        }
        Value::Number(n) if n.is_i64() || n.is_u64() => Some(n.to_string()),
        _ => None,
    }
}

pub fn linked_id(row: &Value, key: &str) -> Option<String> {
    let reference = row.get(key)?;
    if !reference.is_object() {
        return None;
    }
    id_str(reference.get("id"))
}

pub fn ref_id(value: Option<&Value>) -> Option<String> {
    let reference = value?;
    if !reference.is_object() {
        return None;
    }
    id_str(reference.get("id"))
}

/// The decimal text of a JSON value, or `None` when it is not a number.
pub fn raw_dec_text(value: Option<&Value>) -> Option<String> {
    let value = value?;
    match value {
        Value::Null => None,
        Value::Number(n) => Some(n.to_string()),
        Value::String(s) => {
            let t = s.trim();
            (!t.is_empty()).then(|| t.to_owned())
        }
        _ => None,
    }
}

pub fn dec_of(value: Option<&Value>) -> Option<Dec4> {
    raw_dec_text(value).and_then(|text| Dec4::parse(&text).ok())
}

pub fn dec_or_zero(value: Option<&Value>) -> Dec4 {
    dec_of(value).unwrap_or(Dec4::ZERO)
}

pub fn bool_of(value: Option<&Value>, default: bool) -> bool {
    match value {
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_i64().is_some_and(|v| v != 0),
        Some(Value::String(s)) => {
            matches!(s.trim().to_ascii_lowercase().as_str(), "true" | "1" | "yes")
        }
        _ => default,
    }
}

/// Numbers in the map facts become strings, as old `_json_facts` did with Decimal.
pub fn json_facts(value: &Value) -> Value {
    match value {
        Value::Number(n) => {
            if n.is_f64() {
                Value::String(n.to_string())
            } else {
                value.clone()
            }
        }
        Value::Array(list) => Value::Array(list.iter().map(json_facts).collect()),
        Value::Object(map) => {
            let mut out = Map::new();
            for (k, v) in map {
                out.insert(k.clone(), json_facts(v));
            }
            Value::Object(out)
        }
        other => other.clone(),
    }
}

pub fn decimals_of(text: &str) -> usize {
    match text.split_once('.') {
        Some((_, frac)) => frac.trim_end_matches('0').len(),
        None => 0,
    }
}

pub fn has_more_than_decimals(value: Option<&Value>, n: usize) -> bool {
    raw_dec_text(value).is_some_and(|text| decimals_of(&text) > n)
}

pub fn round_half_up_int(value: &Dec4) -> i64 {
    let raw = value.raw();
    let sign = if raw < 0 { -1 } else { 1 };
    (raw.abs() + 5_000) / 10_000 * sign
}

pub fn parse_date_value(value: Option<&Value>) -> std::result::Result<Option<Date>, String> {
    let Some(text) = text_value(value, true) else {
        return Ok(None);
    };
    let head: String = text.chars().take(10).collect();
    Date::parse(&head)
        .map(Some)
        .map_err(|_| format!("'{text}' is not an ISO date"))
}

pub fn safe_date(value: Option<&Value>) -> Option<Date> {
    parse_date_value(value).ok().flatten()
}

fn parse_clock(value: Option<&Value>) -> std::result::Result<Option<NaiveTime>, String> {
    let Some(text) = text_value(value, true) else {
        return Ok(None);
    };
    let compact: String = text
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect::<String>()
        .to_ascii_lowercase();
    let (clock, ampm) = if let Some(rest) = compact.strip_suffix("am") {
        (rest, Some(false))
    } else if let Some(rest) = compact.strip_suffix("pm") {
        (rest, Some(true))
    } else {
        (compact.as_str(), None)
    };
    let Some((hour_text, minute_text)) = clock.split_once(':') else {
        return Err(format!("'{text}' is not a recognized time"));
    };
    let Ok(hour) = hour_text.parse::<u32>() else {
        return Err(format!("'{text}' is not a recognized time"));
    };
    let Ok(minute) = minute_text.parse::<u32>() else {
        return Err(format!("'{text}' is not a recognized time"));
    };
    if minute > 59 {
        return Err(format!("'{text}' is not a recognized time"));
    }
    let hour24 = match ampm {
        Some(pm) => {
            if !(1..=12).contains(&hour) {
                return Err(format!("'{text}' is not a recognized time"));
            }
            if pm {
                if hour == 12 { 12 } else { hour + 12 }
            } else if hour == 12 {
                0
            } else {
                hour
            }
        }
        None => {
            if hour > 23 {
                return Err(format!("'{text}' is not a recognized time"));
            }
            hour
        }
    };
    Ok(NaiveTime::from_hms_opt(hour24, minute, 0))
}

fn duration_seconds_from_hours(hours: Dec4) -> i64 {
    let raw = hours.raw();
    if raw <= 0 {
        return 0;
    }
    ((raw as i128 * 3600 + 5000) / 10000) as i64
}

// ---------------------------------------------------------------------------
// The load context
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Default)]
pub struct MapRow {
    pub local_id: Option<i64>,
    pub data: Option<Value>,
}

pub struct Context {
    pub folder: PathBuf,
    pub account_id: String,
    pub admin_user_id: i64,
    pub resources: Value,
    pub raw: HashMap<String, Vec<Value>>,
    pub map: HashMap<(String, String), MapRow>,
    pub warnings: Vec<String>,
    pub today: Date,
    pub default_currency: String,
    pub created: KindCounts,
    pub already_there: KindCounts,
    pub skipped: KindCounts,
    pub running_timers: Vec<RunningTimer>,
    pub harvest_administrators: Vec<HarvestAdministrator>,
    pub approval_feature: bool,
    pub files_index: Value,
    pub money_raw: Value,
    pub receipt_copy_tasks: Vec<ReceiptCopyTask>,
    pub receipt_missing_ids: Vec<String>,
}

impl Context {
    pub fn map_local(&self, kind: &str, harvest_id: &str) -> Option<i64> {
        self.map
            .get(&(kind.to_owned(), harvest_id.to_owned()))
            .and_then(|m| m.local_id)
    }

    pub fn map_data(&self, kind: &str, harvest_id: &str) -> Option<&Value> {
        self.map
            .get(&(kind.to_owned(), harvest_id.to_owned()))
            .and_then(|m| m.data.as_ref())
    }

    pub fn add_map(
        &mut self,
        tx: &Tx,
        kind: &str,
        harvest_id: &str,
        local_id: i64,
        data: Option<Value>,
    ) -> Result<()> {
        let key = (kind.to_owned(), harvest_id.to_owned());
        if self.map.contains_key(&key) {
            return Ok(());
        }
        let facts = data.as_ref().map(json_facts);
        let text = facts.as_ref().map(|v| v.to_string());
        tx.execute(
            "INSERT INTO harvest_import_map (account_id, kind, harvest_id, local_id, data, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![self.account_id, kind, harvest_id, local_id, text, tx.now()],
        )?;
        self.map.insert(
            key,
            MapRow {
                local_id: Some(local_id),
                data: facts,
            },
        );
        Ok(())
    }

    pub fn add_map_data(&mut self, kind: &str, harvest_id: &str, data: Value) {
        let key = (kind.to_owned(), harvest_id.to_owned());
        if let Some(entry) = self.map.get_mut(&key) {
            entry.data = Some(json_facts(&data));
            return;
        }
        self.map.insert(
            key,
            MapRow {
                local_id: None,
                data: Some(json_facts(&data)),
            },
        );
    }
}

fn exists_in(tx: &Tx, table: &str, id: i64) -> Result<bool> {
    Ok(tx.query_row(
        &format!("SELECT EXISTS (SELECT 1 FROM {table} WHERE id = ?1)"),
        [id],
        |r| r.get(0),
    )?)
}

fn rows_of<'a>(raw: &'a HashMap<String, Vec<Value>>, name: &str) -> Vec<&'a Value> {
    raw.get(name)
        .map(|rows| rows.iter().filter(|r| r.is_object()).collect())
        .unwrap_or_default()
}

fn rows_by_user(raw: &HashMap<String, Vec<Value>>, name: &str) -> HashMap<String, Vec<Value>> {
    let mut grouped: HashMap<String, Vec<Value>> = HashMap::new();
    for row in rows_of(raw, name) {
        if let Some(user_id) = id_str(row.get("_user_id")) {
            grouped.entry(user_id).or_default().push(row.clone());
        }
    }
    grouped
}

pub(crate) fn fit_text(
    ctx: &mut Context,
    field: &str,
    value: Option<&Value>,
    limit: usize,
    drop_if_too_long: bool,
    record: &str,
) -> (Option<String>, bool) {
    let Some(text) = text_value(value, true) else {
        return (None, false);
    };
    if text.chars().count() <= limit {
        return (Some(text), false);
    }
    if drop_if_too_long {
        ctx.warnings.push(format!(
            "Harvest {record}: {field} is longer than the {limit}-character limit and was left empty."
        ));
        return (None, true);
    }
    ctx.warnings.push(format!(
        "Harvest {record}: {field} is longer than the {limit}-character limit and was shortened."
    ));
    (Some(text.chars().take(limit).collect()), true)
}

pub(crate) fn log_created(
    tx: &Tx,
    entity: &'static str,
    id: i64,
    name: &str,
    after: Value,
) -> Result<()> {
    tx.log(
        Change::created(entity, id, name)
            .describe("Loaded from Harvest")
            .after(&after),
    )
}

fn read_json_file(path: &Path) -> Result<Value> {
    let bytes = std::fs::read(path).map_err(Error::internal)?;
    serde_json::from_slice(&bytes).map_err(Error::internal)
}

type PreparedExport = (String, Value, HashMap<String, Vec<Value>>, Vec<String>);

fn prepare_export(folder: &Path) -> Result<PreparedExport> {
    let manifest = read_json_file(&folder.join("manifest.json"))
        .map_err(|_| Error::invalid("Harvest export manifest must be a JSON object"))?;
    let Some(manifest_obj) = manifest.as_object() else {
        return Err(Error::invalid(
            "Harvest export manifest must be a JSON object",
        ));
    };
    if manifest_obj.get("complete").and_then(Value::as_bool) != Some(true) {
        return Err(Error::invalid(
            "Harvest export is incomplete; run harvest-fetch again",
        ));
    }
    let format = manifest_obj.get("format");
    let format_ok = matches!(format, Some(Value::Number(n)) if n.as_i64() == Some(1));
    if !format_ok {
        return Err(Error::invalid(format!(
            "Unsupported Harvest export format: {}",
            format.map(|v| v.to_string()).unwrap_or_default()
        )));
    }
    let Some(account_id) = manifest_obj
        .get("account_id")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return Err(Error::invalid("Harvest export manifest has no account_id"));
    };
    let Some(resources) = manifest_obj.get("resources").filter(|v| v.is_object()) else {
        return Err(Error::invalid(
            "Harvest export manifest resources must be a JSON object",
        ));
    };
    let mut raw: HashMap<String, Vec<Value>> = HashMap::new();
    let mut warnings = Vec::new();
    for name in HANDLED_RESOURCES {
        let meta = resources.get(name).and_then(Value::as_object);
        if meta
            .and_then(|m| m.get("available"))
            .and_then(Value::as_bool)
            == Some(false)
        {
            raw.insert(name.to_owned(), Vec::new());
            continue;
        }
        let file_name = meta
            .and_then(|m| m.get("file"))
            .and_then(Value::as_str)
            .map(str::to_owned)
            .unwrap_or_else(|| format!("{name}.json"));
        let path = folder.join(file_name);
        if !path.exists() {
            if meta.is_some_and(|m| !m.is_empty()) {
                return Err(Error::invalid(format!(
                    "Harvest resource file is missing: {}",
                    path.display()
                )));
            }
            raw.insert(name.to_owned(), Vec::new());
            continue;
        }
        let payload = read_json_file(&path)?;
        let Some(list) = payload.as_array() else {
            return Err(Error::invalid(format!(
                "Harvest resource '{name}' must be a JSON list"
            )));
        };
        raw.insert(name.to_owned(), list.clone());
    }
    for (name, meta) in resources.as_object().into_iter().flatten() {
        if !HANDLED_RESOURCES.contains(&name.as_str()) {
            continue;
        }
        if meta.get("available").and_then(Value::as_bool) == Some(false) {
            let reason = meta
                .get("error")
                .and_then(Value::as_str)
                .unwrap_or("not available");
            warnings.push(format!(
                "Harvest resource '{name}' was not available: {reason}"
            ));
        }
    }
    Ok((account_id.to_owned(), resources.clone(), raw, warnings))
}

// ---------------------------------------------------------------------------
// Load steps
// ---------------------------------------------------------------------------

fn load_users(tx: &Tx, ctx: &mut Context) -> Result<()> {
    let raw_users: Vec<Value> = rows_of(&ctx.raw, "users").into_iter().cloned().collect();
    let billable_by_user = rows_by_user(&ctx.raw, "billable_rates");
    let cost_by_user = rows_by_user(&ctx.raw, "cost_rates");

    let mut users_by_email: HashMap<String, Vec<i64>> = HashMap::new();
    let mut used_usernames: HashSet<String> = HashSet::new();
    let mut q = tx.prepare("SELECT id, username, email FROM users")?;
    let rows = q.query_map([], |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, Option<String>>(2)?,
        ))
    })?;
    for row in rows {
        let (id, username, email) = row?;
        used_usernames.insert(username.to_lowercase());
        if let Some(email) = email.filter(|e| !e.trim().is_empty()) {
            users_by_email
                .entry(email.trim().to_lowercase())
                .or_default()
                .push(id);
        }
    }
    drop(q);

    for row in &raw_users {
        let Some(harvest_id) = id_str(row.get("id")) else {
            ctx.skipped.bump("users");
            ctx.warnings
                .push("Skipped a Harvest user without an id".to_owned());
            continue;
        };
        let raw_email = text_value(row.get("email"), true).unwrap_or_default();
        let (email, email_cut) = fit_text(
            ctx,
            "email",
            row.get("email"),
            200,
            true,
            &format!("user {harvest_id}"),
        );
        let first = text_value(row.get("first_name"), true).unwrap_or_default();
        let last = text_value(row.get("last_name"), true).unwrap_or_default();
        let full = [first, last]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" ");
        let raw_full = (!full.is_empty()).then_some(full.clone());
        let full_value = raw_full.as_ref().map(|s| Value::String(s.clone()));
        let (full_name, full_cut) = fit_text(
            ctx,
            "full_name",
            full_value.as_ref(),
            200,
            false,
            &format!("user {harvest_id}"),
        );
        let mut user_data = json!({
            "weekly_capacity": row.get("weekly_capacity"),
            "access_roles": row.get("access_roles").cloned().unwrap_or_else(|| json!([])),
            "cost_rates": cost_by_user.get(&harvest_id).cloned().unwrap_or_default(),
            "billable_rates": billable_by_user.get(&harvest_id).cloned().unwrap_or_default(),
        });
        if email_cut {
            user_data["email"] = Value::String(raw_email.clone());
        }
        if full_cut {
            user_data["full_name"] = Value::String(full.clone());
        }
        let local_user: i64;
        if let Some(existing) = ctx
            .map_local("user", &harvest_id)
            .filter(|id| exists_in(tx, "users", *id).unwrap_or(false))
        {
            local_user = existing;
            ctx.already_there.bump("users");
        } else {
            let matches = users_by_email
                .get(&raw_email.to_lowercase())
                .cloned()
                .unwrap_or_default();
            if raw_email.is_empty() {
                // No email: never matches.
            }
            if matches.len() == 1 && !raw_email.is_empty() {
                local_user = matches[0];
                ctx.already_there.bump("users");
            } else {
                let username = unique_username(&raw_email, &harvest_id, &used_usernames);
                let is_active = bool_of(row.get("is_active"), true);
                let password_hash = twb_core::auth::hash_password(&twb_core::auth::random_token())
                    .map_err(Error::internal)?;
                let now = tx.now();
                tx.execute(
                    "INSERT INTO users (username, email, full_name, role, created_at, is_active, password_hash,
                         email_notifications, auth_provider)
                     VALUES (?1, ?2, ?3, 'user', ?4, ?5, ?6, 0, 'local')",
                    params![username, email, full_name, now, is_active, password_hash],
                )?;
                local_user = tx.last_insert_rowid();
                used_usernames.insert(username.to_lowercase());
                ctx.created.bump("users");
                log_created(
                    tx,
                    "user",
                    local_user,
                    &username,
                    json!({"username": username, "email": email}),
                )?;
                if matches.len() > 1 {
                    ctx.warnings.push(format!(
                        "Harvest user {harvest_id} has email '{raw_email}', which matches multiple local users; a new regular user was created instead."
                    ));
                }
            }
        }
        ctx.add_map(tx, "user", &harvest_id, local_user, Some(user_data))?;
        if row
            .get("access_roles")
            .and_then(Value::as_array)
            .is_some_and(|roles| roles.iter().any(|r| r.as_str() == Some("administrator")))
        {
            let username: Option<String> = tx
                .query_row(
                    "SELECT username FROM users WHERE id = ?1",
                    [local_user],
                    |r| r.get(0),
                )
                .optional()?;
            ctx.harvest_administrators.push(HarvestAdministrator {
                id: row.get("id").cloned().unwrap_or(Value::Null),
                email: (!raw_email.is_empty()).then_some(raw_email.clone()),
                name: raw_full.clone(),
                username,
            });
        }
    }
    Ok(())
}

fn unique_username(email: &str, harvest_id: &str, used: &HashSet<String>) -> String {
    let raw = email.trim().to_lowercase();
    let base = if let Some((before, _)) = raw.split_once('@') {
        before.trim().to_owned()
    } else {
        raw
    };
    let base = if base.is_empty() {
        format!("harvest-user-{harvest_id}")
    } else {
        base
    };
    let base: String = base.chars().take(80).collect();
    let mut candidate = base.clone();
    let mut number = 2;
    while used.contains(&candidate.to_lowercase()) {
        let suffix = format!("-{number}");
        let cut: String = base.chars().take(80 - suffix.len()).collect();
        candidate = format!("{}{suffix}", cut.trim_end_matches('-'));
        number += 1;
    }
    candidate
}

fn unique_client_name(base: &str, harvest_id: &str, used: &HashSet<String>) -> String {
    let suffix = format!(" (Harvest {harvest_id})");
    let make = |extra: &str| -> String {
        let room = 200usize
            .saturating_sub(suffix.chars().count() + extra.chars().count())
            .max(1);
        let cut: String = base.chars().take(room).collect();
        format!("{}{suffix}{extra}", cut.trim_end())
    };
    let mut candidate = make("");
    let mut number = 2;
    while used.contains(&candidate.to_lowercase()) {
        candidate = make(&format!(" {number}"));
        number += 1;
    }
    candidate
}

fn load_cost_rates(tx: &Tx, ctx: &mut Context) -> Result<()> {
    let raw = rows_of(&ctx.raw, "cost_rates")
        .into_iter()
        .cloned()
        .collect::<Vec<_>>();
    let mut existing: HashSet<(i64, Option<Date>)> = HashSet::new();
    let mut q = tx.prepare("SELECT user_id, start_date FROM user_cost_rates")?;
    let rows = q.query_map([], |r| {
        Ok((r.get::<_, i64>(0)?, r.get::<_, Option<Date>>(1)?))
    })?;
    for row in rows {
        existing.insert(row?);
    }
    drop(q);
    let has_entries: bool =
        tx.query_row("SELECT EXISTS (SELECT 1 FROM time_entries)", [], |r| {
            r.get(0)
        })?;
    for row in &raw {
        let Some(user_harvest_id) = id_str(row.get("_user_id")) else {
            continue;
        };
        let Some(user_id) = ctx.map_local("user", &user_harvest_id) else {
            continue;
        };
        let Some(mut amount) = dec_of(row.get("amount")) else {
            continue;
        };
        if amount.is_negative() {
            continue;
        }
        if has_more_than_decimals(row.get("amount"), 4) {
            amount = amount.round_to(4)?;
        }
        let Ok(Some(start_date)) = parse_date_value(row.get("start_date")) else {
            continue;
        };
        if existing.contains(&(user_id, Some(start_date))) {
            continue;
        }
        if !has_entries {
            twb_prices::costs::set_cost_rate(tx, user_id, amount, Some(start_date), false)?;
        } else {
            tx.execute(
                "INSERT INTO user_cost_rates (user_id, cost_rate, start_date, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?4)",
                params![user_id, amount, start_date, tx.now()],
            )?;
            let id = tx.last_insert_rowid();
            log_created(
                tx,
                "user_cost_rate",
                id,
                "cost",
                json!({"user_id": user_id}),
            )?;
        }
        existing.insert((user_id, Some(start_date)));
    }
    Ok(())
}

fn load_clients(tx: &Tx, ctx: &mut Context) -> Result<()> {
    let raw = rows_of(&ctx.raw, "clients")
        .into_iter()
        .cloned()
        .collect::<Vec<_>>();
    let mut client_names: HashSet<String> = HashSet::new();
    let mut q = tx.prepare("SELECT name FROM clients")?;
    let rows = q.query_map([], |r| r.get::<_, String>(0))?;
    for row in rows {
        client_names.insert(row?.to_lowercase());
    }
    drop(q);
    let now = tx.now();
    for row in &raw {
        let Some(harvest_id) = id_str(row.get("id")) else {
            ctx.skipped.bump("clients");
            ctx.warnings
                .push("Skipped a Harvest client without an id".to_owned());
            continue;
        };
        if ctx
            .map
            .contains_key(&("client".to_owned(), harvest_id.clone()))
        {
            ctx.already_there.bump("clients");
            continue;
        }
        let raw_name = text_value(row.get("name"), true).unwrap_or_default();
        let base_name: String = if raw_name.is_empty() {
            format!("Harvest Client {harvest_id}")
        } else {
            raw_name.chars().take(200).collect()
        };
        let base_name = base_name.trim_end().to_owned();
        let base_name = if base_name.is_empty() {
            format!("Harvest Client {harvest_id}")
        } else {
            base_name
        };
        let mut final_name = base_name.clone();
        if client_names.contains(&base_name.to_lowercase()) {
            final_name = unique_client_name(&base_name, &harvest_id, &client_names);
            ctx.warnings.push(format!(
                "Client '{base_name}' already exists; Harvest client {harvest_id} was imported as '{final_name}'."
            ));
        }
        let address = text_value(row.get("address"), true);
        let status = if bool_of(row.get("is_active"), true) {
            "active"
        } else {
            "inactive"
        };
        tx.execute(
            "INSERT INTO clients (name, address, created_by, status, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?5)",
            params![final_name, address, ctx.admin_user_id, status, now],
        )?;
        let id = tx.last_insert_rowid();
        client_names.insert(final_name.to_lowercase());
        ctx.add_map(
            tx,
            "client",
            &harvest_id,
            id,
            Some(json!({"currency": row.get("currency")})),
        )?;
        ctx.created.bump("clients");
        log_created(tx, "client", id, &final_name, json!({"name": final_name}))?;
    }
    Ok(())
}

fn load_contacts(tx: &Tx, ctx: &mut Context) -> Result<()> {
    let raw = rows_of(&ctx.raw, "contacts")
        .into_iter()
        .cloned()
        .collect::<Vec<_>>();
    let now = tx.now();
    for row in &raw {
        let Some(harvest_id) = id_str(row.get("id")) else {
            ctx.skipped.bump("contacts");
            ctx.warnings
                .push("Skipped a Harvest contact without an id".to_owned());
            continue;
        };
        if ctx
            .map
            .contains_key(&("contact".to_owned(), harvest_id.clone()))
        {
            ctx.already_there.bump("contacts");
            continue;
        }
        let client_harvest_id = linked_id(row, "client");
        let client_id = client_harvest_id
            .as_deref()
            .and_then(|id| ctx.map_local("client", id));
        let Some(client_id) = client_id.filter(|id| exists_in(tx, "clients", *id).unwrap_or(false))
        else {
            ctx.skipped.bump("contacts");
            ctx.warnings.push(format!(
                "Skipped Harvest contact {harvest_id}: its client is not in the import."
            ));
            continue;
        };
        let record = format!("contact {harvest_id}");
        let (first_name, first_cut) = fit_text(
            ctx,
            "first_name",
            row.get("first_name"),
            100,
            false,
            &record,
        );
        let (last_name, last_cut) =
            fit_text(ctx, "last_name", row.get("last_name"), 100, false, &record);
        let (email, email_cut) = fit_text(ctx, "email", row.get("email"), 200, true, &record);
        let (phone, phone_cut) =
            fit_text(ctx, "phone", row.get("phone_office"), 50, false, &record);
        let (mobile, mobile_cut) =
            fit_text(ctx, "mobile", row.get("phone_mobile"), 50, false, &record);
        let (title, title_cut) = fit_text(ctx, "title", row.get("title"), 100, false, &record);
        tx.execute(
            "INSERT INTO contacts (client_id, first_name, last_name, created_by, email, phone, mobile, title,
                 role, is_active, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 'contact', 1, ?9, ?9)",
            params![
                client_id,
                first_name.unwrap_or_default(),
                last_name.unwrap_or_default(),
                ctx.admin_user_id,
                email,
                phone,
                mobile,
                title,
                now
            ],
        )?;
        let id = tx.last_insert_rowid();
        let mut extras = Map::new();
        if first_cut {
            extras.insert(
                "first_name".to_owned(),
                Value::String(text_value(row.get("first_name"), false).unwrap_or_default()),
            );
        }
        if last_cut {
            extras.insert(
                "last_name".to_owned(),
                Value::String(text_value(row.get("last_name"), false).unwrap_or_default()),
            );
        }
        if email_cut {
            extras.insert(
                "email".to_owned(),
                Value::String(text_value(row.get("email"), false).unwrap_or_default()),
            );
        }
        if phone_cut {
            extras.insert(
                "phone".to_owned(),
                Value::String(text_value(row.get("phone_office"), false).unwrap_or_default()),
            );
        }
        if mobile_cut {
            extras.insert(
                "mobile".to_owned(),
                Value::String(text_value(row.get("phone_mobile"), false).unwrap_or_default()),
            );
        }
        if title_cut {
            extras.insert(
                "title".to_owned(),
                Value::String(text_value(row.get("title"), false).unwrap_or_default()),
            );
        }
        if row.get("fax").is_some_and(|v| !v.is_null())
            && text_value(row.get("fax"), true).is_some()
        {
            extras.insert(
                "fax".to_owned(),
                row.get("fax").cloned().unwrap_or(Value::Null),
            );
        }
        let data = (!extras.is_empty()).then_some(Value::Object(extras));
        ctx.add_map(tx, "contact", &harvest_id, id, data)?;
        ctx.created.bump("contacts");
        log_created(
            tx,
            "contact",
            id,
            &harvest_id,
            json!({"client_id": client_id}),
        )?;
    }
    Ok(())
}

fn project_extra_data(
    row: &Value,
    harvest_id: &str,
    bill_by: &str,
    task_assignments_by_project: &HashMap<String, Vec<&Value>>,
    tasks_by_id: &HashMap<String, &Value>,
    user_assignments_by_project: &HashMap<String, Vec<&Value>>,
) -> (Value, Vec<String>) {
    let mut data = Map::new();
    let mut warnings = Vec::new();
    let name = text_value(row.get("name"), true)
        .unwrap_or_else(|| format!("Harvest Project {harvest_id}"));
    for key in PROJECT_FACT_KEYS {
        if let Some(value) = row.get(key) {
            data.insert(key.to_owned(), json_facts(value));
        }
    }
    if let Some(value) = row.get("is_fixed_fee") {
        data.insert("is_fixed_fee".to_owned(), json_facts(value));
    }
    let mut user_budgets = Vec::new();
    for assignment in user_assignments_by_project
        .get(harvest_id)
        .into_iter()
        .flatten()
    {
        if assignment.get("budget").is_none()
            || assignment.get("budget").is_some_and(Value::is_null)
        {
            continue;
        }
        if let Some(user_id) = linked_id(assignment, "user") {
            user_budgets.push(json!({"user_id": user_id, "budget": assignment.get("budget")}));
        }
    }
    if !user_budgets.is_empty() {
        data.insert("user_budgets".to_owned(), Value::Array(user_budgets));
    }
    let budget_by = text_value(row.get("budget_by"), true).unwrap_or_default();
    let budget_by_key = budget_by.to_lowercase();
    let mut unsupported = Vec::new();
    if !matches!(
        budget_by_key.as_str(),
        "" | "none" | "project" | "project_cost"
    ) {
        unsupported.push(format!("budget type '{budget_by}'"));
    }
    let fee = dec_of(row.get("fee"));
    if !bool_of(row.get("is_fixed_fee"), false) && fee.is_some_and(|f| !f.is_zero()) {
        unsupported.push(format!("fee {}", fee.unwrap()));
    }
    if bool_of(row.get("budget_is_monthly"), false) {
        warnings.push(format!(
            "Project '{name}' has budget_is_monthly in Harvest: the budget starts again each month. That does not mean monthly fees; Time Will Bill does not reset budgets monthly, so the setting is kept in the import map."
        ));
    }
    if !unsupported.is_empty() {
        warnings.push(format!(
            "Project '{name}' has Harvest budget settings that Time Will Bill did not apply: {}.",
            unsupported.join(", ")
        ));
    }
    if bill_by.to_lowercase() == "tasks" {
        let mut task_rates = Vec::new();
        for assignment in task_assignments_by_project
            .get(harvest_id)
            .into_iter()
            .flatten()
        {
            let task_id = linked_id(assignment, "task");
            let task_global = task_id
                .as_deref()
                .and_then(|id| tasks_by_id.get(id).copied());
            let task_obj = assignment.get("task").filter(|v| v.is_object());
            let task_id_value = task_obj
                .and_then(|t| t.get("id"))
                .cloned()
                .or_else(|| task_id.clone().map(Value::String))
                .unwrap_or(Value::Null);
            let task_name = task_obj
                .and_then(|t| t.get("name"))
                .cloned()
                .or_else(|| task_global.and_then(|g| g.get("name")).cloned())
                .unwrap_or(Value::Null);
            task_rates.push(json!({
                "task_id": task_id_value,
                "task": task_name,
                "hourly_rate": assignment.get("hourly_rate").cloned().unwrap_or(Value::Null),
                "billable": assignment.get("billable").cloned().unwrap_or(Value::Null),
                "is_active": assignment.get("is_active").cloned().unwrap_or(Value::Null),
            }));
        }
        data.insert("bill_by".to_owned(), Value::String("Tasks".to_owned()));
        data.insert("task_rates".to_owned(), Value::Array(task_rates));
    }
    (Value::Object(data), warnings)
}

fn load_projects(tx: &Tx, ctx: &mut Context) -> Result<()> {
    let raw_projects: Vec<Value> = rows_of(&ctx.raw, "projects").into_iter().cloned().collect();
    let raw_task_assignments: Vec<Value> = rows_of(&ctx.raw, "task_assignments")
        .into_iter()
        .cloned()
        .collect();
    let raw_user_assignments: Vec<Value> = rows_of(&ctx.raw, "user_assignments")
        .into_iter()
        .cloned()
        .collect();
    let raw_tasks: Vec<Value> = rows_of(&ctx.raw, "tasks").into_iter().cloned().collect();
    let tasks_by_id: HashMap<String, &Value> = raw_tasks
        .iter()
        .filter_map(|row| id_str(row.get("id")).map(|id| (id, row)))
        .collect();
    let mut task_assignments_by_project: HashMap<String, Vec<&Value>> = HashMap::new();
    for row in &raw_task_assignments {
        if let Some(project_id) = linked_id(row, "project") {
            task_assignments_by_project
                .entry(project_id)
                .or_default()
                .push(row);
        }
    }
    let mut user_assignments_by_project: HashMap<String, Vec<&Value>> = HashMap::new();
    for row in &raw_user_assignments {
        if let Some(project_id) = linked_id(row, "project") {
            user_assignments_by_project
                .entry(project_id)
                .or_default()
                .push(row);
        }
    }
    let mut project_codes: HashSet<String> = HashSet::new();
    let mut q = tx.prepare("SELECT code FROM projects WHERE code IS NOT NULL")?;
    let rows = q.query_map([], |r| r.get::<_, String>(0))?;
    for row in rows {
        project_codes.insert(row?.to_lowercase());
    }
    drop(q);
    let now = tx.now();
    for row in &raw_projects {
        let Some(harvest_id) = id_str(row.get("id")) else {
            ctx.skipped.bump("projects");
            ctx.warnings
                .push("Skipped a Harvest project without an id".to_owned());
            continue;
        };
        let client_harvest_id = linked_id(row, "client");
        let client_id = client_harvest_id
            .as_deref()
            .and_then(|id| ctx.map_local("client", id))
            .filter(|id| exists_in(tx, "clients", *id).unwrap_or(false));
        if ctx
            .map
            .contains_key(&("project".to_owned(), harvest_id.clone()))
        {
            ctx.already_there.bump("projects");
            continue;
        }
        let raw_name = text_value(row.get("name"), true).unwrap_or_default();
        let name: String = if raw_name.is_empty() {
            format!("Harvest Project {harvest_id}")
        } else {
            raw_name.chars().take(200).collect()
        };
        let name = name.trim_end().to_owned();
        let name = if name.is_empty() {
            format!("Harvest Project {harvest_id}")
        } else {
            name
        };
        let bill_by = text_value(row.get("bill_by"), true).unwrap_or_default();
        let Some(client_id) = client_id else {
            ctx.skipped.bump("projects");
            ctx.warnings.push(format!(
                "Skipped Harvest project {harvest_id} ('{name}'): its client is not in the import."
            ));
            continue;
        };
        let (mut project_data, project_warnings) = project_extra_data(
            row,
            &harvest_id,
            &bill_by,
            &task_assignments_by_project,
            &tasks_by_id,
            &user_assignments_by_project,
        );
        ctx.warnings.extend(project_warnings);
        let raw_code = text_value(row.get("code"), true).unwrap_or_default();
        let mut final_code: Option<String> = None;
        if !raw_code.is_empty() {
            if raw_code.chars().count() > 20 {
                project_data["code"] = Value::String(raw_code.clone());
                ctx.warnings.push(format!(
                    "Project '{name}': code '{raw_code}' was not imported because it is longer than 20 characters."
                ));
            } else if project_codes.contains(&raw_code.to_lowercase()) {
                project_data["code"] = Value::String(raw_code.clone());
                ctx.warnings.push(format!(
                    "Project '{name}': code '{raw_code}' was not imported because it is already in use."
                ));
            } else {
                final_code = Some(raw_code.clone());
                project_codes.insert(raw_code.to_lowercase());
            }
        }
        let billable = bool_of(row.get("is_billable"), true);
        let fixed = bool_of(row.get("is_fixed_fee"), false);
        let status = if bool_of(row.get("is_active"), true) {
            "active"
        } else {
            "archived"
        };
        let mut estimated_hours: Option<Dec4> = None;
        let mut budget_amount: Option<Dec4> = None;
        let budget_by = text_value(row.get("budget_by"), true)
            .unwrap_or_default()
            .to_lowercase();
        if budget_by == "project" {
            estimated_hours = dec_of(row.get("budget"));
        } else if budget_by == "project_cost" {
            budget_amount = dec_of(row.get("cost_budget"));
        }
        let threshold = dec_of(row.get("over_budget_notification_percentage"))
            .map(|p| round_half_up_int(&p).clamp(1, 100))
            .unwrap_or(80);
        let hourly_rate = if bill_by.to_lowercase() == "project" {
            dec_of(row.get("hourly_rate"))
        } else {
            None
        };
        let archived_at = if status == "archived" {
            Some(now)
        } else {
            None
        };
        tx.execute(
            "INSERT INTO projects (name, client_id, description, billable, is_fixed_fee, hourly_rate, code,
                 status, estimated_hours, budget_amount, budget_threshold_percent, created_at, updated_at,
                 archived_at, archived_by, created_by)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?12, ?13, ?14, ?15)",
            params![
                name,
                client_id,
                row.get("notes").and_then(|v| v.as_str()),
                billable,
                fixed,
                hourly_rate,
                final_code,
                status,
                estimated_hours,
                budget_amount,
                threshold,
                now,
                archived_at,
                archived_at.map(|_| ctx.admin_user_id),
                ctx.admin_user_id
            ],
        )?;
        let id = tx.last_insert_rowid();
        ctx.add_map(tx, "project", &harvest_id, id, Some(project_data))?;
        ctx.created.bump("projects");
        log_created(
            tx,
            "project",
            id,
            &name,
            json!({"name": name, "client_id": client_id}),
        )?;
    }
    Ok(())
}

fn load_tasks(tx: &Tx, ctx: &mut Context) -> Result<()> {
    let raw_task_assignments: Vec<Value> = rows_of(&ctx.raw, "task_assignments")
        .into_iter()
        .cloned()
        .collect();
    let raw_tasks: Vec<Value> = rows_of(&ctx.raw, "tasks").into_iter().cloned().collect();
    let raw_time_entries: Vec<Value> = rows_of(&ctx.raw, "time_entries")
        .into_iter()
        .cloned()
        .collect();
    let raw_projects: Vec<Value> = rows_of(&ctx.raw, "projects").into_iter().cloned().collect();
    let tasks_by_id: HashMap<String, &Value> = raw_tasks
        .iter()
        .filter_map(|row| id_str(row.get("id")).map(|id| (id, row)))
        .collect();
    let project_bill_by: HashMap<String, String> = raw_projects
        .iter()
        .filter_map(|row| {
            id_str(row.get("id")).map(|id| {
                (
                    id,
                    text_value(row.get("bill_by"), true)
                        .unwrap_or_default()
                        .to_lowercase(),
                )
            })
        })
        .collect();
    struct Meta<'a> {
        assignment: Option<&'a Value>,
        task_global: Option<&'a Value>,
        task_name: String,
    }
    let mut order: Vec<(String, String)> = Vec::new();
    let mut pair_meta: HashMap<(String, String), Meta<'_>> = HashMap::new();
    let task_name = |container: &Value, task_global: Option<&Value>, task_id: &str| -> String {
        let task = container.get("task").filter(|v| v.is_object());
        task.and_then(|t| t.get("name"))
            .and_then(Value::as_str)
            .or_else(|| {
                task_global
                    .and_then(|g| g.get("name"))
                    .and_then(Value::as_str)
            })
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| format!("Task {task_id}"))
    };
    for row in &raw_task_assignments {
        let (Some(project_id), Some(task_id)) = (linked_id(row, "project"), linked_id(row, "task"))
        else {
            continue;
        };
        let global = tasks_by_id.get(&task_id).copied();
        let name = task_name(row, global, &task_id);
        let key = (project_id.clone(), task_id.clone());
        if !pair_meta.contains_key(&key) {
            order.push(key.clone());
        }
        pair_meta.insert(
            key,
            Meta {
                assignment: Some(row),
                task_global: global,
                task_name: name,
            },
        );
    }
    for row in &raw_time_entries {
        let (Some(project_id), Some(task_id)) = (linked_id(row, "project"), linked_id(row, "task"))
        else {
            continue;
        };
        let key = (project_id.clone(), task_id.clone());
        if pair_meta.contains_key(&key) {
            continue;
        }
        let global = tasks_by_id.get(&task_id).copied();
        let name = task_name(row, global, &task_id);
        order.push(key.clone());
        pair_meta.insert(
            key,
            Meta {
                assignment: None,
                task_global: global,
                task_name: name,
            },
        );
    }
    let now = tx.now();
    let mut rounded_task_rate_count = 0i64;
    for (project_harvest_id, task_harvest_id) in order {
        let map_harvest_id = format!("{project_harvest_id}:{task_harvest_id}");
        if ctx
            .map
            .contains_key(&("project_task".to_owned(), map_harvest_id.clone()))
        {
            ctx.already_there.bump("tasks");
            continue;
        }
        let project_id = ctx
            .map_local("project", &project_harvest_id)
            .filter(|id| exists_in(tx, "projects", *id).unwrap_or(false));
        let Some(project_id) = project_id else {
            ctx.skipped.bump("tasks");
            ctx.warnings.push(format!(
                "Skipped Harvest task {map_harvest_id}: its project is not in the import."
            ));
            continue;
        };
        let Some(meta) = pair_meta.get(&(project_harvest_id.clone(), task_harvest_id.clone()))
        else {
            continue;
        };
        let assignment = meta.assignment;
        let task_global = meta.task_global;
        let assignment_active = assignment
            .and_then(|a| a.get("is_active"))
            .and_then(Value::as_bool);
        let is_active = assignment_active.unwrap_or_else(|| {
            task_global
                .and_then(|g| g.get("is_active"))
                .and_then(Value::as_bool)
                .unwrap_or(true)
        });
        let mut task_name: String = meta.task_name.chars().take(200).collect();
        task_name = task_name.trim_end().to_owned();
        if task_name.is_empty() {
            task_name = format!("Task {task_harvest_id}");
        }
        let mut task_hourly_rate: Option<Dec4> = None;
        if project_bill_by.get(&project_harvest_id).map(String::as_str) == Some("tasks")
            && let Some(a) = assignment
            && let Some(raw_rate) = dec_of(a.get("hourly_rate"))
        {
            let rounded = raw_rate.round_to(2)?;
            if rounded != raw_rate {
                rounded_task_rate_count += 1;
            }
            task_hourly_rate = Some(rounded);
        }
        let status = if is_active { "todo" } else { "done" };
        tx.execute(
            "INSERT INTO tasks (project_id, name, status, hourly_rate, created_by, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6)",
            params![project_id, task_name, status, task_hourly_rate, ctx.admin_user_id, now],
        )?;
        let id = tx.last_insert_rowid();
        let task_data = if let Some(a) = assignment {
            json!({
                "hourly_rate": a.get("hourly_rate").cloned().unwrap_or(Value::Null),
                "budget": a.get("budget").cloned().unwrap_or(Value::Null),
                "billable": a.get("billable").cloned().unwrap_or(Value::Null),
                "is_active": a.get("is_active").cloned().unwrap_or(Value::Null),
            })
        } else {
            json!({
                "is_active": task_global.and_then(|g| g.get("is_active")).cloned().unwrap_or(Value::Null),
                "billable_by_default": task_global.and_then(|g| g.get("billable_by_default")).cloned().unwrap_or(Value::Null),
                "default_hourly_rate": task_global.and_then(|g| g.get("default_hourly_rate")).cloned().unwrap_or(Value::Null),
            })
        };
        ctx.add_map(tx, "project_task", &map_harvest_id, id, Some(task_data))?;
        ctx.created.bump("tasks");
        log_created(
            tx,
            "task",
            id,
            &task_name,
            json!({"project_id": project_id}),
        )?;
    }
    if rounded_task_rate_count == 1 {
        ctx.warnings.push(
            "1 Harvest task assignment hourly rate was rounded to 2 decimals on the task."
                .to_owned(),
        );
    } else if rounded_task_rate_count > 1 {
        ctx.warnings.push(format!(
            "{rounded_task_rate_count} Harvest task assignment hourly rates were rounded to 2 decimals on the tasks."
        ));
    }
    Ok(())
}

#[derive(Debug, Clone)]
struct Window {
    from: Option<Date>,
    to: Option<Date>,
}

fn ranges_overlap(a: &Window, b: &Window) -> bool {
    let a_start = a.from;
    let a_end = a.to;
    let b_start = b.from;
    let b_end = b.to;
    let start_ok = match (a_start, b_end) {
        (Some(x), Some(y)) => x <= y,
        _ => true,
    };
    let end_ok = match (b_start, a_end) {
        (Some(x), Some(y)) => x <= y,
        _ => true,
    };
    start_ok && end_ok
}

fn overlaps_any(from: Option<Date>, to: Option<Date>, existing: &[Window]) -> bool {
    let candidate = Window { from, to };
    existing.iter().any(|w| ranges_overlap(&candidate, w))
}

fn non_overlapping_rate_windows(rows: &[Value]) -> Vec<(Value, Option<Date>, Option<Date>)> {
    let mut parsed: Vec<(Value, Option<Date>, Option<Date>)> = Vec::new();
    for row in rows {
        let (Ok(start), Ok(end)) = (
            parse_date_value(row.get("start_date")),
            parse_date_value(row.get("end_date")),
        ) else {
            continue;
        };
        if let (Some(s), Some(e)) = (start, end)
            && s > e
        {
            continue;
        }
        parsed.push((row.clone(), start, end));
    }
    parsed.sort_by_key(|(_, start, end)| {
        (
            start.unwrap_or(
                Date::parse("0000-01-01")
                    .unwrap_or(safe_date(None).unwrap_or(Date::parse("2026-01-01").unwrap())),
            ),
            end.unwrap_or(Date::parse("9999-12-31").unwrap_or(Date::parse("2026-01-01").unwrap())),
        )
    });
    let mut windows = Vec::new();
    let min_date = Date::parse("0000-01-01").unwrap();
    for (index, (row, start, mut end)) in parsed.iter().cloned().enumerate() {
        let current_start = start.unwrap_or(min_date);
        if index + 1 < parsed.len() {
            let next_start = parsed[index + 1].1;
            if next_start.is_none() || next_start.unwrap_or(min_date) <= current_start {
                continue;
            }
            if end.is_none() || end.unwrap_or(min_date) >= next_start.unwrap_or(min_date) {
                end = Some(next_start.unwrap().add_days(-1));
            }
        }
        if let (Some(s), Some(e)) = (start, end)
            && e < s
        {
            continue;
        }
        windows.push((row, start, end));
    }
    windows
}

#[allow(clippy::too_many_arguments)]
fn insert_rate_override(
    tx: &Tx,
    ctx: &mut Context,
    existing_windows: &mut HashMap<(i64, i64), Vec<Window>>,
    project_id: i64,
    user_id: i64,
    map_harvest_id: &str,
    rate_value: Dec4,
    from: Option<Date>,
    to: Option<Date>,
    data: Value,
) -> Result<()> {
    let input = twb_prices::lines::LineInput {
        user_id: Some(Some(user_id)),
        hourly_rate: Some(serde_json::to_value(rate_value).unwrap_or(Value::Null)),
        effective_from: from.map(|d| d.to_string()),
        effective_to: to.map(|d| d.to_string()),
    };
    let line = twb_prices::lines::add(
        tx,
        twb_prices::lines::List::Project,
        Some(project_id),
        &input,
    )?;
    existing_windows
        .entry((project_id, user_id))
        .or_default()
        .push(Window { from, to });
    ctx.add_map(tx, "rate_override", map_harvest_id, line.id, Some(data))?;
    ctx.created.bump("rates");
    Ok(())
}

fn load_rates(tx: &Tx, ctx: &mut Context) -> Result<()> {
    let raw_projects: Vec<Value> = rows_of(&ctx.raw, "projects").into_iter().cloned().collect();
    let raw_user_assignments: Vec<Value> = rows_of(&ctx.raw, "user_assignments")
        .into_iter()
        .cloned()
        .collect();
    let raw_users: Vec<Value> = rows_of(&ctx.raw, "users").into_iter().cloned().collect();
    let billable_by_user = rows_by_user(&ctx.raw, "billable_rates");
    let users_by_harvest_id: HashMap<String, &Value> = raw_users
        .iter()
        .filter_map(|row| id_str(row.get("id")).map(|id| (id, row)))
        .collect();
    let mut user_assignments_by_project: HashMap<String, Vec<&Value>> = HashMap::new();
    for row in &raw_user_assignments {
        if let Some(project_id) = linked_id(row, "project") {
            user_assignments_by_project
                .entry(project_id)
                .or_default()
                .push(row);
        }
    }
    let mut existing_windows: HashMap<(i64, i64), Vec<Window>> = HashMap::new();
    let mut q = tx.prepare("SELECT project_id, user_id, effective_from, effective_to FROM rate_overrides WHERE user_id IS NOT NULL")?;
    let rows = q.query_map([], |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, i64>(1)?,
            r.get::<_, Option<Date>>(2)?,
            r.get::<_, Option<Date>>(3)?,
        ))
    })?;
    for row in rows {
        let (project_id, user_id, from, to) = row?;
        existing_windows
            .entry((project_id, user_id))
            .or_default()
            .push(Window { from, to });
    }
    drop(q);
    let mut seen_rate_map_ids: HashSet<String> = HashSet::new();
    for project_row in &raw_projects {
        let Some(project_harvest_id) = id_str(project_row.get("id")) else {
            continue;
        };
        if text_value(project_row.get("bill_by"), true)
            .unwrap_or_default()
            .to_lowercase()
            != "people"
        {
            continue;
        }
        let Some(project_id) = ctx
            .map_local("project", &project_harvest_id)
            .filter(|id| exists_in(tx, "projects", *id).unwrap_or(false))
        else {
            continue;
        };
        let assignments: Vec<Value> = user_assignments_by_project
            .get(&project_harvest_id)
            .map(|v| v.iter().map(|x| (*x).clone()).collect())
            .unwrap_or_default();
        for assignment in &assignments {
            let Some(user_harvest_id) = linked_id(assignment, "user") else {
                continue;
            };
            let Some(user_id) = ctx
                .map_local("user", &user_harvest_id)
                .filter(|id| exists_in(tx, "users", *id).unwrap_or(false))
            else {
                ctx.skipped.bump("rates");
                ctx.warnings.push(format!(
                    "Skipped a Harvest rate for project {project_harvest_id}: its user is not in the import."
                ));
                continue;
            };
            if bool_of(assignment.get("use_default_rates"), false) {
                let rate_rows = billable_by_user
                    .get(&user_harvest_id)
                    .cloned()
                    .unwrap_or_default();
                if !rate_rows.is_empty() {
                    for (window_index, (rate_row, effective_from, effective_to)) in
                        non_overlapping_rate_windows(&rate_rows)
                            .into_iter()
                            .enumerate()
                    {
                        let rate_harvest_id = id_str(rate_row.get("id"));
                        let source_id = rate_harvest_id
                            .clone()
                            .unwrap_or_else(|| format!("row-{window_index}"));
                        let map_harvest_id =
                            format!("{project_harvest_id}:{user_harvest_id}:{source_id}");
                        if ctx
                            .map
                            .contains_key(&("rate_override".to_owned(), map_harvest_id.clone()))
                            || seen_rate_map_ids.contains(&map_harvest_id)
                        {
                            ctx.already_there.bump("rates");
                            continue;
                        }
                        let Some(rate_value) = dec_of(rate_row.get("amount")) else {
                            ctx.skipped.bump("rates");
                            ctx.warnings.push(format!(
                                "Skipped Harvest billable rate {} for user {user_harvest_id}: no rate value.",
                                rate_harvest_id.unwrap_or_default()
                            ));
                            continue;
                        };
                        if overlaps_any(
                            effective_from,
                            effective_to,
                            existing_windows
                                .get(&(project_id, user_id))
                                .map(Vec::as_slice)
                                .unwrap_or(&[]),
                        ) {
                            ctx.skipped.bump("rates");
                            ctx.warnings.push(format!(
                                "Skipped overlapping Harvest billable rate {} for project {project_harvest_id} and user {user_harvest_id}.",
                                rate_harvest_id.unwrap_or_default()
                            ));
                            continue;
                        }
                        let data = json!({
                            "amount": rate_row.get("amount"),
                            "start_date": rate_row.get("start_date"),
                            "end_date": rate_row.get("end_date"),
                        });
                        insert_rate_override(
                            tx,
                            ctx,
                            &mut existing_windows,
                            project_id,
                            user_id,
                            &map_harvest_id,
                            rate_value,
                            effective_from,
                            effective_to,
                            data,
                        )?;
                        seen_rate_map_ids.insert(map_harvest_id);
                    }
                } else {
                    let map_harvest_id = format!("{project_harvest_id}:{user_harvest_id}:default");
                    if ctx
                        .map
                        .contains_key(&("rate_override".to_owned(), map_harvest_id.clone()))
                        || seen_rate_map_ids.contains(&map_harvest_id)
                    {
                        ctx.already_there.bump("rates");
                        continue;
                    }
                    let user_row = users_by_harvest_id
                        .get(&user_harvest_id)
                        .copied()
                        .unwrap_or(&Value::Null);
                    let Some(default_rate) = dec_of(user_row.get("default_hourly_rate")) else {
                        ctx.skipped.bump("rates");
                        ctx.warnings.push(format!(
                            "Skipped Harvest default rate for user {user_harvest_id} on project {project_harvest_id}: no default_hourly_rate."
                        ));
                        continue;
                    };
                    if overlaps_any(
                        None,
                        None,
                        existing_windows
                            .get(&(project_id, user_id))
                            .map(Vec::as_slice)
                            .unwrap_or(&[]),
                    ) {
                        ctx.skipped.bump("rates");
                        ctx.warnings.push(format!(
                            "Skipped overlapping Harvest default rate for project {project_harvest_id} and user {user_harvest_id}."
                        ));
                        continue;
                    }
                    let data = json!({
                        "amount": user_row.get("default_hourly_rate"),
                        "start_date": null,
                        "end_date": null,
                    });
                    insert_rate_override(
                        tx,
                        ctx,
                        &mut existing_windows,
                        project_id,
                        user_id,
                        &map_harvest_id,
                        default_rate,
                        None,
                        None,
                        data,
                    )?;
                    seen_rate_map_ids.insert(map_harvest_id);
                }
            } else {
                let assignment_id =
                    id_str(assignment.get("id")).unwrap_or_else(|| "assignment".to_owned());
                let map_harvest_id =
                    format!("{project_harvest_id}:{user_harvest_id}:assignment:{assignment_id}");
                if ctx
                    .map
                    .contains_key(&("rate_override".to_owned(), map_harvest_id.clone()))
                    || seen_rate_map_ids.contains(&map_harvest_id)
                {
                    ctx.already_there.bump("rates");
                    continue;
                }
                let Some(rate_value) = dec_of(assignment.get("hourly_rate")) else {
                    ctx.skipped.bump("rates");
                    ctx.warnings.push(format!(
                        "Skipped Harvest assignment rate for project {project_harvest_id} and user {user_harvest_id}: no hourly_rate."
                    ));
                    continue;
                };
                if overlaps_any(
                    None,
                    None,
                    existing_windows
                        .get(&(project_id, user_id))
                        .map(Vec::as_slice)
                        .unwrap_or(&[]),
                ) {
                    ctx.skipped.bump("rates");
                    ctx.warnings.push(format!(
                        "Skipped overlapping Harvest assignment rate for project {project_harvest_id} and user {user_harvest_id}."
                    ));
                    continue;
                }
                let data = json!({
                    "hourly_rate": assignment.get("hourly_rate"),
                    "use_default_rates": false,
                });
                insert_rate_override(
                    tx,
                    ctx,
                    &mut existing_windows,
                    project_id,
                    user_id,
                    &map_harvest_id,
                    rate_value,
                    None,
                    None,
                    data,
                )?;
                seen_rate_map_ids.insert(map_harvest_id);
            }
        }
    }
    Ok(())
}

fn load_time_entries(tx: &Tx, ctx: &mut Context) -> Result<()> {
    let raw_time_entries: Vec<Value> = rows_of(&ctx.raw, "time_entries")
        .into_iter()
        .cloned()
        .collect();
    let tz = tx.office_zone()?;
    let now = tx.now();
    let mut rounded_hours_count = 0i64;
    let mut exact_hours_total = Dec4::ZERO;
    let mut rounded_hours_total = Dec4::ZERO;
    let mut precision_rate_ids: Vec<String> = Vec::new();
    for row in &raw_time_entries {
        let Some(harvest_id) = id_str(row.get("id")) else {
            ctx.skipped.bump("time_entries");
            ctx.warnings
                .push("Skipped a Harvest time entry without an id".to_owned());
            continue;
        };
        if ctx
            .map
            .contains_key(&("time_entry".to_owned(), harvest_id.clone()))
        {
            ctx.already_there.bump("time_entries");
            continue;
        }
        if bool_of(row.get("is_running"), false) {
            ctx.skipped.bump("time_entries");
            ctx.running_timers.push(RunningTimer {
                id: row.get("id").cloned().unwrap_or(Value::Null),
                user_id: linked_id(row, "user"),
                project_id: linked_id(row, "project"),
                spent_date: text_value(row.get("spent_date"), true),
                hours: dec_or_zero(row.get("hours")),
            });
            continue;
        }
        let user_harvest_id = linked_id(row, "user");
        let user_id = user_harvest_id
            .as_deref()
            .and_then(|id| ctx.map_local("user", id))
            .filter(|id| exists_in(tx, "users", *id).unwrap_or(false));
        let Some(user_id) = user_id else {
            ctx.skipped.bump("time_entries");
            ctx.warnings.push(format!(
                "Skipped Harvest time entry {harvest_id}: its user is not in the import."
            ));
            continue;
        };
        let project_harvest_id = linked_id(row, "project");
        let mut project_id = project_harvest_id
            .as_deref()
            .and_then(|id| ctx.map_local("project", id))
            .filter(|id| exists_in(tx, "projects", *id).unwrap_or(false));
        let mut client_id: Option<i64> = None;
        if project_id.is_none() {
            client_id = linked_id(row, "client")
                .as_deref()
                .and_then(|id| ctx.map_local("client", id))
                .filter(|id| exists_in(tx, "clients", *id).unwrap_or(false));
        }
        if project_id.is_none() && client_id.is_none() {
            ctx.skipped.bump("time_entries");
            ctx.warnings.push(format!(
                "Skipped Harvest time entry {harvest_id}: its project or client is not in the import."
            ));
            continue;
        }
        if project_id.is_some_and(|id| !exists_in(tx, "projects", id).unwrap_or(false)) {
            project_id = None;
        }
        let mut task_id: Option<i64> = None;
        if let (Some(pid), Some(task_harvest_id)) = (&project_harvest_id, linked_id(row, "task"))
            && project_id.is_some()
        {
            let key = format!("{pid}:{task_harvest_id}");
            task_id = ctx
                .map_local("project_task", &key)
                .filter(|id| exists_in(tx, "tasks", *id).unwrap_or(false));
        }
        let spent_date = match parse_date_value(row.get("spent_date")) {
            Ok(Some(date)) => date,
            Ok(None) => {
                return Err(Error::invalid(format!(
                    "Harvest time entry {harvest_id} has an invalid date or time: spent_date is missing"
                )));
            }
            Err(e) => {
                return Err(Error::invalid(format!(
                    "Harvest time entry {harvest_id} has an invalid date or time: {e}"
                )));
            }
        };
        let hours = dec_or_zero(row.get("hours"));
        if hours.is_negative() {
            return Err(Error::invalid(format!(
                "Harvest time entry {harvest_id} has an invalid date or time: hours is negative"
            )));
        }
        let duration_seconds = duration_seconds_from_hours(hours);
        let started_clock = match parse_clock(row.get("started_time")) {
            Ok(clock) => clock,
            Err(e) => {
                return Err(Error::invalid(format!(
                    "Harvest time entry {harvest_id} has an invalid date or time: {e}"
                )));
            }
        };
        let make_instant = |date: Date, time: NaiveTime| -> Result<Instant> {
            Instant::from_local(date, time, tz)
        };
        let (start_time, end_time) = if let Some(clock) = started_clock {
            let start = make_instant(spent_date, clock)?;
            (start, start.add_seconds(duration_seconds))
        } else {
            let default_start =
                make_instant(spent_date, NaiveTime::from_hms_opt(9, 0, 0).unwrap())?;
            let default_end = default_start.add_seconds(duration_seconds);
            let spent_end_date = default_end.date_in(tz);
            if spent_end_date > spent_date {
                let midnight = make_instant(spent_date, NaiveTime::from_hms_opt(0, 0, 0).unwrap())?;
                (midnight, midnight.add_seconds(duration_seconds))
            } else {
                (default_start, default_end)
            }
        };
        let invoice = row.get("invoice").filter(|v| v.is_object());
        let invoice_id = invoice.and_then(|i| i.get("id")).cloned();
        let raw_invoice_number = invoice.and_then(|i| i.get("number"));
        let is_billed = bool_of(row.get("is_billed"), false);
        let paid = is_billed;
        let invoice_number = if is_billed {
            let text = text_value(raw_invoice_number, true).unwrap_or_else(|| "Harvest".to_owned());
            Some(text.chars().take(100).collect::<String>())
        } else {
            None
        };
        let harvest_rate = dec_of(row.get("billable_rate"));
        let mut stored_rate = harvest_rate;
        if harvest_rate.is_some() && has_more_than_decimals(row.get("billable_rate"), 4) {
            stored_rate = harvest_rate.and_then(|r| r.round_to(4).ok());
            precision_rate_ids.push(harvest_id.clone());
        }
        let harvest_cost = dec_of(row.get("cost_rate"));
        let mut stored_cost = harvest_cost;
        if harvest_cost.is_some() && has_more_than_decimals(row.get("cost_rate"), 4) {
            stored_cost = harvest_cost.and_then(|r| r.round_to(4).ok());
        }
        let rounded_hours = dec_of(row.get("rounded_hours"));
        let is_billable = bool_of(row.get("billable"), false);
        if is_billable
            && !is_billed
            && let Some(rounded) = rounded_hours
            && rounded != hours
        {
            rounded_hours_count += 1;
            exact_hours_total = exact_hours_total.add(hours)?;
            rounded_hours_total = rounded_hours_total.add(rounded)?;
        }
        let entry_data = json!({
            "billable_rate": row.get("billable_rate").cloned().unwrap_or(Value::Null),
            "cost_rate": row.get("cost_rate").cloned().unwrap_or(Value::Null),
            "rounded_hours": row.get("rounded_hours").cloned().unwrap_or(Value::Null),
            "approval_status": row.get("approval_status").cloned().unwrap_or(Value::Null),
            "is_locked": bool_of(row.get("is_locked"), false),
            "invoice_id": invoice_id.clone().unwrap_or(Value::Null),
            "started_time": row.get("started_time").cloned().unwrap_or(Value::Null),
            "ended_time": row.get("ended_time").cloned().unwrap_or(Value::Null),
        });
        tx.execute(
            "INSERT INTO time_entries (user_id, project_id, client_id, task_id, work_date, start_time, end_time,
                 duration_seconds, break_seconds, notes, source, billable, billable_rate, cost_rate, paid,
                 invoice_number, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 0, ?9, 'harvest', ?10, ?11, ?12, ?13, ?14, ?15, ?15)",
            params![
                user_id,
                project_id,
                if project_id.is_none() { client_id } else { None },
                task_id,
                spent_date,
                start_time,
                end_time,
                duration_seconds,
                row.get("notes").and_then(Value::as_str),
                is_billable,
                stored_rate,
                stored_cost,
                paid,
                invoice_number,
                now
            ],
        )?;
        let local_id = tx.last_insert_rowid();
        ctx.add_map(tx, "time_entry", &harvest_id, local_id, Some(entry_data))?;
        ctx.created.bump("time_entries");
        log_created(
            tx,
            "time_entry",
            local_id,
            &harvest_id,
            json!({"user_id": user_id, "duration_seconds": duration_seconds}),
        )?;
    }
    if !precision_rate_ids.is_empty() {
        let count = precision_rate_ids.len();
        let first_ids = precision_rate_ids
            .iter()
            .take(5)
            .cloned()
            .collect::<Vec<_>>()
            .join(", ");
        if count == 1 {
            ctx.warnings.push(format!(
                "1 Harvest time entry has a billable rate with more than 4 decimals; the rate was rounded to 4 decimals and the full rate was kept in the import map. First Harvest ids: {first_ids}."
            ));
        } else {
            ctx.warnings.push(format!(
                "{count} Harvest time entries have billable rates with more than 4 decimals; the rates were rounded to 4 decimals and the full rates were kept in the import map. First Harvest ids: {first_ids}."
            ));
        }
    }
    if rounded_hours_count > 0 {
        let word = if rounded_hours_count == 1 {
            "entry"
        } else {
            "entries"
        };
        ctx.warnings.push(format!(
            "Harvest rounded hours differ from exact hours for {rounded_hours_count} billable, unbilled time {word}: exact total {} hours, rounded total {} hours. Time Will Bill loaded the exact hours; a new bill here uses the unrounded hours.",
            format_plain(exact_hours_total),
            format_plain(rounded_hours_total)
        ));
    }
    Ok(())
}

fn format_plain(value: Dec4) -> String {
    value.to_string()
}

// ---------------------------------------------------------------------------
// Report
// ---------------------------------------------------------------------------

pub(crate) fn local_ids(ctx: &Context, kind: &str) -> HashMap<String, i64> {
    ctx.map
        .iter()
        .filter(|((k, _), row)| k == kind && row.local_id.is_some())
        .map(|((_, hid), row)| (hid.clone(), row.local_id.unwrap()))
        .collect()
}

fn created_users_notice(count: i64) -> String {
    let verb = if count == 1 {
        "person was"
    } else {
        "people were"
    };
    format!(
        "{count} {verb} created; each must use \"forgot password\" or get a password from an admin. Email notices are off for new people until they turn them on."
    )
}

fn failed_skipped_counts(ctx: &Context) -> Vec<(String, i64)> {
    let mut failed = Vec::new();
    for kind in [
        "users", "clients", "projects", "tasks", "expenses", "invoices", "payments", "fees",
    ] {
        let count = ctx.skipped.get(kind);
        if count != 0 {
            failed.push((kind.to_owned(), count));
        }
    }
    let time_entries_skipped = (ctx.skipped.time_entries - ctx.running_timers.len() as i64).max(0);
    if time_entries_skipped != 0 {
        failed.push(("time_entries".to_owned(), time_entries_skipped));
    }
    failed
}

struct DbEntry {
    id: i64,
    user_id: i64,
    project_id: Option<i64>,
    work_date: Date,
    seconds: i64,
    billable: bool,
    paid: bool,
    local_rate: Dec4,
}

fn not_loaded_resources(ctx: &Context) -> BTreeMap<String, i64> {
    let mut result: BTreeMap<String, i64> = BTreeMap::new();
    let skip = |name: &str| {
        HANDLED_RESOURCES.contains(&name)
            || MONEY_HANDLED_RESOURCES.contains(&name)
            || READ_ONLY_RESOURCES.contains(&name)
    };
    if let Some(resources) = ctx.resources.as_object() {
        for (name, meta) in resources {
            if skip(name) {
                continue;
            }
            let file_name = meta
                .get("file")
                .and_then(Value::as_str)
                .map(str::to_owned)
                .unwrap_or_else(|| format!("{name}.json"));
            let path = ctx.folder.join(file_name);
            if !path.exists() {
                continue;
            }
            let count = match meta.get("count").and_then(Value::as_i64) {
                Some(count) => count,
                None => read_json_file(&path)
                    .ok()
                    .map(|payload| match payload {
                        Value::Array(list) => list.len() as i64,
                        Value::Object(_) => 1,
                        _ => 0,
                    })
                    .unwrap_or(0),
            };
            result.insert(name.clone(), count);
        }
    }
    if let Ok(entries) = std::fs::read_dir(&ctx.folder) {
        let mut paths: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
        paths.sort();
        for path in paths {
            if path.extension().and_then(|e| e.to_str()) != Some("json") {
                continue;
            }
            let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            if matches!(stem, "manifest" | "files") || skip(stem) || result.contains_key(stem) {
                continue;
            }
            let count = read_json_file(&path)
                .ok()
                .map(|payload| match payload {
                    Value::Array(list) => list.len() as i64,
                    Value::Object(_) => 1,
                    _ => 0,
                })
                .unwrap_or(0);
            result.insert(stem.to_owned(), count);
        }
    }
    result
}

fn build_report(
    tx: &Tx,
    ctx: &mut Context,
    dry_run: bool,
    copied: &[CopiedReceipt],
) -> Result<Report> {
    let raw_time_entries: Vec<Value> = rows_of(&ctx.raw, "time_entries")
        .into_iter()
        .cloned()
        .collect();
    let mut file_hours_by_year: BTreeMap<i32, Dec4> = BTreeMap::new();
    let mut file_seconds_by_year: BTreeMap<i32, Dec4> = BTreeMap::new();
    let mut file_tolerance_by_year: BTreeMap<i32, Dec4> = BTreeMap::new();
    let mut file_amount_by_year: BTreeMap<i32, Dec4> = BTreeMap::new();
    let mut file_uninvoiced = Dec4::ZERO;
    let mut file_uninvoiced_seconds = Dec4::ZERO;
    let mut file_uninvoiced_tolerance = Dec4::ZERO;
    let half_second = Dec4::parse("0.5").unwrap();
    let seconds_per_hour = Dec4::from_int(3600)?;
    for row in &raw_time_entries {
        if bool_of(row.get("is_running"), false) {
            continue;
        }
        let Ok(Some(spent_date)) = parse_date_value(row.get("spent_date")) else {
            continue;
        };
        let year = spent_date.year();
        let hours = dec_or_zero(row.get("hours"));
        let billable = bool_of(row.get("billable"), false);
        let billable_rate = dec_or_zero(row.get("billable_rate"));
        let tolerance = if has_more_than_decimals(row.get("hours"), 2) {
            half_second
        } else {
            Dec4::ZERO
        };
        *file_hours_by_year.entry(year).or_insert(Dec4::ZERO) = file_hours_by_year
            .get(&year)
            .copied()
            .unwrap_or(Dec4::ZERO)
            .add(hours)?;
        let seconds = hours.mul_round(seconds_per_hour, 4)?;
        *file_seconds_by_year.entry(year).or_insert(Dec4::ZERO) = file_seconds_by_year
            .get(&year)
            .copied()
            .unwrap_or(Dec4::ZERO)
            .add(seconds)?;
        *file_tolerance_by_year.entry(year).or_insert(Dec4::ZERO) = file_tolerance_by_year
            .get(&year)
            .copied()
            .unwrap_or(Dec4::ZERO)
            .add(tolerance)?;
        let amount = if billable {
            hours.mul_round(billable_rate, 4)?
        } else {
            Dec4::ZERO
        };
        *file_amount_by_year.entry(year).or_insert(Dec4::ZERO) = file_amount_by_year
            .get(&year)
            .copied()
            .unwrap_or(Dec4::ZERO)
            .add(amount)?;
        if billable && !bool_of(row.get("is_billed"), false) {
            file_uninvoiced = file_uninvoiced.add(hours)?;
            file_uninvoiced_seconds = file_uninvoiced_seconds.add(seconds)?;
            file_uninvoiced_tolerance = file_uninvoiced_tolerance.add(tolerance)?;
        }
    }
    let time_entry_ids = local_ids(ctx, "time_entry");
    let mut db_entries: HashMap<i64, DbEntry> = HashMap::new();
    let mut ids: Vec<i64> = time_entry_ids.values().copied().collect();
    ids.sort();
    ids.dedup();
    for chunk in ids.chunks(500) {
        let placeholders = chunk.iter().map(|_| "?").collect::<Vec<_>>().join(",");
        let sql = format!(
            "SELECT id, user_id, project_id, client_id, task_id, work_date, coalesce(duration_seconds, 0),
                 billable, billable_rate, paid FROM time_entries WHERE id IN ({placeholders})"
        );
        let mut q = tx.prepare(&sql)?;
        let rows = q.query_map(rusqlite::params_from_iter(chunk.iter()), |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, Option<i64>>(2)?,
                r.get::<_, Option<i64>>(3)?,
                r.get::<_, Option<i64>>(4)?,
                r.get::<_, Date>(5)?,
                r.get::<_, i64>(6)?,
                r.get::<_, bool>(7)?,
                r.get::<_, Option<Dec4>>(8)?,
                r.get::<_, bool>(9)?,
            ))
        })?;
        for row in rows {
            let (
                id,
                user_id,
                project_id,
                client_id,
                task_id,
                work_date,
                seconds,
                billable,
                rate,
                paid,
            ) = row?;
            let local_rate = twb_prices::rules::entry_rate(
                tx,
                rate,
                &twb_prices::PriceQuery {
                    user_id,
                    project_id,
                    client_id,
                    task_id,
                    work_date,
                },
            )?
            .unwrap_or(Dec4::ZERO);
            db_entries.insert(
                id,
                DbEntry {
                    id,
                    user_id,
                    project_id,
                    work_date,
                    seconds,
                    billable,
                    paid,
                    local_rate,
                },
            );
        }
    }
    let mut db_hours_by_year: BTreeMap<i32, Dec4> = BTreeMap::new();
    let mut db_seconds_by_year: BTreeMap<i32, Dec4> = BTreeMap::new();
    let mut db_amount_by_year: BTreeMap<i32, Dec4> = BTreeMap::new();
    let mut db_uninvoiced = Dec4::ZERO;
    let mut db_uninvoiced_seconds = Dec4::ZERO;
    for entry in db_entries.values() {
        let year = entry.work_date.year();
        let duration = entry.seconds.max(0);
        let hours = Dec4::hours_from_seconds(duration)?;
        *db_hours_by_year.entry(year).or_insert(Dec4::ZERO) = db_hours_by_year
            .get(&year)
            .copied()
            .unwrap_or(Dec4::ZERO)
            .add(hours)?;
        let seconds_dec = Dec4::from_int(duration)?;
        *db_seconds_by_year.entry(year).or_insert(Dec4::ZERO) = db_seconds_by_year
            .get(&year)
            .copied()
            .unwrap_or(Dec4::ZERO)
            .add(seconds_dec)?;
        if entry.billable {
            let amount = hours.mul_round(entry.local_rate, 4)?;
            *db_amount_by_year.entry(year).or_insert(Dec4::ZERO) = db_amount_by_year
                .get(&year)
                .copied()
                .unwrap_or(Dec4::ZERO)
                .add(amount)?;
            if !entry.paid {
                db_uninvoiced = db_uninvoiced.add(hours)?;
                db_uninvoiced_seconds = db_uninvoiced_seconds.add(seconds_dec)?;
            }
        }
    }
    let years: Vec<i32> = {
        let mut set: Vec<i32> = file_hours_by_year
            .keys()
            .chain(db_hours_by_year.keys())
            .copied()
            .collect();
        set.sort();
        set.dedup();
        set
    };
    let mut hours_diff_years = Vec::new();
    let mut file_seconds_annual = BTreeMap::new();
    let mut db_seconds_annual = BTreeMap::new();
    let mut file_hours_annual = BTreeMap::new();
    let mut db_hours_annual = BTreeMap::new();
    for year in &years {
        let file_hours = file_hours_by_year.get(year).copied().unwrap_or(Dec4::ZERO);
        let db_hours = db_hours_by_year.get(year).copied().unwrap_or(Dec4::ZERO);
        file_hours_annual.insert(*year, file_hours);
        db_hours_annual.insert(*year, db_hours);
        let fs = file_seconds_by_year
            .get(year)
            .copied()
            .unwrap_or(Dec4::ZERO);
        let ds = db_seconds_by_year.get(year).copied().unwrap_or(Dec4::ZERO);
        file_seconds_annual.insert(*year, fs);
        db_seconds_annual.insert(*year, ds);
        let diff = fs.sub(ds)?.raw().abs();
        let tol = file_tolerance_by_year
            .get(year)
            .copied()
            .unwrap_or(Dec4::ZERO)
            .raw();
        if diff > tol {
            hours_diff_years.push(*year);
        }
    }
    let mut file_amount_annual = BTreeMap::new();
    let mut db_amount_annual = BTreeMap::new();
    for year in &years {
        file_amount_annual.insert(
            *year,
            file_amount_by_year.get(year).copied().unwrap_or(Dec4::ZERO),
        );
        db_amount_annual.insert(
            *year,
            db_amount_by_year.get(year).copied().unwrap_or(Dec4::ZERO),
        );
    }
    let amount_ok = file_amount_annual == db_amount_annual;
    let hours_ok = hours_diff_years.is_empty();
    let uninvoiced_ok = file_uninvoiced_seconds
        .sub(db_uninvoiced_seconds)?
        .raw()
        .abs()
        <= file_uninvoiced_tolerance.raw();

    let mut rate_difference_count = 0i64;
    let mut rate_difference_money = Dec4::ZERO;
    let mut rate_difference_examples: Vec<RateDifferenceExample> = Vec::new();
    let mut unbilled_buckets: HashMap<i64, (String, Dec4, Dec4, Dec4)> = HashMap::new();
    for row in &raw_time_entries {
        if bool_of(row.get("is_running"), false) || !bool_of(row.get("billable"), false) {
            continue;
        }
        let Some(harvest_id) = id_str(row.get("id")) else {
            continue;
        };
        let Some(local_entry_id) = time_entry_ids.get(&harvest_id).copied() else {
            continue;
        };
        let Some(entry) = db_entries.get(&local_entry_id) else {
            continue;
        };
        let harvest_rate = dec_or_zero(row.get("billable_rate"));
        let local_rate = entry.local_rate;
        if local_rate == harvest_rate {
            continue;
        }
        let hours = dec_or_zero(row.get("hours"));
        let rate_difference = local_rate.sub(harvest_rate)?;
        let money_difference = hours.mul_round(rate_difference, 4)?;
        rate_difference_count += 1;
        rate_difference_money = rate_difference_money.add(money_difference)?;
        if rate_difference_examples.len() < RATE_DIFFERENCE_EXAMPLES {
            rate_difference_examples.push(RateDifferenceExample {
                harvest_entry_id: row.get("id").cloned().unwrap_or(Value::Null),
                local_entry_id: entry.id,
                project_id: entry.project_id,
                user_id: entry.user_id,
                spent_date: row.get("spent_date").cloned().unwrap_or(Value::Null),
                hours,
                harvest_rate,
                local_rate,
                rate_difference,
                money_difference,
            });
        }
        if !bool_of(row.get("is_billed"), false)
            && let Some(project_id) = entry.project_id
        {
            let name: String = tx
                .query_row(
                    "SELECT name FROM projects WHERE id = ?1",
                    [project_id],
                    |r| r.get(0),
                )
                .optional()?
                .unwrap_or_else(|| format!("Project {project_id}"));
            let bucket = unbilled_buckets.entry(project_id).or_insert((
                name,
                Dec4::ZERO,
                Dec4::ZERO,
                Dec4::ZERO,
            ));
            bucket.1 = bucket.1.add(hours)?;
            bucket.2 = bucket.2.add(hours.mul_round(harvest_rate, 4)?)?;
            bucket.3 = bucket.3.add(hours.mul_round(local_rate, 4)?)?;
        }
    }
    let mut ordered_buckets: Vec<(i64, String, Dec4, Dec4, Dec4)> = unbilled_buckets
        .into_iter()
        .map(|(id, (name, hours, hv, lv))| (id, name, hours, hv, lv))
        .collect();
    ordered_buckets.sort_by(|a, b| {
        a.1.to_lowercase()
            .cmp(&b.1.to_lowercase())
            .then(a.0.cmp(&b.0))
    });
    let unbilled_at_wrong_rate = ordered_buckets
        .into_iter()
        .map(
            |(_, name, hours, harvest_value, local_value)| WrongRateRow {
                name,
                hours,
                harvest_value,
                local_value,
            },
        )
        .collect();

    let failed_skipped = failed_skipped_counts(ctx);
    let money = crate::money::build_money_report(tx, ctx, copied)?;
    let report_ok = hours_ok && uninvoiced_ok && failed_skipped.is_empty() && money.ok;
    let missing_ids: Vec<String> = {
        let mut seen = HashSet::new();
        ctx.receipt_missing_ids
            .iter()
            .filter(|id| seen.insert((*id).clone()))
            .cloned()
            .collect()
    };
    let receipt_copied_ids: Vec<String> = copied.iter().map(|c| c.harvest_id.clone()).collect();
    let report = Report {
        ok: report_ok,
        saved: false,
        dry_run,
        account_id: ctx.account_id.clone(),
        created: ctx.created.clone(),
        already_there: ctx.already_there.clone(),
        skipped: ctx.skipped.clone(),
        hours_by_year: HoursSide {
            file: file_hours_annual,
            database: db_hours_annual,
            ok: hours_ok,
        },
        hours_differing_years: hours_diff_years,
        billable_amount_by_year: AmountSide {
            file: file_amount_annual,
            database: db_amount_annual,
            ok: amount_ok,
        },
        uninvoiced_billable_hours: UninvoicedHours {
            file: file_uninvoiced,
            database: db_uninvoiced,
            ok: uninvoiced_ok,
        },
        unbilled_at_wrong_rate,
        rate_differences: RateDifferences {
            count: rate_difference_count,
            money_difference: rate_difference_money,
            examples: rate_difference_examples,
        },
        warnings: ctx.warnings.clone(),
        running_timers: ctx.running_timers.clone(),
        harvest_administrators: ctx.harvest_administrators.clone(),
        not_loaded: not_loaded_resources(ctx),
        created_users_notice: (ctx.created.users > 0)
            .then(|| created_users_notice(ctx.created.users)),
        invoices: money.invoices,
        expenses: money.expenses,
        closed: money.closed,
        receipts: ReceiptsSide {
            copied: copied.len() as i64,
            copied_ids: receipt_copied_ids,
            missing: missing_ids.len() as i64,
            missing_ids,
        },
        retainers: money.retainers,
        fees: money.fees,
        different: money.different,
    };
    let _ = file_seconds_annual;
    let _ = db_seconds_annual;
    Ok(report)
}

/// Runs the whole load in the transaction. A dry run, or a load whose report is not ok, is rolled back.
/// Returns the report and the receipt copies to make after a good check.
pub fn execute(
    tx: &Tx,
    folder: &Path,
    admin_user_id: i64,
    dry_run: bool,
    copied: &[CopiedReceipt],
) -> Result<(Report, Vec<ReceiptCopyTask>)> {
    let (account_id, resources, raw, mut warnings) = prepare_export(folder)?;
    let today = tx.today()?;
    let currency: String = tx.setting("currency")?;
    let default_currency: String = currency.trim().chars().take(3).collect();
    let mut map: HashMap<(String, String), MapRow> = HashMap::new();
    let mut q = tx.prepare(
        "SELECT kind, harvest_id, local_id, data FROM harvest_import_map WHERE account_id = ?1",
    )?;
    let rows = q.query_map([&account_id], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, Option<i64>>(2)?,
            r.get::<_, Option<String>>(3)?,
        ))
    })?;
    for row in rows {
        let (kind, harvest_id, local_id, data) = row?;
        let data = data.and_then(|text| serde_json::from_str::<Value>(&text).ok());
        map.insert((kind, harvest_id), MapRow { local_id, data });
    }
    drop(q);
    let files_index = std::fs::read(folder.join("files.json"))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
        .unwrap_or_else(|| json!({}));
    let mut ctx = Context {
        folder: folder.to_path_buf(),
        account_id,
        admin_user_id,
        resources,
        raw,
        map,
        warnings: std::mem::take(&mut warnings),
        today,
        default_currency,
        created: KindCounts::default(),
        already_there: KindCounts::default(),
        skipped: KindCounts::default(),
        running_timers: Vec::new(),
        harvest_administrators: Vec::new(),
        approval_feature: false,
        files_index,
        money_raw: json!({}),
        receipt_copy_tasks: Vec::new(),
        receipt_missing_ids: Vec::new(),
    };

    tx.execute_batch("SAVEPOINT harvest_load")?;
    let outcome: Result<(Report, Vec<ReceiptCopyTask>)> = (|| {
        load_users(tx, &mut ctx)?;
        load_cost_rates(tx, &mut ctx)?;
        load_clients(tx, &mut ctx)?;
        load_contacts(tx, &mut ctx)?;
        load_projects(tx, &mut ctx)?;
        load_tasks(tx, &mut ctx)?;
        load_rates(tx, &mut ctx)?;
        load_time_entries(tx, &mut ctx)?;
        crate::money::run_money_steps(tx, &mut ctx, copied)?;
        let mut report = build_report(tx, &mut ctx, dry_run, copied)?;
        if dry_run || !report.ok {
            tx.execute_batch("ROLLBACK TO harvest_load; RELEASE harvest_load")?;
            report.saved = false;
        } else {
            tx.execute_batch("RELEASE harvest_load")?;
            report.saved = true;
        }
        Ok((report, std::mem::take(&mut ctx.receipt_copy_tasks)))
    })();
    if outcome.is_err() {
        let _ = tx.execute_batch("ROLLBACK TO harvest_load; RELEASE harvest_load");
    }
    outcome
}
