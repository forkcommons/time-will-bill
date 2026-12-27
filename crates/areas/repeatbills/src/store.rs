//! Reading and writing `recurring_invoices`, the table this area writes. Making a bill goes through
//! `twb_bills::create_bill`; the rules of the next date are the same as those of repeating costs
//! (`twb_prices::recurring`).

use serde::{Deserialize, Serialize};
use serde_json::Value;
use ts_rs::TS;
use twb_bills::create::NewBill;
use twb_bills::store::Invoice;
use twb_core::rusqlite::{OptionalExtension, Row, params};
use twb_core::{
    Audience, Change, Date, Dec4, Error, Filter, Instant, ListQuery, ListSpec, Page, Reader,
    Result, Tx, User, list,
};

use crate::rules;

/// A recurring invoice template (old `RecurringInvoice.to_dict` plus the fields the screen edits).
#[derive(Debug, Clone, Serialize, TS)]
pub struct RecurringInvoice {
    pub id: i64,
    pub name: String,
    pub project_id: i64,
    pub client_id: i64,
    pub frequency: String,
    pub interval: i64,
    pub next_run_date: Date,
    pub start_date: Option<Date>,
    pub end_date: Option<Date>,
    pub client_name: String,
    pub client_email: Option<String>,
    pub client_address: Option<String>,
    pub due_date_days: i64,
    pub tax_rate: Dec4,
    pub tax2_rate: Option<Dec4>,
    pub tax2_compound: bool,
    pub currency_code: String,
    pub notes: Option<String>,
    pub terms: Option<String>,
    pub template_id: Option<i64>,
    pub auto_send: bool,
    pub auto_include_time_entries: bool,
    pub is_active: bool,
    pub created_by: i64,
    pub created_at: Instant,
    pub updated_at: Instant,
    pub last_generated_at: Option<Instant>,
    /// The project name, for the list.
    pub project_name: Option<String>,
}

const COLUMNS: &str = "ri.id, ri.name, ri.project_id, ri.client_id, ri.frequency, ri.interval,
    ri.next_run_date, ri.start_date, ri.end_date, ri.client_name, ri.client_email, ri.client_address,
    ri.due_date_days, ri.tax_rate, ri.tax2_rate, ri.tax2_compound, ri.currency_code, ri.notes, ri.terms,
    ri.template_id, ri.auto_send, ri.auto_include_time_entries, ri.is_active, ri.created_by,
    ri.created_at, ri.updated_at, ri.last_generated_at, p.name";

const FROM: &str = "recurring_invoices ri LEFT JOIN projects p ON p.id = ri.project_id";

fn read(x: &Row) -> twb_core::rusqlite::Result<RecurringInvoice> {
    Ok(RecurringInvoice {
        id: x.get(0)?,
        name: x.get(1)?,
        project_id: x.get(2)?,
        client_id: x.get(3)?,
        frequency: x.get(4)?,
        interval: x.get(5)?,
        next_run_date: x.get(6)?,
        start_date: x.get(7)?,
        end_date: x.get(8)?,
        client_name: x.get(9)?,
        client_email: x.get(10)?,
        client_address: x.get(11)?,
        due_date_days: x.get(12)?,
        tax_rate: x.get(13)?,
        tax2_rate: x.get(14)?,
        tax2_compound: x.get(15)?,
        currency_code: x.get(16)?,
        notes: x.get(17)?,
        terms: x.get(18)?,
        template_id: x.get(19)?,
        auto_send: x.get(20)?,
        auto_include_time_entries: x.get(21)?,
        is_active: x.get(22)?,
        created_by: x.get(23)?,
        created_at: x.get(24)?,
        updated_at: x.get(25)?,
        last_generated_at: x.get(26)?,
        project_name: x.get(27)?,
    })
}

pub fn find(r: &Reader, id: i64) -> Result<Option<RecurringInvoice>> {
    Ok(r.query_row(
        &format!("SELECT {COLUMNS} FROM {FROM} WHERE ri.id = ?1"),
        [id],
        read,
    )
    .optional()?)
}

pub fn get(r: &Reader, id: i64) -> Result<RecurringInvoice> {
    find(r, id)?.ok_or_else(|| Error::not_found("Recurring invoice not found"))
}

/// The template when this person may see it: an admin, or the person who made it.
pub fn visible(r: &Reader, user: &User, id: i64) -> Result<RecurringInvoice> {
    let ri = get(r, id)?;
    if !user.is_admin && ri.created_by != user.id {
        return Err(Error::not_found("Recurring invoice not found"));
    }
    Ok(ri)
}

fn project_visible(r: &Reader, user: &User, id: i64) -> Result<()> {
    twb_prices::access::project_visible(r, user, id).map(|_| ())
}

fn client_visible(r: &Reader, user: &User, id: i64) -> Result<()> {
    let found: Option<i64> = r
        .query_row("SELECT id FROM clients WHERE id = ?1", [id], |x| x.get(0))
        .optional()?;
    if found.is_none() || !user.scope(r)?.allows_client(id) {
        return Err(Error::not_found("Client not found"));
    }
    Ok(())
}

/// `_deny_recurring_invoice_write`: the person may see the project and the client of the template,
/// and the project is one of that client.
fn may_write(r: &Reader, user: &User, project_id: i64, client_id: i64) -> Result<()> {
    project_visible(r, user, project_id)?;
    client_visible(r, user, client_id)?;
    let owner: Option<i64> = r
        .query_row(
            "SELECT client_id FROM projects WHERE id = ?1",
            [project_id],
            |x| x.get(0),
        )
        .optional()?
        .flatten();
    if owner != Some(client_id) {
        return Err(Error::field("project_id", "Invalid project"));
    }
    Ok(())
}

/// Filters of the old list doors.
#[derive(Debug, Default, Deserialize)]
pub struct Which {
    pub is_active: Option<String>,
    pub client_id: Option<i64>,
    pub project_id: Option<i64>,
}

fn clean_opt(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
}

fn required_text(body: &Value, key: &str) -> Result<Option<String>> {
    match body.get(key) {
        None => Ok(None),
        Some(Value::Null) => Err(Error::field(key, "Invalid value.")),
        Some(value) => match rules::text_of(value) {
            Some(text) => Ok(Some(text.trim().to_owned())),
            None => Err(Error::field(key, "Invalid value.")),
        },
    }
}

fn optional_text(body: &Value, key: &str) -> Option<String> {
    match body.get(key) {
        None | Some(Value::Null) => None,
        Some(value) => clean_opt(rules::text_of(value).as_deref()),
    }
}

fn date_field(body: &Value, key: &str) -> Option<Date> {
    match body.get(key) {
        Some(Value::String(text)) => Date::parse(text.trim()).ok(),
        _ => None,
    }
}

fn optional_date(body: &Value, key: &str) -> Option<Date> {
    match body.get(key) {
        Some(Value::String(text)) if !text.trim().is_empty() => Date::parse(text.trim()).ok(),
        _ => None,
    }
}

fn id_field(body: &Value, key: &str) -> Result<Option<i64>> {
    match body.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) if text.trim().is_empty() => Ok(None),
        Some(value) => rules::whole_of(value)
            .map(Some)
            .map_err(|_| Error::field(key, "Invalid value.")),
    }
}

fn bool_field(body: &Value, key: &str, default: bool) -> Result<bool> {
    match body.get(key) {
        None | Some(Value::Null) => Ok(default),
        Some(value) => rules::bool_of(value).map_err(|_| Error::field(key, "Invalid value.")),
    }
}

pub fn page(
    r: &Reader,
    user: &User,
    which: &Which,
    query: &ListQuery,
) -> Result<Page<RecurringInvoice>> {
    const SPEC: ListSpec = ListSpec {
        select: COLUMNS,
        from: FROM,
        sort: &[
            ("name", "ri.name"),
            ("client_name", "ri.client_name"),
            ("next_run_date", "ri.next_run_date"),
            ("is_active", "ri.is_active"),
            ("created_at", "ri.created_at"),
            ("frequency", "ri.frequency"),
            ("interval", "ri.interval"),
            ("due_date_days", "ri.due_date_days"),
        ],
        default_sort: "-created_at",
        search: &["ri.name", "ri.client_name"],
        ..ListSpec::DEFAULT
    };
    let mut filter = Filter::new();
    // Non-admins see the templates they made, as the old service and API.
    if !user.is_admin {
        filter.and(user.scope(r)?.own("ri.created_by"));
    }
    if let Some(active) = which
        .is_active
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let wanted = active.eq_ignore_ascii_case("true");
        filter.bind("ri.is_active = ?", wanted);
    }
    if let Some(client) = which.client_id {
        filter.bind("ri.client_id = ?", client);
    }
    if let Some(project) = which.project_id {
        filter.bind("ri.project_id = ?", project);
    }
    list(r, user, &SPEC, query, filter, read)
}

/// What a new template needs.
/// The interval must be a sensible number of periods.
fn checked_interval(interval: i64) -> Result<i64> {
    if (1..=1000).contains(&interval) {
        Ok(interval)
    } else {
        Err(Error::invalid("Invalid interval").and_field("interval", "Use 1 to 1000."))
    }
}

/// The due date days must be a sensible number of days.
fn checked_due_days(days: i64) -> Result<i64> {
    if (0..=3650).contains(&days) {
        Ok(days)
    } else {
        Err(
            Error::invalid("Invalid due_date_days")
                .and_field("due_date_days", "Use 0 to 3650 days."),
        )
    }
}

pub fn create(tx: &Tx, user: &User, body: &Value) -> Result<RecurringInvoice> {
    if !body.is_object() {
        return Err(Error::invalid("Invalid input"));
    }
    let project_id = id_field(body, "project_id")?;
    let client_id = id_field(body, "client_id")?;
    let raw = |key: &str| body.get(key).filter(|v| !v.is_null());
    let missing_text = |key: &str| -> bool {
        match raw(key) {
            None => true,
            Some(Value::String(text)) => text.trim().is_empty(),
            Some(_) => false,
        }
    };
    let mut missing = Vec::new();
    for (key, absent) in [
        ("name", missing_text("name")),
        ("project_id", project_id.is_none_or(|id| id <= 0)),
        ("client_id", client_id.is_none_or(|id| id <= 0)),
        (
            "client_name",
            client_id.is_none_or(|id| id <= 0) && missing_text("client_name"),
        ),
        ("frequency", missing_text("frequency")),
        ("next_run_date", missing_text("next_run_date")),
    ] {
        if absent {
            missing.push(key);
        }
    }
    if !missing.is_empty() {
        let mut error = Error::invalid(format!("Missing required fields: {}", missing.join(", ")));
        for key in missing {
            error = error.and_field(key, "This field is required.");
        }
        return Err(error);
    }
    let name = required_text(body, "name")?.unwrap_or_default();
    let client_name = required_text(body, "client_name")?.unwrap_or_default();
    let project_id = project_id.unwrap_or_default();
    let client_id = client_id.unwrap_or_default();
    may_write(tx, user, project_id, client_id)?;
    // As the old create screen: what is not filled comes from the client.
    let (client_row_name, client_row_email, client_row_address): (
        String,
        Option<String>,
        Option<String>,
    ) = tx.query_row(
        "SELECT name, email, address FROM clients WHERE id = ?1",
        [client_id],
        |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?)),
    )?;
    let client_name = if client_name.trim().is_empty() {
        client_row_name
    } else {
        client_name
    };
    let client_email = optional_text(body, "client_email").or(client_row_email);
    let client_address = optional_text(body, "client_address").or(client_row_address);

    let freq_text = required_text(body, "frequency")?.unwrap_or_default();
    let frequency = rules::clean_frequency(&freq_text).ok_or_else(|| {
        Error::invalid("Invalid frequency").and_field("frequency", "Invalid frequency")
    })?;
    let next_run_date = date_field(body, "next_run_date").ok_or_else(|| {
        Error::invalid("Invalid next_run_date (YYYY-MM-DD)")
            .and_field("next_run_date", "Invalid date")
    })?;
    let start_date = optional_date(body, "start_date").unwrap_or(next_run_date);
    let end_date = optional_date(body, "end_date");

    let tax_rate = match body.get("tax_rate") {
        None | Some(Value::Null) => Dec4::ZERO,
        Some(Value::String(text)) if text.trim().is_empty() => Dec4::ZERO,
        Some(value) => rules::tax_rate_of(value).map_err(|_| {
            Error::invalid("Invalid tax_rate").and_field("tax_rate", "Invalid tax rate")
        })?,
    };
    let tax2_rate = match body.get("tax2_rate") {
        None | Some(Value::Null) => None,
        Some(Value::String(text)) if text.trim().is_empty() => None,
        Some(value) => Some(rules::tax_rate_of(value).map_err(|_| {
            Error::invalid("Invalid tax2_rate").and_field("tax2_rate", "Invalid tax2_rate")
        })?),
    };
    let tax2_compound = match body.get("tax2_compound") {
        None | Some(Value::Null) => false,
        Some(value) => rules::bool_of(value).map_err(|_| {
            Error::invalid("tax2_compound must be true, false, 1, or 0").and_field(
                "tax2_compound",
                "tax2_compound must be true, false, 1, or 0",
            )
        })?,
    };
    let interval = match body.get("interval") {
        None | Some(Value::Null) => 1,
        Some(value) => rules::whole_of(value).map_err(|_| {
            Error::invalid("Invalid interval").and_field("interval", "Invalid value.")
        })?,
    };
    let interval = checked_interval(interval)?;
    let due_date_days = match body.get("due_date_days") {
        None | Some(Value::Null) => 30,
        Some(value) => rules::whole_of(value).map_err(|_| {
            Error::invalid("Invalid due_date_days").and_field("due_date_days", "Invalid value.")
        })?,
    };
    let due_date_days = checked_due_days(due_date_days)?;
    let currency_code = match optional_text(body, "currency_code") {
        Some(code) => code.to_ascii_uppercase(),
        None => {
            let office: String = tx.setting("currency")?;
            if office.trim().is_empty() {
                "EUR".to_owned()
            } else {
                office.trim().to_ascii_uppercase()
            }
        }
    };
    let auto_send = bool_field(body, "auto_send", false)?;
    let auto_include_time_entries = bool_field(body, "auto_include_time_entries", true)?;
    let is_active = bool_field(body, "is_active", true)?;
    let template_id = id_field(body, "template_id")?;
    let notes = optional_text(body, "notes");
    let terms = optional_text(body, "terms");

    let now = tx.now();
    tx.execute(
        "INSERT INTO recurring_invoices (name, project_id, client_id, frequency, interval, next_run_date,
             start_date, end_date, client_name, client_email, client_address, due_date_days, tax_rate,
             tax2_rate, tax2_compound, currency_code, notes, terms, template_id, auto_send,
             auto_include_time_entries, is_active, created_by, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19,
             ?20, ?21, ?22, ?23, ?24, ?24)",
        params![
            name,
            project_id,
            client_id,
            frequency,
            interval,
            next_run_date,
            start_date,
            end_date,
            client_name,
            client_email,
            client_address,
            due_date_days,
            tax_rate,
            tax2_rate,
            tax2_compound,
            currency_code,
            notes,
            terms,
            template_id,
            auto_send,
            auto_include_time_entries,
            is_active,
            user.id,
            now
        ],
    )?;
    let id = tx.last_insert_rowid();
    let ri = get(tx, id)?;
    tx.log(Change::created("recurring_invoice", id, &ri.name).after(&ri))?;
    announce(tx, "recurring_invoice.created", &ri)?;
    Ok(ri)
}

/// A field that is not sent stays as it is. `null` removes a value that may be empty.
pub fn update(tx: &Tx, user: &User, id: i64, body: &Value) -> Result<RecurringInvoice> {
    if !body.is_object() {
        return Err(Error::invalid("Invalid input"));
    }
    let old = visible(tx, user, id)?;
    may_write(tx, user, old.project_id, old.client_id)?;

    let name = match body.get("name") {
        Some(_) => required_text(body, "name")?.unwrap_or_default(),
        None => old.name.clone(),
    };
    let client_name = match body.get("client_name") {
        Some(Value::Null) => String::new(),
        Some(_) => required_text(body, "client_name")?.unwrap_or_default(),
        None => old.client_name.clone(),
    };
    let client_email = if body.get("client_email").is_some() {
        optional_text(body, "client_email")
    } else {
        old.client_email.clone()
    };
    let client_address = if body.get("client_address").is_some() {
        optional_text(body, "client_address")
    } else {
        old.client_address.clone()
    };
    let notes = if body.get("notes").is_some() {
        optional_text(body, "notes")
    } else {
        old.notes.clone()
    };
    let terms = if body.get("terms").is_some() {
        optional_text(body, "terms")
    } else {
        old.terms.clone()
    };
    let currency_code = match body.get("currency_code") {
        Some(Value::Null) => return Err(Error::field("currency_code", "Invalid value.")),
        Some(value) => match rules::text_of(value) {
            Some(text) => text.trim().to_ascii_uppercase(),
            None => return Err(Error::field("currency_code", "Invalid value.")),
        },
        None => old.currency_code.clone(),
    };
    // The old update keeps the frequency when it is not one of the four.
    let frequency = match body.get("frequency").and_then(|v| v.as_str()) {
        Some(text) => rules::clean_frequency(text).unwrap_or(old.frequency.clone()),
        None => old.frequency.clone(),
    };
    let interval = match body.get("interval") {
        None | Some(Value::Null) => old.interval,
        Some(value) => rules::whole_of(value).map_err(|_| {
            Error::invalid("Invalid interval").and_field("interval", "Invalid value.")
        })?,
    };
    let mut next_run_date = old.next_run_date;
    let mut start_date = old.start_date;
    if body.get("next_run_date").is_some()
        && let Some(parsed) = date_field(body, "next_run_date")
    {
        if parsed != old.next_run_date {
            start_date = Some(parsed);
        }
        next_run_date = parsed;
    }
    if let Some(parsed) = date_field(body, "start_date") {
        start_date = Some(parsed);
    }
    let end_date = if body.get("end_date").is_some() {
        optional_date(body, "end_date")
    } else {
        old.end_date
    };
    let bool_change = |key: &str, current: bool| -> Result<bool> {
        match body.get(key) {
            None => Ok(current),
            Some(Value::Null) => Ok(false),
            Some(value) => rules::bool_of(value).map_err(|_| Error::field(key, "Invalid value.")),
        }
    };
    let auto_send = bool_change("auto_send", old.auto_send)?;
    let auto_include_time_entries =
        bool_change("auto_include_time_entries", old.auto_include_time_entries)?;
    let is_active = bool_change("is_active", old.is_active)?;
    let interval = checked_interval(interval)?;
    let due_date_days = match body.get("due_date_days") {
        None | Some(Value::Null) => old.due_date_days,
        Some(value) => rules::whole_of(value).map_err(|_| {
            Error::invalid("Invalid due_date_days").and_field("due_date_days", "Invalid value.")
        })?,
    };
    let due_date_days = checked_due_days(due_date_days)?;
    let tax_rate = match body.get("tax_rate") {
        None | Some(Value::Null) => old.tax_rate,
        Some(value) => rules::tax_rate_of(value).map_err(|_| {
            Error::invalid("Invalid tax_rate").and_field("tax_rate", "Invalid value.")
        })?,
    };
    let tax2_rate = match body.get("tax2_rate") {
        None => old.tax2_rate,
        Some(Value::Null) => None,
        Some(Value::String(text)) if text.trim().is_empty() => None,
        Some(value) => Some(rules::tax_rate_of(value).map_err(|_| {
            Error::invalid("Invalid tax2_rate").and_field("tax2_rate", "Invalid value.")
        })?),
    };
    let tax2_compound = match body.get("tax2_compound") {
        None => old.tax2_compound,
        Some(Value::Null) => false,
        Some(value) => rules::bool_of(value).map_err(|_| {
            let text = "tax2_compound must be true, false, 1, or 0";
            Error::invalid(text).and_field("tax2_compound", text)
        })?,
    };
    let update_template = match body.get("template_id") {
        None => old.template_id,
        Some(value) => id_field(&serde_json::json!({ "template_id": value }), "template_id")?,
    };

    tx.execute(
        "UPDATE recurring_invoices SET name = ?1, client_name = ?2, client_email = ?3,
             client_address = ?4, notes = ?5, terms = ?6, currency_code = ?7, frequency = ?8,
             interval = ?9, next_run_date = ?10, start_date = ?11, end_date = ?12, auto_send = ?13,
             auto_include_time_entries = ?14, is_active = ?15, due_date_days = ?16, tax_rate = ?17,
             tax2_rate = ?18, tax2_compound = ?19, template_id = ?20, updated_at = ?21 WHERE id = ?22",
        params![
            name,
            client_name,
            client_email,
            client_address,
            notes,
            terms,
            currency_code,
            frequency,
            interval,
            next_run_date,
            start_date,
            end_date,
            auto_send,
            auto_include_time_entries,
            is_active,
            due_date_days,
            tax_rate,
            tax2_rate,
            tax2_compound,
            update_template,
            tx.now(),
            id
        ],
    )?;
    let new = get(tx, id)?;
    tx.log(
        Change::updated("recurring_invoice", id, &new.name)
            .before(&old)
            .after(&new),
    )?;
    announce(tx, "recurring_invoice.updated", &new)?;
    Ok(new)
}

fn announce(tx: &Tx, name: &str, ri: &RecurringInvoice) -> Result<()> {
    tx.event_for(
        name,
        serde_json::json!({ "id": ri.id, "user_id": ri.created_by }),
        &Audience::new().user(ri.created_by),
    )
}

/// The API `DELETE`: the template stops running but stays.
pub fn deactivate(tx: &Tx, user: &User, id: i64) -> Result<RecurringInvoice> {
    let old = visible(tx, user, id)?;
    if old.is_active {
        tx.execute(
            "UPDATE recurring_invoices SET is_active = 0, updated_at = ?1 WHERE id = ?2",
            params![tx.now(), id],
        )?;
        let new = get(tx, id)?;
        tx.log(
            Change::updated("recurring_invoice", id, &new.name)
                .before(&old)
                .after(&new),
        )?;
        announce(tx, "recurring_invoice.updated", &new)?;
    }
    get(tx, id)
}

/// The screen `Delete`: the template row goes; bills it made stay and lose the link.
pub fn delete(tx: &Tx, user: &User, id: i64) -> Result<()> {
    let old = visible(tx, user, id)?;
    // Old delete unlinked the bills it made (the old relationship set the foreign key to null).
    twb_bills::import::clear_recurring_link(tx, id)?;
    tx.execute("DELETE FROM recurring_invoices WHERE id = ?1", [id])?;
    tx.log(Change::deleted("recurring_invoice", id, &old.name).before(&old))?;
    tx.event_for(
        "recurring_invoice.deleted",
        serde_json::json!({ "id": id, "user_id": old.created_by }),
        &Audience::new().user(old.created_by),
    )
}

/// Makes one bill from a template and moves its date on. `force`: also when not due (Generate now).
/// `None`: it is not due.
pub fn generate(tx: &Tx, caller: &User, id: i64, force: bool) -> Result<Option<Invoice>> {
    let ri = visible(tx, caller, id)?;
    may_write(tx, caller, ri.project_id, ri.client_id)?;
    let today = tx.today()?;
    if !force && !rules::should_generate_today(ri.is_active, ri.end_date, ri.next_run_date, today) {
        return Ok(None);
    }
    let creator = User::load(tx, ri.created_by)?
        .ok_or_else(|| Error::internal("the creator of the repeating bill is missing"))?;
    // The old service did not check the creator's current scope again: a repeating bill that
    // was set up correctly keeps running, with the creator as the bill's person.
    let mut bill_owner = creator.clone();
    bill_owner.is_admin = true;
    let due_date = today.add_days(ri.due_date_days);
    let invoice = twb_bills::create_bill(
        tx,
        &bill_owner,
        NewBill {
            client_id: ri.client_id,
            project_id: Some(ri.project_id),
            issue_date: Some(today),
            due_date: Some(due_date),
            currency_code: Some(ri.currency_code.clone()),
            client_name: Some(ri.client_name.clone()),
            client_email: ri.client_email.clone(),
            client_address: ri.client_address.clone(),
            notes: ri.notes.clone(),
            terms: ri.terms.clone(),
            tax_rate: Some(ri.tax_rate),
            tax2_rate: ri.tax2_rate,
            tax2_compound: ri.tax2_compound,
            template_id: ri.template_id,
            recurring_invoice_id: Some(ri.id),
            ..Default::default()
        },
    )?;
    let mut invoice = invoice;
    if ri.auto_include_time_entries {
        let entries = twb_bills::hours::unbilled(
            tx,
            &twb_bills::hours::Reach {
                project_ids: vec![ri.project_id],
                client_entries: None,
                from: None,
                to: None,
            },
        )?;
        if !entries.is_empty() {
            let ids: Vec<i64> = entries.iter().map(|entry| entry.id).collect();
            let added =
                twb_bills::hours::add_entries(tx, &creator, invoice.id, &ids, None, None, false)?;
            for warning in &added.warnings {
                tracing::warn!("recurring invoice {}: {}", ri.id, warning);
            }
            invoice = twb_bills::recalculate(tx, invoice.id)?;
        }
    }
    let scheduled = ri.next_run_date;
    let anchor = ri.start_date.unwrap_or(scheduled);
    let next = rules::next_run_date(&ri.frequency, ri.interval, scheduled, anchor)?;
    let now = tx.now();
    tx.execute(
        "UPDATE recurring_invoices SET next_run_date = ?1, last_generated_at = ?2, updated_at = ?2 WHERE id = ?3",
        params![next, now, ri.id],
    )?;
    let new = get(tx, ri.id)?;
    tx.log(
        Change::updated("recurring_invoice", ri.id, &ri.name)
            .before(&ri)
            .after(&new)
            .describe(format!(
                "Made bill {} from the repeating bill",
                invoice.invoice_number
            )),
    )?;
    Ok(Some(invoice))
}

/// The templates that run today (old `generate_recurring_invoices` query).
pub fn due_ids(c: &twb_core::rusqlite::Connection, today: Date) -> Result<Vec<i64>> {
    let mut q = c.prepare(
        "SELECT id FROM recurring_invoices WHERE is_active = 1 AND next_run_date <= ?1
         ORDER BY next_run_date, id",
    )?;
    let rows = q.query_map([today], |x| x.get(0))?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

/// The daily job of a template that reached its end date: it is switched off.
pub fn deactivate_internal(tx: &Tx, id: i64) -> Result<()> {
    let old = get(tx, id)?;
    if old.is_active {
        tx.execute(
            "UPDATE recurring_invoices SET is_active = 0, updated_at = ?1 WHERE id = ?2",
            params![tx.now(), id],
        )?;
        let new = get(tx, id)?;
        tx.log(
            Change::updated("recurring_invoice", id, &new.name)
                .before(&old)
                .after(&new)
                .describe("Reached the end date; switched off"),
        )?;
    }
    Ok(())
}

/// The id of a template for the job: `None` when it was removed since.
pub fn maybe_get(r: &Reader, id: i64) -> Result<Option<RecurringInvoice>> {
    find(r, id)
}

/// One bill that a template made, for the detail screen of the old view page.
#[derive(Debug, Clone, Serialize, TS)]
pub struct GeneratedBill {
    pub id: i64,
    pub invoice_number: String,
    pub issue_date: Date,
    pub due_date: Date,
    pub status: String,
    pub total_amount: Dec4,
    pub currency_code: String,
}

/// The last ten bills a template made, newest first.
pub fn generated_bills(r: &Reader, id: i64) -> Result<Vec<GeneratedBill>> {
    let mut q = r.prepare(
        "SELECT id, invoice_number, issue_date, due_date, status, total_amount, currency_code
         FROM invoices WHERE recurring_invoice_id = ?1 ORDER BY created_at DESC, id DESC LIMIT 10",
    )?;
    let rows = q.query_map([id], |x| {
        Ok(GeneratedBill {
            id: x.get(0)?,
            invoice_number: x.get(1)?,
            issue_date: x.get(2)?,
            due_date: x.get(3)?,
            status: x.get(4)?,
            total_amount: x.get(5)?,
            currency_code: x.get(6)?,
        })
    })?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

/// A person for a job: the creator of a template.
pub fn creator(r: &Reader, id: i64) -> Result<User> {
    User::load(r, id)?.ok_or_else(|| Error::internal("the creator is missing"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_empty_text_is_no_text() {
        assert_eq!(clean_opt(Some("  ")), None);
        assert_eq!(clean_opt(Some(" hi ")).as_deref(), Some("hi"));
    }
}
