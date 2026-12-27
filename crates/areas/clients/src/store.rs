//! Reading and writing clients, contacts, notes, attachments and messages, as the old program did.

use std::collections::BTreeMap;

use serde::Serialize;
use ts_rs::TS;
use twb_core::rusqlite::{OptionalExtension, Row, params};
use twb_core::serde_json::{Value, json};
use twb_core::{
    App, Audience, Change, Date, Dec4, Error, Event, Filter, Instant, ListQuery, ListSpec, Page,
    Reader, Result, Tx, User, list,
};

use crate::rules::{self, ClientStatus};

/// Keys and values of the client's custom fields (always text).
pub type CustomFields = BTreeMap<String, String>;

fn forbidden(text: &str) -> Error {
    Error {
        message: text.to_owned(),
        ..Error::forbidden()
    }
}

fn sql_err(e: Error) -> twb_core::rusqlite::Error {
    twb_core::rusqlite::Error::ToSqlConversionFailure(Box::new(e))
}

fn dup_name() -> Error {
    Error::field("name", "A client with this name already exists")
}

pub const CLIENT_COLS: &str = "id, name, description, contact_person, email, phone, address, street, postcode, city, country, vat_id, leitweg_id, sdi_codice_destinatario, pec_email, codice_fiscale, provincia, default_hourly_rate, billable, status, prepaid_hours_monthly, prepaid_reset_day, created_by, created_at, updated_at, portal_enabled, portal_username, portal_issues_enabled, custom_domain, custom_fields, reminder_policy_id, portal_password_hash, password_setup_token, password_setup_token_expires";

/// The same columns with the alias `c`, for queries that join.
pub const CLIENT_SELECT_C: &str = "c.id, c.name, c.description, c.contact_person, c.email, c.phone, c.address, c.street, c.postcode, c.city, c.country, c.vat_id, c.leitweg_id, c.sdi_codice_destinatario, c.pec_email, c.codice_fiscale, c.provincia, c.default_hourly_rate, c.billable, c.status, c.prepaid_hours_monthly, c.prepaid_reset_day, c.created_by, c.created_at, c.updated_at, c.portal_enabled, c.portal_username, c.portal_issues_enabled, c.custom_domain, c.custom_fields, c.reminder_policy_id, c.portal_password_hash, c.password_setup_token, c.password_setup_token_expires";

pub fn stored_from_row_c(x: &Row) -> twb_core::rusqlite::Result<StoredClient> {
    stored_from_row(x)
}

/// The stored row with its secrets. Never sent as it is.
#[derive(Debug, Clone)]
pub struct StoredClient {
    pub id: i64,
    pub name: String,
    pub description: Option<String>,
    pub contact_person: Option<String>,
    pub email: Option<String>,
    pub phone: Option<String>,
    pub address: Option<String>,
    pub street: Option<String>,
    pub postcode: Option<String>,
    pub city: Option<String>,
    pub country: Option<String>,
    pub vat_id: Option<String>,
    pub leitweg_id: Option<String>,
    pub sdi_codice_destinatario: Option<String>,
    pub pec_email: Option<String>,
    pub codice_fiscale: Option<String>,
    pub provincia: Option<String>,
    pub default_hourly_rate: Option<Dec4>,
    pub billable: bool,
    pub status: ClientStatus,
    pub prepaid_hours_monthly: Option<Dec4>,
    pub prepaid_reset_day: i64,
    pub created_by: Option<i64>,
    pub created_at: Instant,
    pub updated_at: Instant,
    pub portal_enabled: bool,
    pub portal_username: Option<String>,
    pub portal_issues_enabled: bool,
    pub custom_domain: Option<String>,
    pub custom_fields: Option<String>,
    pub reminder_policy_id: Option<i64>,
    pub portal_password_hash: Option<String>,
    pub password_setup_token: Option<String>,
    pub password_setup_token_expires: Option<Instant>,
}

fn stored_from_row(x: &Row) -> twb_core::rusqlite::Result<StoredClient> {
    Ok(StoredClient {
        id: x.get(0)?,
        name: x.get(1)?,
        description: x.get(2)?,
        contact_person: x.get(3)?,
        email: x.get(4)?,
        phone: x.get(5)?,
        address: x.get(6)?,
        street: x.get(7)?,
        postcode: x.get(8)?,
        city: x.get(9)?,
        country: x.get(10)?,
        vat_id: x.get(11)?,
        leitweg_id: x.get(12)?,
        sdi_codice_destinatario: x.get(13)?,
        pec_email: x.get(14)?,
        codice_fiscale: x.get(15)?,
        provincia: x.get(16)?,
        default_hourly_rate: x.get(17)?,
        billable: x.get(18)?,
        status: x.get(19)?,
        prepaid_hours_monthly: x.get(20)?,
        prepaid_reset_day: x.get(21)?,
        created_by: x.get(22)?,
        created_at: x.get(23)?,
        updated_at: x.get(24)?,
        portal_enabled: x.get(25)?,
        portal_username: x.get(26)?,
        portal_issues_enabled: x.get(27)?,
        custom_domain: x.get(28)?,
        custom_fields: x.get(29)?,
        reminder_policy_id: x.get(30)?,
        portal_password_hash: x.get(31)?,
        password_setup_token: x.get(32)?,
        password_setup_token_expires: x.get(33)?,
    })
}

pub fn load_stored(r: &Reader, id: i64) -> Result<Option<StoredClient>> {
    Ok(r.query_row(
        &format!("SELECT {CLIENT_COLS} FROM clients WHERE id = ?1"),
        [id],
        stored_from_row,
    )
    .optional()?)
}

fn parse_custom_fields_json(text: Option<&str>) -> CustomFields {
    text.and_then(|text| serde_json::from_str::<BTreeMap<String, Value>>(text).ok())
        .map(|map| {
            map.into_iter()
                .filter_map(|(k, v)| match v {
                    Value::Null => None,
                    Value::String(s) => Some((k, s)),
                    other => Some((k, other.to_string())),
                })
                .collect()
        })
        .unwrap_or_default()
}

fn custom_fields_of(stored: &StoredClient) -> CustomFields {
    parse_custom_fields_json(stored.custom_fields.as_deref())
}

/// The old create/edit check: every active mandatory definition of the client must have a value.
fn check_mandatory_fields(r: &Reader, fields: &CustomFields) -> Result<()> {
    for definition in custom_field_definitions(r)? {
        if definition.is_mandatory
            && fields
                .get(&definition.field_key)
                .map(|v| v.trim().is_empty())
                .unwrap_or(true)
        {
            return Err(Error::field(
                "custom_fields",
                format!("Custom field '{}' is required", definition.label),
            ));
        }
    }
    Ok(())
}

fn fields_json(fields: &CustomFields) -> Option<String> {
    if fields.is_empty() {
        None
    } else {
        Some(serde_json::to_string(fields).unwrap_or_else(|_| "{}".to_owned()))
    }
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct Client {
    pub id: i64,
    pub name: String,
    pub description: Option<String>,
    pub contact_person: Option<String>,
    pub email: Option<String>,
    pub phone: Option<String>,
    pub address: Option<String>,
    pub street: Option<String>,
    pub postcode: Option<String>,
    pub city: Option<String>,
    pub country: Option<String>,
    pub vat_id: Option<String>,
    pub leitweg_id: Option<String>,
    pub sdi_codice_destinatario: Option<String>,
    pub pec_email: Option<String>,
    pub codice_fiscale: Option<String>,
    pub provincia: Option<String>,
    pub default_hourly_rate: Option<Dec4>,
    pub billable: bool,
    pub status: ClientStatus,
    pub is_active: bool,
    pub total_projects: i64,
    pub active_projects: i64,
    pub total_hours: Dec4,
    pub total_billable_hours: Dec4,
    pub estimated_total_cost: Option<Dec4>,
    pub prepaid_hours_monthly: Option<Dec4>,
    pub prepaid_reset_day: i64,
    pub portal_enabled: bool,
    pub portal_username: Option<String>,
    pub portal_issues_enabled: bool,
    pub custom_domain: Option<String>,
    pub reminder_policy_id: Option<i64>,
    pub custom_fields: CustomFields,
    pub created_by: Option<i64>,
    pub created_at: Instant,
    pub updated_at: Instant,
    pub can_edit: bool,
    pub can_delete: bool,
}

pub fn build_client(r: &Reader, s: &StoredClient, user: &User) -> Result<Client> {
    let (total_projects, active_projects): (i64, i64) = r.query_row(
        "SELECT count(*), coalesce(sum(CASE WHEN status = 'active' THEN 1 ELSE 0 END), 0)
         FROM projects WHERE client_id = ?1",
        [s.id],
        |x| Ok((x.get(0)?, x.get(1)?)),
    )?;
    let (seconds, billable_seconds): (i64, i64) = r.query_row(
        "SELECT coalesce(sum(t.duration_seconds), 0),
                coalesce(sum(CASE WHEN t.billable = 1 THEN t.duration_seconds ELSE 0 END), 0)
         FROM time_entries t JOIN projects p ON p.id = t.project_id
         WHERE p.client_id = ?1 AND t.end_time IS NOT NULL AND t.duration_seconds IS NOT NULL",
        [s.id],
        |x| Ok((x.get(0)?, x.get(1)?)),
    )?;
    let total_hours = Dec4::hours_from_seconds(seconds)?.round_to(2)?;
    let total_billable_hours = Dec4::hours_from_seconds(billable_seconds)?.round_to(2)?;

    // Billable value as the old estimated_total_cost: the billable money of the finished entries on
    // this client's billable projects (the one rule of `twb_prices::money`), plus fixed fees.
    let cost = {
        let rows = twb_prices::money::billable_money(
            r,
            "t.end_time IS NOT NULL
             AND t.project_id IN (SELECT p.id FROM projects p WHERE p.client_id = ? AND p.billable = 1)",
            &[twb_core::rusqlite::types::Value::Integer(s.id)],
            false,
        )?;
        let cost = Dec4::sum(rows.iter().map(|e| e.amount))?;
        let fees: i64 = r.query_row(
            "SELECT coalesce(sum(f.amount), 0) FROM project_fees f JOIN projects p ON p.id = f.project_id
             WHERE p.client_id = ?1 AND p.billable = 1 AND p.is_fixed_fee = 1",
            [s.id],
            |x| x.get(0),
        )?;
        let currency: String = r.setting("currency")?;
        let decimals = twb_core::currency_decimals(&currency);
        cost.add(Dec4::from_raw(fees))?.round_to(decimals)?
    };

    Ok(Client {
        id: s.id,
        name: s.name.clone(),
        description: s.description.clone(),
        contact_person: s.contact_person.clone(),
        email: s.email.clone(),
        phone: s.phone.clone(),
        address: s.address.clone(),
        street: s.street.clone(),
        postcode: s.postcode.clone(),
        city: s.city.clone(),
        country: s.country.clone(),
        vat_id: s.vat_id.clone(),
        leitweg_id: s.leitweg_id.clone(),
        sdi_codice_destinatario: s.sdi_codice_destinatario.clone(),
        pec_email: s.pec_email.clone(),
        codice_fiscale: s.codice_fiscale.clone(),
        provincia: s.provincia.clone(),
        // A 0 on a client is "not set", as the old program showed it.
        default_hourly_rate: s.default_hourly_rate.filter(|r| !r.is_zero()),
        billable: s.billable,
        status: s.status,
        is_active: s.status == ClientStatus::Active,
        total_projects,
        active_projects,
        total_hours,
        total_billable_hours,
        estimated_total_cost: Some(cost),
        prepaid_hours_monthly: s.prepaid_hours_monthly,
        prepaid_reset_day: s.prepaid_reset_day,
        portal_enabled: s.portal_enabled,
        portal_username: s.portal_username.clone(),
        portal_issues_enabled: s.portal_issues_enabled,
        custom_domain: s.custom_domain.clone(),
        reminder_policy_id: s.reminder_policy_id,
        custom_fields: custom_fields_of(s),
        created_by: s.created_by,
        created_at: s.created_at,
        updated_at: s.updated_at,
        can_edit: rules::can_edit_client(user, s.created_by),
        can_delete: rules::can_delete_client(user, s.created_by),
    })
}

pub fn read_client(r: &Reader, id: i64, user: &User) -> Result<Option<Client>> {
    match load_stored(r, id)? {
        Some(s) => Ok(Some(build_client(r, &s, user)?)),
        None => Ok(None),
    }
}

/// The stored client, if this person may see it. Not visible is "not found".
pub fn visible_client(r: &Reader, user: &User, id: i64) -> Result<StoredClient> {
    let scope = user.scope(r)?;
    let stored = load_stored(r, id)?.ok_or_else(|| Error::not_found("Client not found"))?;
    if !scope.allows_client(id) {
        return Err(Error::not_found("Client not found"));
    }
    Ok(stored)
}

/// The stored client that this person may edit.
pub fn editable_client(r: &Reader, user: &User, id: i64) -> Result<StoredClient> {
    let stored = visible_client(r, user, id)?;
    if !rules::can_edit_client(user, stored.created_by) {
        return Err(forbidden("You do not have permission to edit this client"));
    }
    Ok(stored)
}

pub fn get_client(r: &Reader, user: &User, id: i64) -> Result<Client> {
    let stored = visible_client(r, user, id)?;
    build_client(r, &stored, user)
}

/// One page of clients, ordered by name unless `?sort=` says else.
pub fn page(
    r: &Reader,
    user: &User,
    status: Option<ClientStatus>,
    query: &ListQuery,
) -> Result<Page<Client>> {
    const SPEC: ListSpec = ListSpec {
        select: CLIENT_SELECT_C,
        from: "clients c",
        sort: &[
            ("name", "c.name"),
            ("contact_person", "c.contact_person"),
            ("email", "c.email"),
            ("status", "c.status"),
            ("created_at", "c.created_at"),
            ("updated_at", "c.updated_at"),
        ],
        price_sort: &[("default_hourly_rate", "c.default_hourly_rate")],
        default_sort: "name",
        search: &[
            "c.name",
            "c.description",
            "c.contact_person",
            "c.email",
            "c.custom_fields",
        ],
        ..ListSpec::DEFAULT
    };
    let scope = user.scope(r)?;
    let mut filter = Filter::new();
    filter.and(scope.clients("c.id"));
    if let Some(status) = status {
        filter.bind("c.status = ?", status.as_str().to_owned());
    }
    list(r, user, &SPEC, query, filter, |row| {
        let stored = stored_from_row(row)?;
        build_client(r, &stored, user).map_err(sql_err)
    })
}

/// All clients that fit the filters, for the CSV export.
pub fn export_clients(
    r: &Reader,
    user: &User,
    status: Option<ClientStatus>,
    search: Option<&str>,
) -> Result<Vec<Client>> {
    let scope = user.scope(r)?;
    let mut clauses = vec![scope.clients("c.id")];
    let mut values: Vec<String> = Vec::new();
    if let Some(status) = status {
        values.push(status.as_str().to_owned());
        clauses.push(format!("c.status = ?{}", values.len()));
    }
    if let Some(q) = search.map(str::trim).filter(|q| !q.is_empty()) {
        let like = format!(
            "%{}%",
            q.replace('\\', "\\\\")
                .replace('%', "\\%")
                .replace('_', "\\_")
        );
        values.push(like);
        let n = values.len();
        clauses.push(format!(
            "(twb_lower(c.name) LIKE twb_lower(?{n}) ESCAPE '\\' OR twb_lower(coalesce(c.description, '')) LIKE twb_lower(?{n}) ESCAPE '\\' OR twb_lower(coalesce(c.contact_person, '')) LIKE twb_lower(?{n}) ESCAPE '\\' OR twb_lower(coalesce(c.email, '')) LIKE twb_lower(?{n}) ESCAPE '\\' OR twb_lower(coalesce(c.custom_fields, '')) LIKE twb_lower(?{n}) ESCAPE '\\')"
        ));
    }
    let sql = format!(
        "SELECT {} FROM clients c WHERE {} ORDER BY c.name",
        CLIENT_SELECT_C,
        clauses.join(" AND ")
    );
    let mut q = r.prepare(&sql)?;
    let rows = q.query_map(
        twb_core::rusqlite::params_from_iter(values.iter()),
        stored_from_row_c,
    )?;
    let mut out = Vec::new();
    for row in rows {
        let stored = row?;
        out.push(build_client(r, &stored, user)?);
    }
    Ok(out)
}

/// A client of the old `/api/clients` dropdown list.
#[derive(Debug, Clone, Serialize, TS)]
pub struct ClientChoice {
    pub id: i64,
    pub name: String,
    pub default_rate: Option<Dec4>,
}

fn choices(r: &Reader, sql: &str) -> Result<Vec<ClientChoice>> {
    let mut q = r.prepare(sql)?;
    let rows = q.query_map([], |x| {
        Ok(ClientChoice {
            id: x.get(0)?,
            name: x.get(1)?,
            default_rate: x.get::<_, Option<Dec4>>(2)?.filter(|r| !r.is_zero()),
        })
    })?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

/// Active clients, ordered by name, for the dropdown of other areas.
pub fn get_active_clients(r: &Reader) -> Result<Vec<ClientChoice>> {
    choices(
        r,
        "SELECT c.id, c.name, c.default_hourly_rate FROM clients c WHERE c.status = 'active' ORDER BY c.name",
    )
}

/// The old `get_active_clients_for_user`: active clients this person may see.
pub fn get_active_clients_for_user(r: &Reader, user: &User) -> Result<Vec<ClientChoice>> {
    let scope = user.scope(r)?;
    let sql = format!(
        "SELECT c.id, c.name, c.default_hourly_rate FROM clients c WHERE c.status = 'active' AND {} ORDER BY c.name",
        scope.clients("c.id")
    );
    choices(r, &sql)
}

fn name_taken(r: &Reader, name: &str, except: Option<i64>) -> Result<bool> {
    let found: Option<i64> = r
        .query_row("SELECT id FROM clients WHERE name = ?1", [name], |x| {
            x.get(0)
        })
        .optional()?;
    Ok(found.is_some_and(|id| Some(id) != except))
}

/// Everything a new client can have.
#[derive(Debug, Default)]
pub struct NewClient {
    pub name: String,
    pub description: Option<String>,
    pub contact_person: Option<String>,
    pub email: Option<String>,
    pub phone: Option<String>,
    pub address: Option<String>,
    pub street: Option<String>,
    pub postcode: Option<String>,
    pub city: Option<String>,
    pub country: Option<String>,
    pub vat_id: Option<String>,
    pub leitweg_id: Option<String>,
    pub sdi_codice_destinatario: Option<String>,
    pub pec_email: Option<String>,
    pub codice_fiscale: Option<String>,
    pub provincia: Option<String>,
    pub default_hourly_rate: Option<Dec4>,
    pub billable: Option<bool>,
    pub prepaid_hours_monthly: Option<Dec4>,
    pub prepaid_reset_day: Option<i64>,
    pub custom_fields: Option<CustomFields>,
}

pub fn create(tx: &Tx, user: &User, new: NewClient) -> Result<Client> {
    let name = rules::check_name(&new.name)?;
    if name_taken(tx, &name, None)? {
        return Err(dup_name());
    }
    let email = rules::check_email(new.email.as_deref())?;
    let prepaid = rules::check_prepaid_hours(new.prepaid_hours_monthly)?;
    let reset_day = rules::check_reset_day(new.prepaid_reset_day.unwrap_or(1))?;
    let billable = new.billable.unwrap_or(true);
    let fields = new.custom_fields.unwrap_or_default();
    check_mandatory_fields(tx, &fields)?;
    let now = tx.now();
    tx.execute(
        "INSERT INTO clients (name, description, contact_person, email, phone, address, street, postcode, city,
             country, vat_id, leitweg_id, sdi_codice_destinatario, pec_email, codice_fiscale, provincia,
             default_hourly_rate, billable, status, prepaid_hours_monthly, prepaid_reset_day,
             created_by, created_at, updated_at, portal_enabled, portal_issues_enabled, custom_fields)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, 'active',
             ?19, ?20, ?21, ?22, ?22, 0, 1, ?23)",
        params![
            name,
            rules::clean_max(new.description.as_deref().unwrap_or(""), 2000),
            rules::clean_max(new.contact_person.as_deref().unwrap_or(""), 200),
            email,
            rules::clean_max(new.phone.as_deref().unwrap_or(""), 50),
            rules::clean_max(new.address.as_deref().unwrap_or(""), 500),
            rules::clean_max(new.street.as_deref().unwrap_or(""), 255),
            rules::clean_max(new.postcode.as_deref().unwrap_or(""), 32),
            rules::clean_max(new.city.as_deref().unwrap_or(""), 100),
            rules::two_letters(new.country.as_deref().unwrap_or("")),
            rules::clean_max(new.vat_id.as_deref().unwrap_or(""), 50),
            rules::clean_max(new.leitweg_id.as_deref().unwrap_or(""), 100),
            rules::clean_upper_max(new.sdi_codice_destinatario.as_deref().unwrap_or(""), 7),
            rules::clean_max(new.pec_email.as_deref().unwrap_or(""), 200),
            rules::clean_upper_max(new.codice_fiscale.as_deref().unwrap_or(""), 16),
            rules::two_letters(new.provincia.as_deref().unwrap_or("")),
            new.default_hourly_rate,
            billable,
            prepaid,
            reset_day,
            user.id,
            now,
            fields_json(&fields),
        ],
    )?;
    let id = tx.last_insert_rowid();
    let client = read_client(tx, id, user)?.ok_or_else(|| Error::internal("client vanished"))?;
    tx.log(Change::created("client", id, &client.name).after(&client))?;
    tx.event_for(
        "client.created",
        json!({"id": id, "client_id": id, "user_id": user.id}),
        &Audience::new().client(id),
    )?;
    Ok(client)
}

/// A change of a client. Absent = stays; `Some(None)` (JSON `null`) = removed.
#[derive(Debug, Default)]
pub struct ClientEdit {
    pub name: Option<String>,
    pub description: Option<Option<String>>,
    pub contact_person: Option<Option<String>>,
    pub email: Option<Option<String>>,
    pub phone: Option<Option<String>>,
    pub address: Option<Option<String>>,
    pub street: Option<Option<String>>,
    pub postcode: Option<Option<String>>,
    pub city: Option<Option<String>>,
    pub country: Option<Option<String>>,
    pub vat_id: Option<Option<String>>,
    pub leitweg_id: Option<Option<String>>,
    pub sdi_codice_destinatario: Option<Option<String>>,
    pub pec_email: Option<Option<String>>,
    pub codice_fiscale: Option<Option<String>>,
    pub provincia: Option<Option<String>>,
    pub default_hourly_rate: Option<Option<Dec4>>,
    pub billable: Option<bool>,
    pub prepaid_hours_monthly: Option<Option<Dec4>>,
    pub prepaid_reset_day: Option<i64>,
    pub portal_enabled: Option<bool>,
    pub portal_issues_enabled: Option<bool>,
    pub portal_username: Option<Option<String>>,
    /// Already hashed by the door, when a new password was typed.
    pub portal_password_hash: Option<String>,
    pub custom_domain: Option<Option<String>>,
    pub reminder_policy_id: Option<Option<i64>>,
    pub custom_fields: Option<Option<CustomFields>>,
    pub password_setup_token: Option<Option<String>>,
    pub password_setup_token_expires: Option<Option<Instant>>,
}

fn pick_text(old: Option<String>, change: Option<Option<String>>) -> Option<String> {
    match change {
        None => old,
        Some(None) => None,
        Some(Some(text)) => rules::clean(&text),
    }
}

fn pick_text_max(
    old: Option<String>,
    change: Option<Option<String>>,
    max: usize,
) -> Option<String> {
    match change {
        None => old,
        Some(None) => None,
        Some(Some(text)) => rules::clean_max(&text, max),
    }
}

fn pick_upper_max(
    old: Option<String>,
    change: Option<Option<String>>,
    max: usize,
) -> Option<String> {
    match change {
        None => old,
        Some(None) => None,
        Some(Some(text)) => rules::clean_upper_max(&text, max),
    }
}

fn pick_two(old: Option<String>, change: Option<Option<String>>) -> Option<String> {
    match change {
        None => old,
        Some(None) => None,
        Some(Some(text)) => rules::two_letters(&text),
    }
}

/// Updates a client as the old edit did, and makes the projects non-billable when the client becomes so.
/// Returns the client and the number of projects changed.
pub fn update(tx: &Tx, user: &User, id: i64, edit: ClientEdit) -> Result<(Client, usize)> {
    let stored = editable_client(tx, user, id)?;
    let before = build_client(tx, &stored, user)?;
    let name = match edit.name {
        Some(n) => rules::check_name(&n)?,
        None => stored.name.clone(),
    };
    if name != stored.name && name_taken(tx, &name, Some(id))? {
        return Err(dup_name());
    }
    let email = rules::check_email(pick_text(stored.email.clone(), edit.email).as_deref())?;
    let prepaid = rules::check_prepaid_hours(
        edit.prepaid_hours_monthly
            .unwrap_or(stored.prepaid_hours_monthly),
    )?;
    let reset_day =
        rules::check_reset_day(edit.prepaid_reset_day.unwrap_or(stored.prepaid_reset_day))?;
    let billable = edit.billable.unwrap_or(stored.billable);

    let portal_enabled = edit.portal_enabled.unwrap_or(stored.portal_enabled);
    let portal_issues_enabled = if portal_enabled {
        edit.portal_issues_enabled
            .unwrap_or(stored.portal_issues_enabled)
    } else {
        false
    };
    let portal_username = if portal_enabled {
        let username =
            pick_text(stored.portal_username.clone(), edit.portal_username).ok_or_else(|| {
                Error::field(
                    "portal_username",
                    "Portal username is required when enabling portal access.",
                )
            })?;
        let taken: Option<i64> = tx
            .query_row(
                "SELECT id FROM clients WHERE portal_username = ?1 AND id <> ?2",
                params![username, id],
                |x| x.get(0),
            )
            .optional()?;
        if taken.is_some() {
            return Err(Error::field(
                "portal_username",
                "This portal username is already in use by another client.",
            ));
        }
        Some(username)
    } else {
        None
    };
    let portal_password_hash = if portal_enabled {
        match edit.portal_password_hash {
            Some(hash) => Some(hash),
            None => stored.portal_password_hash.clone(),
        }
    } else {
        None
    };

    let custom_domain = match edit.custom_domain {
        None => stored.custom_domain.clone(),
        Some(None) => None,
        Some(Some(text)) => rules::normalize_domain(&text),
    };
    if let Some(domain) = &custom_domain {
        let taken: Option<i64> = tx
            .query_row(
                "SELECT id FROM clients WHERE custom_domain = ?1 AND id <> ?2",
                params![domain, id],
                |x| x.get(0),
            )
            .optional()?;
        if taken.is_some() {
            return Err(Error::field(
                "custom_domain",
                "That custom domain is already used by another client.",
            ));
        }
    }

    let reminder_policy_id = match edit.reminder_policy_id {
        None => stored.reminder_policy_id,
        Some(v) => v,
    };
    let custom_fields = match edit.custom_fields {
        None => stored.custom_fields.clone(),
        Some(None) => None,
        Some(Some(fields)) => fields_json(&fields),
    };
    check_mandatory_fields(tx, &parse_custom_fields_json(custom_fields.as_deref()))?;
    let token = match edit.password_setup_token {
        None => stored.password_setup_token.clone(),
        Some(v) => v,
    };
    let token_expires = match edit.password_setup_token_expires {
        None => stored.password_setup_token_expires,
        Some(v) => v,
    };

    let now = tx.now();
    tx.execute(
        "UPDATE clients SET name = ?1, description = ?2, contact_person = ?3, email = ?4, phone = ?5,
             address = ?6, street = ?7, postcode = ?8, city = ?9, country = ?10, vat_id = ?11,
             leitweg_id = ?12, sdi_codice_destinatario = ?13, pec_email = ?14, codice_fiscale = ?15,
             provincia = ?16, default_hourly_rate = ?17, billable = ?18, prepaid_hours_monthly = ?19,
             prepaid_reset_day = ?20, portal_enabled = ?21, portal_username = ?22,
             portal_password_hash = ?23, portal_issues_enabled = ?24, custom_domain = ?25,
             custom_fields = ?26, reminder_policy_id = ?27, password_setup_token = ?28,
             password_setup_token_expires = ?29, updated_at = ?30
         WHERE id = ?31",
        params![
            name,
            pick_text_max(stored.description.clone(), edit.description, 2000),
            pick_text_max(stored.contact_person.clone(), edit.contact_person, 200),
            email,
            pick_text_max(stored.phone.clone(), edit.phone, 50),
            pick_text_max(stored.address.clone(), edit.address, 500),
            pick_text_max(stored.street.clone(), edit.street, 255),
            pick_text_max(stored.postcode.clone(), edit.postcode, 32),
            pick_text_max(stored.city.clone(), edit.city, 100),
            pick_two(stored.country.clone(), edit.country),
            pick_text_max(stored.vat_id.clone(), edit.vat_id, 50),
            pick_text_max(stored.leitweg_id.clone(), edit.leitweg_id, 100),
            pick_upper_max(
                stored.sdi_codice_destinatario.clone(),
                edit.sdi_codice_destinatario,
                7
            ),
            pick_text_max(stored.pec_email.clone(), edit.pec_email, 200),
            pick_upper_max(stored.codice_fiscale.clone(), edit.codice_fiscale, 16),
            pick_two(stored.provincia.clone(), edit.provincia),
            edit.default_hourly_rate.unwrap_or(stored.default_hourly_rate),
            billable,
            prepaid,
            reset_day,
            portal_enabled,
            portal_username,
            &portal_password_hash,
            portal_issues_enabled,
            custom_domain,
            custom_fields,
            reminder_policy_id,
            token,
            token_expires,
            now,
            id,
        ],
    )?;

    // A new password or a portal switched off ends the sessions of the client's login.
    let switched_off = stored.portal_enabled && !portal_enabled;
    let new_password = portal_enabled && portal_password_hash != stored.portal_password_hash;
    if switched_off || new_password {
        twb_core::auth::end_own_client_sessions(tx, id)?;
    }

    let cascaded = if stored.billable && !billable {
        cascade_projects_non_billable(tx, id)?
    } else {
        0
    };

    let after = read_client(tx, id, user)?.ok_or_else(|| Error::internal("client vanished"))?;
    tx.log(
        Change::updated("client", id, &after.name)
            .before(&before)
            .after(&after),
    )?;
    tx.event_for(
        "client.updated",
        json!({"id": id, "client_id": id, "user_id": user.id}),
        &Audience::new().client(id),
    )?;
    Ok((after, cascaded))
}

/// The old cascade_projects_non_billable: all projects of a non-billable client become non-billable.
/// The projects area does the write inside this transaction (`on_in_tx`).
pub fn cascade_projects_non_billable(tx: &Tx, client_id: i64) -> Result<usize> {
    let answer = tx.in_tx("client.non_billable", json!({"client_id": client_id}))?;
    let count = answer
        .as_u64()
        .ok_or_else(|| Error::internal("client.non_billable answered no count"))?;
    Ok(count as usize)
}

pub fn set_status(tx: &Tx, user: &User, id: i64, status: ClientStatus) -> Result<Client> {
    let stored = editable_client(tx, user, id)?;
    match apply_status(tx, user, &stored, status)? {
        Some(client) => Ok(client),
        None => build_client(tx, &stored, user),
    }
}

/// Deletes a client that has no projects or invoices. Returns the stored file paths of its attachments.
pub fn delete(tx: &Tx, user: &User, id: i64) -> Result<Vec<String>> {
    let stored = visible_client(tx, user, id)?;
    if !rules::can_delete_client(user, stored.created_by) {
        return Err(forbidden("You do not have permission to delete clients"));
    }
    let projects: i64 = tx.query_row(
        "SELECT count(*) FROM projects WHERE client_id = ?1",
        [id],
        |x| x.get(0),
    )?;
    if projects > 0 {
        return Err(Error::conflict(
            "Cannot delete client with existing projects. Please delete all projects first.",
        ));
    }
    let invoices: i64 = tx.query_row(
        "SELECT count(*) FROM invoices WHERE client_id = ?1",
        [id],
        |x| x.get(0),
    )?;
    if invoices > 0 {
        return Err(Error::conflict(
            "Cannot delete client with existing invoices. Please delete all invoices first before deleting the client.",
        ));
    }
    let before = build_client(tx, &stored, user)?;
    let files = attachment_paths(tx, id)?;
    tx.execute(
        "DELETE FROM contact_communications WHERE contact_id IN (SELECT id FROM contacts WHERE client_id = ?1)",
        [id],
    )?;
    tx.execute("DELETE FROM contacts WHERE client_id = ?1", [id])?;
    tx.execute(
        "DELETE FROM client_notifications WHERE client_id = ?1",
        [id],
    )?;
    tx.execute(
        "DELETE FROM client_notification_preferences WHERE client_id = ?1",
        [id],
    )?;
    twb_core::auth::end_client_sessions(tx, id)?;
    tx.execute("DELETE FROM clients WHERE id = ?1", [id])?;
    tx.log(Change::deleted("client", id, &stored.name).before(&before))?;
    tx.event_for(
        "client.deleted",
        json!({"id": id, "client_id": id, "user_id": user.id}),
        &Audience::new().client(id),
    )?;
    Ok(files)
}

fn attachment_paths(r: &Reader, client_id: i64) -> Result<Vec<String>> {
    let mut q = r.prepare("SELECT file_path FROM client_attachments WHERE client_id = ?1")?;
    let rows = q.query_map([client_id], |x| x.get(0))?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

#[derive(Debug, Default, Serialize, TS)]
pub struct BulkResult {
    pub deleted: i64,
    pub skipped: i64,
    pub updated: i64,
    pub errors: Vec<String>,
}

pub fn bulk_delete(tx: &Tx, user: &User, ids: &[i64]) -> Result<(BulkResult, Vec<String>)> {
    let mut out = BulkResult::default();
    let mut files = Vec::new();
    let scope = user.scope(tx)?;
    for &id in ids {
        // A client this person may not see counts as not found: no name in a message.
        let Some(stored) = load_stored(tx, id)? else {
            continue;
        };
        if !scope.allows_client(id) {
            continue;
        }
        if !rules::can_delete_client(user, stored.created_by) {
            out.skipped += 1;
            out.errors
                .push(format!("'{}': Permission denied", stored.name));
            continue;
        }
        let projects: i64 = tx.query_row(
            "SELECT count(*) FROM projects WHERE client_id = ?1",
            [id],
            |x| x.get(0),
        )?;
        if projects > 0 {
            out.skipped += 1;
            out.errors.push(format!("'{}': Has projects", stored.name));
            continue;
        }
        let invoices: i64 = tx.query_row(
            "SELECT count(*) FROM invoices WHERE client_id = ?1",
            [id],
            |x| x.get(0),
        )?;
        if invoices > 0 {
            out.skipped += 1;
            out.errors.push(format!(
                "'{}': Has {invoices} invoice(s). Please delete all invoices first.",
                stored.name
            ));
            continue;
        }
        // The single door's steps; one bad row must not undo the rows already deleted.
        match delete(tx, user, id) {
            Ok(paths) => {
                files.extend(paths);
                out.deleted += 1;
            }
            Err(e) => {
                out.skipped += 1;
                out.errors.push(format!("'{}': {}", stored.name, e.message));
            }
        }
    }
    Ok((out, files))
}

/// The status change of one client: the same steps for the single and the bulk door.
fn apply_status(
    tx: &Tx,
    user: &User,
    stored: &StoredClient,
    status: ClientStatus,
) -> Result<Option<Client>> {
    if stored.status == status {
        return Ok(None);
    }
    let before = build_client(tx, stored, user)?;
    tx.execute(
        "UPDATE clients SET status = ?1, updated_at = ?2 WHERE id = ?3",
        params![status, tx.now(), stored.id],
    )?;
    if matches!(status, ClientStatus::Inactive | ClientStatus::Archived) {
        twb_core::auth::end_client_sessions(tx, stored.id)?;
    }
    let after =
        read_client(tx, stored.id, user)?.ok_or_else(|| Error::internal("client vanished"))?;
    tx.log(
        Change::updated("client", stored.id, &after.name)
            .before(&before)
            .after(&after),
    )?;
    let name = match status {
        ClientStatus::Active => "client.activated",
        ClientStatus::Inactive | ClientStatus::Archived => "client.archived",
    };
    tx.event_for(
        name,
        json!({"id": stored.id, "client_id": stored.id, "user_id": user.id, "status": status.as_str()}),
        &Audience::new().client(stored.id),
    )?;
    tx.event_for(
        "client.updated",
        json!({"id": stored.id, "client_id": stored.id, "user_id": user.id, "status": status.as_str()}),
        &Audience::new().client(stored.id),
    )?;
    Ok(Some(after))
}

pub fn bulk_status(tx: &Tx, user: &User, ids: &[i64], status: ClientStatus) -> Result<BulkResult> {
    let mut out = BulkResult::default();
    let scope = user.scope(tx)?;
    for &id in ids {
        let Some(stored) = load_stored(tx, id)? else {
            continue;
        };
        if !scope.allows_client(id) {
            continue;
        }
        if !rules::can_edit_client(user, stored.created_by) {
            out.skipped += 1;
            out.errors
                .push(format!("'{}': Permission denied", stored.name));
            continue;
        }
        if apply_status(tx, user, &stored, status)?.is_some() {
            out.updated += 1;
        }
    }
    Ok(out)
}

// ==================== Custom fields ====================

#[derive(Debug, Clone, Serialize, TS)]
pub struct CustomFieldDef {
    pub id: i64,
    pub field_key: String,
    pub label: String,
    pub description: Option<String>,
    pub is_mandatory: bool,
    pub order: i64,
}

pub fn custom_field_definitions(r: &Reader) -> Result<Vec<CustomFieldDef>> {
    let mut q = r.prepare(
        "SELECT id, field_key, label, description, is_mandatory, \"order\" FROM custom_field_definitions
         WHERE entity_type = 'client' AND is_active = 1 ORDER BY \"order\", id",
    )?;
    let rows = q.query_map([], |x| {
        Ok(CustomFieldDef {
            id: x.get(0)?,
            field_key: x.get(1)?,
            label: x.get(2)?,
            description: x.get(3)?,
            is_mandatory: x.get(4)?,
            order: x.get(5)?,
        })
    })?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

/// The old CustomFieldDefinition.count_clients_with_value.
pub fn count_clients_with_value(r: &Reader, field_key: &str) -> Result<i64> {
    let mut q = r.prepare("SELECT custom_fields FROM clients WHERE custom_fields IS NOT NULL")?;
    let rows = q.query_map([], |x| x.get::<_, String>(0))?;
    let mut count = 0;
    for row in rows {
        let text = row?;
        if let Ok(map) = serde_json::from_str::<BTreeMap<String, Value>>(&text)
            && map
                .get(field_key)
                .is_some_and(|v| !matches!(v, Value::Null) && v.as_str() != Some(""))
        {
            count += 1;
        }
    }
    Ok(count)
}

// ==================== Attachments ====================

#[derive(Debug, Clone, Serialize, TS)]
pub struct Attachment {
    pub id: i64,
    pub client_id: i64,
    pub filename: String,
    pub original_filename: String,
    pub file_size: i64,
    pub file_size_display: String,
    pub file_size_kb: Dec4,
    pub file_size_mb: Dec4,
    pub mime_type: Option<String>,
    pub description: Option<String>,
    pub is_visible_to_client: bool,
    pub uploaded_by: i64,
    pub uploader: Option<String>,
    pub uploaded_at: Instant,
    pub file_extension: String,
    pub is_image: bool,
    pub is_pdf: bool,
    pub is_document: bool,
    pub download_url: String,
}

const ATTACHMENT_SELECT: &str =
    "SELECT a.id, a.client_id, a.original_filename, a.file_size, a.mime_type,
    a.description, a.is_visible_to_client, a.uploaded_by, u.username, a.uploaded_at, a.filename
    FROM client_attachments a LEFT JOIN users u ON u.id = a.uploaded_by";

fn attachment_from_joined(x: &Row) -> twb_core::rusqlite::Result<Attachment> {
    let id: i64 = x.get(0)?;
    let original: String = x.get(2)?;
    let size: i64 = x.get(3)?;
    Ok(Attachment {
        id,
        client_id: x.get(1)?,
        filename: x.get(10)?,
        original_filename: original.clone(),
        file_size: size,
        file_size_display: rules::file_size_display(size),
        file_size_kb: rules::kb_of(size),
        file_size_mb: rules::mb_of(size),
        mime_type: x.get(4)?,
        description: x.get(5)?,
        is_visible_to_client: x.get(6)?,
        uploaded_by: x.get(7)?,
        uploader: x.get(8)?,
        uploaded_at: x.get(9)?,
        file_extension: rules::file_extension(&original),
        is_image: rules::is_image(&original),
        is_pdf: rules::is_pdf(&original),
        is_document: rules::is_document(&original),
        download_url: format!("/api/v1/clients/attachments/{id}/download"),
    })
}

pub fn attachments_of(r: &Reader, client_id: i64) -> Result<Vec<Attachment>> {
    let mut q = r.prepare(&format!(
        "{ATTACHMENT_SELECT} WHERE a.client_id = ?1 ORDER BY a.uploaded_at DESC, a.id DESC"
    ))?;
    let rows = q.query_map([client_id], attachment_from_joined)?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

pub fn attachment_by_id(r: &Reader, id: i64) -> Result<Option<Attachment>> {
    Ok(r.query_row(
        &format!("{ATTACHMENT_SELECT} WHERE a.id = ?1"),
        [id],
        attachment_from_joined,
    )
    .optional()?)
}

pub fn attachment_file(r: &Reader, id: i64) -> Result<Option<(i64, String, String)>> {
    Ok(r.query_row(
        "SELECT client_id, file_path, original_filename FROM client_attachments WHERE id = ?1",
        [id],
        |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?)),
    )
    .optional()?)
}

pub struct NewAttachment {
    pub client_id: i64,
    pub filename: String,
    pub original_filename: String,
    pub file_path: String,
    pub file_size: i64,
    pub mime_type: Option<String>,
    pub description: Option<String>,
    pub is_visible_to_client: bool,
    pub uploaded_by: i64,
}

pub fn create_attachment(tx: &Tx, new: NewAttachment, user: &User) -> Result<Attachment> {
    tx.execute(
        "INSERT INTO client_attachments (client_id, filename, original_filename, file_path, file_size,
             mime_type, description, is_visible_to_client, uploaded_by, uploaded_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
        params![
            new.client_id,
            new.filename,
            new.original_filename,
            new.file_path,
            new.file_size,
            new.mime_type,
            new.description,
            new.is_visible_to_client,
            new.uploaded_by,
            tx.now(),
        ],
    )?;
    let id = tx.last_insert_rowid();
    let attachment =
        attachment_by_id(tx, id)?.ok_or_else(|| Error::internal("attachment vanished"))?;
    tx.log(
        Change::created("client_attachment", id, &attachment.original_filename).after(&attachment),
    )?;
    tx.event_for(
        "client.attachment.uploaded",
        json!({"id": id, "client_id": new.client_id, "attachment_id": id, "user_id": user.id}),
        &Audience::new().client(new.client_id),
    )?;
    let _ = user;
    Ok(attachment)
}

pub fn delete_attachment(tx: &Tx, user: &User, id: i64) -> Result<(String, String)> {
    let Some((client_id, path, name)) = attachment_file(tx, id)? else {
        return Err(Error::not_found("Attachment not found"));
    };
    let stored = visible_client(tx, user, client_id)?;
    if !rules::can_edit_client(user, stored.created_by) {
        return Err(forbidden("You do not have permission to edit this client"));
    }
    let before = attachment_by_id(tx, id)?;
    tx.execute("DELETE FROM client_attachments WHERE id = ?1", [id])?;
    if let Some(a) = &before {
        tx.log(Change::deleted("client_attachment", id, &a.original_filename).before(a))?;
    }
    tx.event_for(
        "client.attachment.deleted",
        json!({"id": id, "client_id": client_id, "attachment_id": id, "user_id": user.id}),
        &Audience::new().client(client_id),
    )?;
    Ok((path, name))
}

// ==================== Client detail parts ====================

#[derive(Debug, Clone, Serialize, TS)]
pub struct ClientProject {
    pub id: i64,
    pub name: String,
    pub status: String,
    pub code: Option<String>,
    pub code_display: String,
}

pub fn client_project_list(r: &Reader, user: &User, client_id: i64) -> Result<Vec<ClientProject>> {
    let scope = user.scope(r)?;
    let sql = format!(
        "SELECT p.id, p.name, p.status, p.code FROM projects p
         WHERE p.client_id = ?1 AND {} ORDER BY p.name",
        scope.projects("p.id")
    );
    let mut q = r.prepare(&sql)?;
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
        Ok(ClientProject {
            id: x.get(0)?,
            name,
            status: x.get(2)?,
            code,
            code_display: display,
        })
    })?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct ClientEntry {
    pub id: i64,
    pub work_date: Date,
    pub start_time: Instant,
    pub end_time: Option<Instant>,
    pub project_id: Option<i64>,
    pub project_name: Option<String>,
    pub task_name: Option<String>,
    pub user_name: Option<String>,
    pub duration_seconds: i64,
    pub notes: Option<String>,
}

/// The last 20 finished entries of a client (direct or through its projects).
pub fn recent_entries(r: &Reader, user: &User, client_id: i64) -> Result<Vec<ClientEntry>> {
    let projects = client_project_list(r, user, client_id)?;
    let ids: Vec<i64> = projects.iter().map(|p| p.id).collect();
    let mut sql = String::from(
        "SELECT t.id, t.work_date, t.start_time, t.end_time, t.project_id, p.name, k.name,
                coalesce(u.full_name, u.username), coalesce(t.duration_seconds, 0), t.notes
         FROM time_entries t
         LEFT JOIN projects p ON p.id = t.project_id
         LEFT JOIN tasks k ON k.id = t.task_id
         LEFT JOIN users u ON u.id = t.user_id
         WHERE t.end_time IS NOT NULL AND (t.client_id = ?1",
    );
    if !ids.is_empty() {
        sql.push_str(&format!(
            " OR t.project_id IN ({})",
            ids.iter().map(i64::to_string).collect::<Vec<_>>().join(",")
        ));
    }
    sql.push_str(") ORDER BY t.start_time DESC LIMIT 20");
    let mut q = r.prepare(&sql)?;
    let rows = q.query_map([client_id], |x| {
        Ok(ClientEntry {
            id: x.get(0)?,
            work_date: x.get(1)?,
            start_time: x.get(2)?,
            end_time: x.get(3)?,
            project_id: x.get(4)?,
            project_name: x.get(5)?,
            task_name: x.get(6)?,
            user_name: x.get(7)?,
            duration_seconds: x.get(8)?,
            notes: x.get(9)?,
        })
    })?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct PrepaidOverview {
    pub month_start: Date,
    pub month_label: String,
    pub plan_hours: Dec4,
    pub consumed_hours: Dec4,
    pub remaining_hours: Dec4,
}

pub fn prepaid_overview(r: &Reader, stored: &StoredClient) -> Result<Option<PrepaidOverview>> {
    let Some(plan) = stored
        .prepaid_hours_monthly
        .filter(|h| !h.is_negative() && !h.is_zero())
    else {
        return Ok(None);
    };
    let today = r.today()?;
    let start = rules::prepaid_month_start(today, stored.prepaid_reset_day);
    let seconds: i64 = r.query_row(
        "SELECT coalesce(sum(seconds_consumed), 0) FROM client_prepaid_consumptions
         WHERE client_id = ?1 AND allocation_month = ?2",
        params![stored.id, start],
        |x| x.get(0),
    )?;
    let plan_hours = plan.round_to(2)?;
    let consumed = Dec4::hours_from_seconds(seconds)?.round_to(2)?;
    let remaining = plan_hours.sub(consumed)?.max(Dec4::ZERO);
    Ok(Some(PrepaidOverview {
        month_start: start,
        month_label: start.format("%Y-%m-%d"),
        plan_hours,
        consumed_hours: consumed,
        remaining_hours: remaining,
    }))
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct UnbilledPreview {
    pub entry_count: i64,
    pub total_hours: Dec4,
    pub blocked_no_project: bool,
}

pub fn unbilled_preview(r: &Reader, client_id: i64) -> Result<UnbilledPreview> {
    // The bills rule (bills/src/hours.rs UNBILLED): billable, finished, not marked paid, on no
    // active invoice link, not on a fixed-fee project.
    let (count, seconds, direct): (i64, i64, i64) = r.query_row(
        "SELECT count(*), coalesce(sum(t.duration_seconds), 0),
                coalesce(sum(CASE WHEN t.project_id IS NULL THEN 1 ELSE 0 END), 0)
         FROM time_entries t
         WHERE t.end_time IS NOT NULL AND t.billable = 1
           AND coalesce(t.paid, 0) = 0
           AND NOT EXISTS (SELECT 1 FROM invoice_time_links l
                           WHERE l.time_entry_id = t.id AND l.released_at IS NULL)
           AND NOT EXISTS (SELECT 1 FROM projects f
                           WHERE f.id = t.project_id AND f.is_fixed_fee = 1)
           AND (t.client_id = ?1 OR t.project_id IN (SELECT id FROM projects WHERE client_id = ?1))",
        [client_id],
        |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?)),
    )?;
    Ok(UnbilledPreview {
        entry_count: count,
        total_hours: Dec4::hours_from_seconds(seconds)?.round_to(2)?,
        blocked_no_project: direct > 0,
    })
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct ClientDetail {
    pub client: Client,
    pub contacts: Vec<Contact>,
    pub projects: Vec<ClientProject>,
    pub recent_time_entries: Vec<ClientEntry>,
    pub attachments: Vec<Attachment>,
    pub prepaid_overview: Option<PrepaidOverview>,
    pub custom_field_definitions: Vec<CustomFieldDef>,
    pub links: Vec<crate::helpers::RenderedLink>,
    pub can_invoice_unbilled_time: bool,
    pub unbilled_preview: UnbilledPreview,
}

// ==================== Notes ====================

#[derive(Debug, Clone, Serialize, TS)]
pub struct ClientNote {
    pub id: i64,
    pub content: String,
    pub client_id: i64,
    pub client_name: String,
    pub user_id: i64,
    pub author: Option<String>,
    pub author_full_name: Option<String>,
    pub author_name: String,
    pub is_important: bool,
    pub created_at: Instant,
    pub updated_at: Instant,
    pub can_edit: bool,
    pub can_delete: bool,
}

const NOTE_SELECT: &str = "SELECT n.id, n.content, n.client_id, cl.name, n.user_id, u.username, u.full_name,
    n.is_important, n.created_at, n.updated_at
    FROM client_notes n JOIN clients cl ON cl.id = n.client_id LEFT JOIN users u ON u.id = n.user_id";

fn note_from_row(x: &Row, user: &User) -> twb_core::rusqlite::Result<ClientNote> {
    let user_id: i64 = x.get(4)?;
    let author: Option<String> = x.get(5)?;
    let full: Option<String> = x.get(6)?;
    let author_name = match full.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(name) => name.to_owned(),
        None => author.clone().unwrap_or_else(|| "Unknown".to_owned()),
    };
    let allowed = user.is_admin || user.id == user_id;
    Ok(ClientNote {
        id: x.get(0)?,
        content: x.get(1)?,
        client_id: x.get(2)?,
        client_name: x.get(3)?,
        user_id,
        author,
        author_full_name: full,
        author_name,
        is_important: x.get(7)?,
        created_at: x.get(8)?,
        updated_at: x.get(9)?,
        can_edit: allowed,
        can_delete: allowed,
    })
}

pub fn notes_of_client(
    r: &Reader,
    user: &User,
    client_id: i64,
    important_first: bool,
    limit: Option<u32>,
    offset: u32,
) -> Result<Vec<ClientNote>> {
    let order = if important_first {
        "n.is_important DESC, n.created_at DESC, n.id DESC"
    } else {
        "n.created_at DESC, n.id DESC"
    };
    let sql = format!("{NOTE_SELECT} WHERE n.client_id = ?1 ORDER BY {order} LIMIT ?2 OFFSET ?3");
    let mut q = r.prepare(&sql)?;
    let limit = i64::from(limit.unwrap_or(100).clamp(1, 100));
    let rows = q.query_map(params![client_id, limit, i64::from(offset)], |x| {
        note_from_row(x, user)
    })?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

pub fn count_notes_of_client(r: &Reader, client_id: i64) -> Result<i64> {
    Ok(r.query_row(
        "SELECT count(*) FROM client_notes WHERE client_id = ?1",
        [client_id],
        |x| x.get(0),
    )?)
}

pub fn note_by_id(r: &Reader, user: &User, id: i64) -> Result<Option<ClientNote>> {
    Ok(
        r.query_row(&format!("{NOTE_SELECT} WHERE n.id = ?1"), [id], |x| {
            note_from_row(x, user)
        })
        .optional()?,
    )
}

/// The note, if this person may see its client.
pub fn visible_note(r: &Reader, user: &User, id: i64) -> Result<(ClientNote, StoredClient)> {
    let note = note_by_id(r, user, id)?.ok_or_else(|| Error::not_found("Note not found"))?;
    let client =
        visible_client(r, user, note.client_id).map_err(|_| Error::not_found("Note not found"))?;
    Ok((note, client))
}

pub fn create_note(
    tx: &Tx,
    user: &User,
    client_id: i64,
    content: &str,
    is_important: bool,
) -> Result<ClientNote> {
    let client = editable_client(tx, user, client_id)?;
    let content = content.trim();
    if content.is_empty() {
        return Err(Error::field("content", "Note content cannot be empty"));
    }
    let now = tx.now();
    tx.execute(
        "INSERT INTO client_notes (content, client_id, user_id, is_important, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?5)",
        params![content, client_id, user.id, is_important, now],
    )?;
    let id = tx.last_insert_rowid();
    let note = note_by_id(tx, user, id)?.ok_or_else(|| Error::internal("note vanished"))?;
    tx.log(Change::created("client_note", id, &note.client_name).after(&note))?;
    tx.event_for(
        "client_note.created",
        json!({"id": id, "client_id": client_id, "user_id": user.id}),
        &Audience::new().client(client_id),
    )?;
    let _ = client;
    Ok(note)
}

/// A note can be changed by its author or an admin, and only by someone who may edit the client.
fn editable_note(
    r: &Reader,
    user: &User,
    id: i64,
    need_edit_client: bool,
) -> Result<(ClientNote, StoredClient)> {
    let (note, client) = visible_note(r, user, id)?;
    if need_edit_client && !rules::can_edit_client(user, client.created_by) {
        return Err(forbidden("You do not have permission to edit this client"));
    }
    if !user.is_admin && note.user_id != user.id {
        return Err(forbidden("You do not have permission to edit this note"));
    }
    Ok((note, client))
}

pub fn update_note(
    tx: &Tx,
    user: &User,
    id: i64,
    content: Option<&str>,
    is_important: Option<bool>,
) -> Result<ClientNote> {
    let (old, _) = editable_note(tx, user, id, true)?;
    let content = match content {
        Some(text) => {
            let t = text.trim();
            if t.is_empty() {
                return Err(Error::field("content", "Note content cannot be empty"));
            }
            t.to_owned()
        }
        None => old.content.clone(),
    };
    let important = is_important.unwrap_or(old.is_important);
    tx.execute(
        "UPDATE client_notes SET content = ?1, is_important = ?2, updated_at = ?3 WHERE id = ?4",
        params![content, important, tx.now(), id],
    )?;
    let note = note_by_id(tx, user, id)?.ok_or_else(|| Error::internal("note vanished"))?;
    tx.log(
        Change::updated("client_note", id, &note.client_name)
            .before(&old)
            .after(&note),
    )?;
    tx.event_for(
        "client_note.updated",
        json!({"id": id, "client_id": note.client_id, "user_id": user.id}),
        &Audience::new().client(note.client_id),
    )?;
    Ok(note)
}

pub fn delete_note(tx: &Tx, user: &User, id: i64) -> Result<()> {
    let (old, _) = editable_note(tx, user, id, true)?;
    tx.execute("DELETE FROM client_notes WHERE id = ?1", [id])?;
    tx.log(Change::deleted("client_note", id, &old.client_name).before(&old))?;
    tx.event_for(
        "client_note.deleted",
        json!({"id": id, "client_id": old.client_id, "user_id": user.id}),
        &Audience::new().client(old.client_id),
    )
}

pub fn toggle_note_important(
    tx: &Tx,
    user: &User,
    client_id: i64,
    note_id: i64,
) -> Result<ClientNote> {
    let (old, client) = editable_note(tx, user, note_id, false)?;
    let _ = client;
    if old.client_id != client_id {
        return Err(Error::field(
            "note_id",
            "Note does not belong to this client",
        ));
    }
    let important = !old.is_important;
    tx.execute(
        "UPDATE client_notes SET is_important = ?1, updated_at = ?2 WHERE id = ?3",
        params![important, tx.now(), note_id],
    )?;
    let note = note_by_id(tx, user, note_id)?.ok_or_else(|| Error::internal("note vanished"))?;
    tx.log(
        Change::updated("client_note", note_id, &note.client_name)
            .before(&old)
            .after(&note),
    )?;
    tx.event_for(
        "client_note.importance_toggled",
        json!({"id": note_id, "client_id": client_id, "is_important": important, "user_id": user.id}),
        &Audience::new().client(client_id),
    )?;
    Ok(note)
}

/// Notes of the clients this person may see, newest first.
pub fn notes_visible(
    r: &Reader,
    user: &User,
    only_important: bool,
    client_id: Option<i64>,
    user_id: Option<i64>,
    limit: Option<i64>,
) -> Result<Vec<ClientNote>> {
    let scope = user.scope(r)?;
    let mut sql = format!("{NOTE_SELECT} WHERE {}", scope.clients("n.client_id"));
    if only_important {
        sql.push_str(" AND n.is_important = 1");
    }
    if let Some(client_id) = client_id {
        sql.push_str(&format!(" AND n.client_id = {client_id}"));
    }
    if let Some(user_id) = user_id {
        sql.push_str(&format!(" AND n.user_id = {user_id}"));
    }
    sql.push_str(" ORDER BY n.created_at DESC, n.id DESC");
    if let Some(limit) = limit {
        sql.push_str(&format!(" LIMIT {}", limit.clamp(1, 500)));
    }
    let mut q = r.prepare(&sql)?;
    let rows = q.query_map([], |x| note_from_row(x, user))?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

// ==================== Contacts ====================

#[derive(Debug, Clone, Serialize, TS)]
pub struct Contact {
    pub id: i64,
    pub client_id: i64,
    pub first_name: String,
    pub last_name: String,
    pub full_name: String,
    pub display_name: String,
    pub email: Option<String>,
    pub phone: Option<String>,
    pub mobile: Option<String>,
    pub title: Option<String>,
    pub department: Option<String>,
    pub role: Option<String>,
    pub is_primary: bool,
    pub address: Option<String>,
    pub notes: Option<String>,
    pub tags: Vec<String>,
    pub is_active: bool,
    pub created_by: i64,
    pub created_at: Instant,
    pub updated_at: Instant,
}

const CONTACT_COLS: &str = "id, client_id, first_name, last_name, email, phone, mobile, title, department, role, is_primary, address, notes, tags, is_active, created_by, created_at, updated_at";

fn contact_from_row(x: &Row) -> twb_core::rusqlite::Result<Contact> {
    let first: String = x.get(2)?;
    let last: String = x.get(3)?;
    let title: Option<String> = x.get(7)?;
    let full_name = format!("{first} {last}").trim().to_owned();
    let display_name = match title.as_deref().map(str::trim).filter(|t| !t.is_empty()) {
        Some(t) => format!("{full_name} - {t}"),
        None => full_name.clone(),
    };
    let tags: Option<String> = x.get(13)?;
    let tags = tags
        .map(|text| {
            text.split(',')
                .map(str::trim)
                .filter(|t| !t.is_empty())
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    Ok(Contact {
        id: x.get(0)?,
        client_id: x.get(1)?,
        first_name: first,
        last_name: last,
        full_name,
        display_name,
        email: x.get(4)?,
        phone: x.get(5)?,
        mobile: x.get(6)?,
        title,
        department: x.get(8)?,
        role: x.get(9)?,
        is_primary: x.get(10)?,
        address: x.get(11)?,
        notes: x.get(12)?,
        tags,
        is_active: x.get(14)?,
        created_by: x.get(15)?,
        created_at: x.get(16)?,
        updated_at: x.get(17)?,
    })
}

pub fn contact_by_id(r: &Reader, id: i64) -> Result<Option<Contact>> {
    Ok(r.query_row(
        &format!("SELECT {CONTACT_COLS} FROM contacts WHERE id = ?1"),
        [id],
        contact_from_row,
    )
    .optional()?)
}

pub fn active_contacts(r: &Reader, client_id: Option<i64>) -> Result<Vec<Contact>> {
    match client_id {
        Some(id) => {
            let mut q = r.prepare(&format!(
                "SELECT {CONTACT_COLS} FROM contacts WHERE is_active = 1 AND client_id = ?1
                 ORDER BY last_name, first_name, id"
            ))?;
            let rows = q.query_map([id], contact_from_row)?;
            Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
        }
        None => {
            let mut q = r.prepare(&format!(
                "SELECT {CONTACT_COLS} FROM contacts WHERE is_active = 1 ORDER BY last_name, first_name, id"
            ))?;
            let rows = q.query_map([], contact_from_row)?;
            Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
        }
    }
}

pub fn primary_contact(r: &Reader, client_id: i64) -> Result<Option<Contact>> {
    Ok(r.query_row(
        &format!(
            "SELECT {CONTACT_COLS} FROM contacts WHERE client_id = ?1 AND is_primary = 1 AND is_active = 1
             ORDER BY id LIMIT 1"
        ),
        [client_id],
        contact_from_row,
    )
    .optional()?)
}

#[derive(Debug, Default)]
pub struct ContactFields {
    pub first_name: String,
    pub last_name: String,
    pub email: Option<String>,
    pub phone: Option<String>,
    pub mobile: Option<String>,
    pub title: Option<String>,
    pub department: Option<String>,
    pub role: Option<String>,
    pub is_primary: bool,
    pub address: Option<String>,
    pub notes: Option<String>,
    pub tags: Option<String>,
}

fn tags_text(tags: Option<&str>) -> Option<String> {
    let t = tags.map(str::trim).unwrap_or("");
    (!t.is_empty()).then(|| t.to_owned())
}

fn unset_other_primaries(tx: &Tx, client_id: i64, except: Option<i64>) -> Result<()> {
    match except {
        Some(id) => {
            tx.execute(
                "UPDATE contacts SET is_primary = 0 WHERE client_id = ?1 AND id <> ?2 AND is_primary = 1",
                params![client_id, id],
            )?;
        }
        None => {
            tx.execute(
                "UPDATE contacts SET is_primary = 0 WHERE client_id = ?1 AND is_primary = 1",
                [client_id],
            )?;
        }
    }
    Ok(())
}

pub fn create_contact(tx: &Tx, user: &User, client_id: i64, f: ContactFields) -> Result<Contact> {
    let client = editable_client(tx, user, client_id)?;
    let first = f.first_name.trim();
    let last = f.last_name.trim();
    if first.is_empty() || last.is_empty() {
        return Err(
            Error::field("first_name", "first_name and last_name are required")
                .and_field("last_name", "first_name and last_name are required"),
        );
    }
    let now = tx.now();
    tx.execute(
        "INSERT INTO contacts (client_id, first_name, last_name, email, phone, mobile, title, department, role,
             is_primary, address, notes, tags, is_active, created_by, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, 1, ?14, ?15, ?15)",
        params![
            client_id,
            first,
            last,
            rules::clean(f.email.as_deref().unwrap_or("")),
            rules::clean(f.phone.as_deref().unwrap_or("")),
            rules::clean(f.mobile.as_deref().unwrap_or("")),
            rules::clean(f.title.as_deref().unwrap_or("")),
            rules::clean(f.department.as_deref().unwrap_or("")),
            rules::clean(f.role.as_deref().unwrap_or("")).unwrap_or_else(|| "contact".to_owned()),
            f.is_primary,
            rules::clean(f.address.as_deref().unwrap_or("")),
            rules::clean(f.notes.as_deref().unwrap_or("")),
            tags_text(f.tags.as_deref()),
            user.id,
            now,
        ],
    )?;
    let id = tx.last_insert_rowid();
    if f.is_primary {
        unset_other_primaries(tx, client_id, Some(id))?;
    }
    let contact = contact_by_id(tx, id)?.ok_or_else(|| Error::internal("contact vanished"))?;
    tx.log(Change::created("contact", id, &contact.full_name).after(&contact))?;
    tx.event_for(
        "contact.created",
        json!({"id": id, "client_id": client_id, "user_id": user.id}),
        &Audience::new().client(client_id),
    )?;
    let _ = client;
    Ok(contact)
}

#[derive(Debug, Default)]
pub struct ContactEdit {
    pub first_name: Option<String>,
    pub last_name: Option<String>,
    pub email: Option<Option<String>>,
    pub phone: Option<Option<String>>,
    pub mobile: Option<Option<String>>,
    pub title: Option<Option<String>>,
    pub department: Option<Option<String>>,
    pub role: Option<Option<String>>,
    pub is_primary: Option<bool>,
    pub address: Option<Option<String>>,
    pub notes: Option<Option<String>>,
    pub tags: Option<Option<String>>,
}

/// A contact that this person may edit, after checking the client.
pub fn editable_contact(r: &Reader, user: &User, id: i64) -> Result<(Contact, StoredClient)> {
    let contact = contact_by_id(r, id)?.ok_or_else(|| Error::not_found("Contact not found"))?;
    let client = visible_client(r, user, contact.client_id)
        .map_err(|_| Error::not_found("Contact not found"))?;
    if !rules::can_edit_client(user, client.created_by) {
        return Err(forbidden("You do not have permission to edit this client"));
    }
    Ok((contact, client))
}

pub fn update_contact(tx: &Tx, user: &User, id: i64, edit: ContactEdit) -> Result<Contact> {
    let (old, _) = editable_contact(tx, user, id)?;
    let first = match edit.first_name {
        Some(v) => {
            let t = v.trim();
            if t.is_empty() {
                return Err(Error::field(
                    "first_name",
                    "first_name and last_name are required",
                ));
            }
            t.to_owned()
        }
        None => old.first_name.clone(),
    };
    let last = match edit.last_name {
        Some(v) => {
            let t = v.trim();
            if t.is_empty() {
                return Err(Error::field(
                    "last_name",
                    "first_name and last_name are required",
                ));
            }
            t.to_owned()
        }
        None => old.last_name.clone(),
    };
    let role = pick_text(old.role.clone(), edit.role).unwrap_or_else(|| "contact".to_owned());
    let tags = match edit.tags {
        None => old.tags.join(","),
        Some(None) => String::new(),
        Some(Some(text)) => text.trim().to_owned(),
    };
    let primary = edit.is_primary.unwrap_or(old.is_primary);
    tx.execute(
        "UPDATE contacts SET first_name = ?1, last_name = ?2, email = ?3, phone = ?4, mobile = ?5,
             title = ?6, department = ?7, role = ?8, is_primary = ?9, address = ?10, notes = ?11,
             tags = ?12, updated_at = ?13 WHERE id = ?14",
        params![
            first,
            last,
            pick_text(old.email.clone(), edit.email),
            pick_text(old.phone.clone(), edit.phone),
            pick_text(old.mobile.clone(), edit.mobile),
            pick_text(old.title.clone(), edit.title),
            pick_text(old.department.clone(), edit.department),
            role,
            primary,
            pick_text(old.address.clone(), edit.address),
            pick_text(old.notes.clone(), edit.notes),
            rules::clean(&tags),
            tx.now(),
            id,
        ],
    )?;
    if primary && !old.is_primary {
        unset_other_primaries(tx, old.client_id, Some(id))?;
    }
    let contact = contact_by_id(tx, id)?.ok_or_else(|| Error::internal("contact vanished"))?;
    tx.log(
        Change::updated("contact", id, &contact.full_name)
            .before(&old)
            .after(&contact),
    )?;
    tx.event_for(
        "contact.updated",
        json!({"id": id, "client_id": contact.client_id, "user_id": user.id}),
        &Audience::new().client(contact.client_id),
    )?;
    Ok(contact)
}

pub fn delete_contact(tx: &Tx, user: &User, id: i64) -> Result<Contact> {
    let (old, _) = editable_contact(tx, user, id)?;
    tx.execute(
        "UPDATE contacts SET is_active = 0, is_primary = 0, updated_at = ?1 WHERE id = ?2",
        params![tx.now(), id],
    )?;
    let contact = contact_by_id(tx, id)?.ok_or_else(|| Error::internal("contact vanished"))?;
    tx.log(
        Change::updated("contact", id, &contact.full_name)
            .before(&old)
            .after(&contact),
    )?;
    tx.event_for(
        "contact.deleted",
        json!({"id": id, "client_id": contact.client_id, "user_id": user.id}),
        &Audience::new().client(contact.client_id),
    )?;
    Ok(contact)
}

pub fn set_primary_contact(tx: &Tx, user: &User, id: i64) -> Result<Contact> {
    let (old, _) = editable_contact(tx, user, id)?;
    unset_other_primaries(tx, old.client_id, None)?;
    tx.execute(
        "UPDATE contacts SET is_primary = 1, updated_at = ?1 WHERE id = ?2",
        params![tx.now(), id],
    )?;
    let contact = contact_by_id(tx, id)?.ok_or_else(|| Error::internal("contact vanished"))?;
    tx.log(
        Change::updated("contact", id, &contact.full_name)
            .before(&old)
            .after(&contact),
    )?;
    Ok(contact)
}

// ==================== Communications ====================

#[derive(Debug, Clone, Serialize, TS)]
pub struct Communication {
    pub id: i64,
    pub contact_id: i64,
    #[serde(rename = "type")]
    pub kind: String,
    pub subject: Option<String>,
    pub content: Option<String>,
    pub direction: String,
    pub status: Option<String>,
    pub communication_date: Instant,
    pub follow_up_date: Option<Instant>,
    pub related_project_id: Option<i64>,
    pub related_quote_id: Option<i64>,
    pub related_deal_id: Option<i64>,
    pub created_by: i64,
    pub created_at: Instant,
    pub updated_at: Instant,
}

const COMM_COLS: &str = "id, contact_id, type, subject, content, direction, status, communication_date, follow_up_date, related_project_id, related_quote_id, related_deal_id, created_by, created_at, updated_at";

fn comm_from_row(x: &Row) -> twb_core::rusqlite::Result<Communication> {
    Ok(Communication {
        id: x.get(0)?,
        contact_id: x.get(1)?,
        kind: x.get(2)?,
        subject: x.get(3)?,
        content: x.get(4)?,
        direction: x.get(5)?,
        status: x.get(6)?,
        communication_date: x.get(7)?,
        follow_up_date: x.get(8)?,
        related_project_id: x.get(9)?,
        related_quote_id: x.get(10)?,
        related_deal_id: x.get(11)?,
        created_by: x.get(12)?,
        created_at: x.get(13)?,
        updated_at: x.get(14)?,
    })
}

pub fn communications_of(r: &Reader, contact_id: i64, limit: u32) -> Result<Vec<Communication>> {
    let mut q = r.prepare(&format!(
        "SELECT {COMM_COLS} FROM contact_communications WHERE contact_id = ?1
         ORDER BY communication_date DESC, id DESC LIMIT ?2"
    ))?;
    let rows = q.query_map(
        params![contact_id, i64::from(limit.clamp(1, 500))],
        comm_from_row,
    )?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

pub struct NewCommunication {
    pub contact_id: i64,
    pub kind: String,
    pub subject: Option<String>,
    pub content: Option<String>,
    pub direction: String,
    pub status: Option<String>,
    pub communication_date: Option<Instant>,
    pub follow_up_date: Option<Instant>,
    pub related_project_id: Option<i64>,
    pub related_quote_id: Option<i64>,
    pub related_deal_id: Option<i64>,
}

pub fn create_communication(tx: &Tx, user: &User, new: NewCommunication) -> Result<Communication> {
    let (_, _) = editable_contact(tx, user, new.contact_id)?;
    let kind = rules::clean(&new.kind).unwrap_or_else(|| "note".to_owned());
    let direction = rules::clean(&new.direction).unwrap_or_else(|| "outbound".to_owned());
    let status = rules::clean(new.status.as_deref().unwrap_or("completed"));
    let now = tx.now();
    let date = new.communication_date.unwrap_or(now);
    tx.execute(
        "INSERT INTO contact_communications (contact_id, type, subject, content, direction,
             communication_date, follow_up_date, status, related_project_id, related_quote_id,
             related_deal_id, created_by, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?13)",
        params![
            new.contact_id,
            kind,
            rules::clean(new.subject.as_deref().unwrap_or("")),
            rules::clean(new.content.as_deref().unwrap_or("")),
            direction,
            date,
            new.follow_up_date,
            status,
            new.related_project_id,
            new.related_quote_id,
            new.related_deal_id,
            user.id,
            now,
        ],
    )?;
    let id = tx.last_insert_rowid();
    let comm = tx.query_row(
        &format!("SELECT {COMM_COLS} FROM contact_communications WHERE id = ?1"),
        [id],
        comm_from_row,
    )?;
    Ok(comm)
}

// ==================== Communication templates ====================
// The table belongs to the crm area (not built yet); this area reads and writes it with SQL.

#[derive(Debug, Clone, Serialize, TS)]
pub struct CommunicationTemplate {
    pub id: i64,
    pub name: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub subject: Option<String>,
    pub content: Option<String>,
    pub direction: String,
    pub is_active: bool,
    pub created_by: i64,
    pub created_at: Instant,
    pub updated_at: Instant,
}

const TEMPLATE_COLS: &str =
    "id, name, type, subject, content, direction, is_active, created_by, created_at, updated_at";

fn template_from_row(x: &Row) -> twb_core::rusqlite::Result<CommunicationTemplate> {
    Ok(CommunicationTemplate {
        id: x.get(0)?,
        name: x.get(1)?,
        kind: x.get(2)?,
        subject: x.get(3)?,
        content: x.get(4)?,
        direction: x.get(5)?,
        is_active: x.get(6)?,
        created_by: x.get(7)?,
        created_at: x.get(8)?,
        updated_at: x.get(9)?,
    })
}

pub fn active_templates(r: &Reader) -> Result<Vec<CommunicationTemplate>> {
    let mut q = r.prepare(&format!(
        "SELECT {TEMPLATE_COLS} FROM crm_communication_templates WHERE is_active = 1 ORDER BY name, id"
    ))?;
    let rows = q.query_map([], template_from_row)?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

pub fn template_by_id(r: &Reader, id: i64) -> Result<CommunicationTemplate> {
    r.query_row(
        &format!("SELECT {TEMPLATE_COLS} FROM crm_communication_templates WHERE id = ?1"),
        [id],
        template_from_row,
    )
    .optional()?
    .ok_or_else(|| Error::not_found("Template not found"))
}

#[derive(Debug, Default)]
pub struct TemplateFields {
    pub name: String,
    pub kind: Option<String>,
    pub subject: Option<Option<String>>,
    pub content: Option<Option<String>>,
    pub direction: Option<String>,
}

pub fn create_template(tx: &Tx, user: &User, f: TemplateFields) -> Result<CommunicationTemplate> {
    let name = f.name.trim();
    if name.is_empty() {
        return Err(Error::field("name", "Name is required"));
    }
    let now = tx.now();
    tx.execute(
        "INSERT INTO crm_communication_templates (name, type, subject, content, direction, is_active,
             created_by, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, 1, ?6, ?7, ?7)",
        params![
            name,
            rules::clean(f.kind.as_deref().unwrap_or("")).unwrap_or_else(|| "email".to_owned()),
            f.subject.flatten().and_then(|s| rules::clean(&s)),
            f.content.flatten().and_then(|s| rules::clean(&s)),
            rules::clean(f.direction.as_deref().unwrap_or(""))
                .unwrap_or_else(|| "outbound".to_owned()),
            user.id,
            now,
        ],
    )?;
    let id = tx.last_insert_rowid();
    template_by_id(tx, id)
}

pub fn update_template(tx: &Tx, id: i64, f: TemplateFields) -> Result<CommunicationTemplate> {
    let old = template_by_id(tx, id)?;
    let name = f.name.trim();
    let name = if name.is_empty() {
        old.name.clone()
    } else {
        name.to_owned()
    };
    let kind = rules::clean(f.kind.as_deref().unwrap_or("")).unwrap_or_else(|| old.kind.clone());
    let direction =
        rules::clean(f.direction.as_deref().unwrap_or("")).unwrap_or_else(|| old.direction.clone());
    let subject = match f.subject {
        None => old.subject.clone(),
        Some(None) => None,
        Some(Some(s)) => rules::clean(&s),
    };
    let content = match f.content {
        None => old.content.clone(),
        Some(None) => None,
        Some(Some(c)) => rules::clean(&c),
    };
    tx.execute(
        "UPDATE crm_communication_templates SET name = ?1, type = ?2, subject = ?3, content = ?4,
             direction = ?5, updated_at = ?6 WHERE id = ?7",
        params![name, kind, subject, content, direction, tx.now(), id],
    )?;
    template_by_id(tx, id)
}

// ==================== Messages (portal hub, team side) ====================
// The table belongs to the portal area (not built yet); this area reads and writes it with SQL.

#[derive(Debug, Clone, Serialize, TS)]
pub struct ClientMessage {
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

const MESSAGE_COLS: &str =
    "id, client_id, sender_type, sender_id, sender_name, body, attachments, read_at, created_at";

fn message_from_row(x: &Row) -> twb_core::rusqlite::Result<ClientMessage> {
    let attachments: Option<String> = x.get(6)?;
    Ok(ClientMessage {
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
}

pub fn messages_of(
    r: &Reader,
    client_id: i64,
    after_id: Option<i64>,
) -> Result<Vec<ClientMessage>> {
    match after_id {
        Some(after) => {
            let mut q = r.prepare(&format!(
                "SELECT {MESSAGE_COLS} FROM client_messages WHERE client_id = ?1 AND id > ?2
                 ORDER BY created_at ASC, id ASC LIMIT 500"
            ))?;
            let rows = q.query_map(params![client_id, after], message_from_row)?;
            Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
        }
        None => {
            let mut q = r.prepare(&format!(
                "SELECT {MESSAGE_COLS} FROM client_messages WHERE client_id = ?1
                 ORDER BY created_at ASC, id ASC LIMIT 500"
            ))?;
            let rows = q.query_map([client_id], message_from_row)?;
            Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
        }
    }
}

pub fn message_by_id(r: &Reader, id: i64) -> Result<Option<ClientMessage>> {
    Ok(r.query_row(
        &format!("SELECT {MESSAGE_COLS} FROM client_messages WHERE id = ?1"),
        [id],
        message_from_row,
    )
    .optional()?)
}

/// Marks the messages of the other side as read, as the team opening the hub did.
pub fn mark_thread_read(tx: &Tx, client_id: i64) -> Result<usize> {
    Ok(tx.execute(
        "UPDATE client_messages SET read_at = ?1 WHERE client_id = ?2 AND sender_type = 'client' AND read_at IS NULL",
        params![tx.now(), client_id],
    )?)
}

pub fn unread_for_team(r: &Reader, client_id: i64) -> Result<i64> {
    Ok(r.query_row(
        "SELECT count(*) FROM client_messages WHERE client_id = ?1 AND sender_type = 'client' AND read_at IS NULL",
        [client_id],
        |x| x.get(0),
    )?)
}

/// Adds a notification row for a client (the portal area calls this; clients owns the table).
#[allow(clippy::too_many_arguments)]
pub fn insert_notification(
    tx: &Tx,
    client_id: i64,
    kind: &str,
    title: &str,
    message: &str,
    link_url: Option<&str>,
    link_text: Option<&str>,
    metadata: &Value,
) -> Result<i64> {
    let metadata = if metadata.is_null() {
        json!({})
    } else {
        metadata.clone()
    };
    tx.execute(
        "INSERT INTO client_notifications (client_id, type, title, message, link_url, link_text, is_read,
             extra_data, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, 0, ?7, ?8)",
        params![
            client_id,
            kind,
            title,
            message,
            link_url,
            link_text,
            metadata.to_string(),
            tx.now()
        ],
    )?;
    Ok(tx.last_insert_rowid())
}

/// Marks one notification of this client as read; false when it is not of this client.
pub fn mark_notification_read_for_client(tx: &Tx, client_id: i64, id: i64) -> Result<bool> {
    let changed = tx.execute(
        "UPDATE client_notifications SET is_read = 1, read_at = ?1 WHERE id = ?2 AND client_id = ?3",
        params![tx.now(), id, client_id],
    )?;
    Ok(changed == 1)
}

/// Marks every unread notification of this client as read.
pub fn mark_all_notifications_read(tx: &Tx, client_id: i64) -> Result<usize> {
    Ok(tx.execute(
        "UPDATE client_notifications SET is_read = 1, read_at = ?1 WHERE client_id = ?2 AND is_read = 0",
        params![tx.now(), client_id],
    )?)
}

/// Marks the messages the team sent to the client as read by the client.
pub fn mark_messages_read_by_client(tx: &Tx, client_id: i64) -> Result<usize> {
    Ok(tx.execute(
        "UPDATE client_messages SET read_at = ?1 WHERE client_id = ?2 AND sender_type = 'team' AND read_at IS NULL",
        params![tx.now(), client_id],
    )?)
}

/// Adds a message from the client in the portal (the portal area calls this; clients owns the table).
pub fn insert_client_message(
    tx: &Tx,
    client_id: i64,
    client_name: &str,
    body: &str,
    attachments: &Value,
) -> Result<i64> {
    let attachment_text = serde_json::to_string(attachments)?;
    let now = tx.now();
    tx.execute(
        "INSERT INTO client_messages (client_id, sender_type, sender_id, sender_name, body, attachments,
             created_at, updated_at) VALUES (?1, 'client', ?1, ?2, ?3, ?4, ?5, ?5)",
        params![client_id, client_name, body, attachment_text, now],
    )?;
    Ok(tx.last_insert_rowid())
}

pub fn send_message(tx: &Tx, user: &User, client_id: i64, body: &str) -> Result<ClientMessage> {
    let _ = editable_client(tx, user, client_id)?;
    let body = body.trim();
    if body.is_empty() {
        return Err(Error::field("body", "Message cannot be empty."));
    }
    let now = tx.now();
    tx.execute(
        "INSERT INTO client_messages (client_id, sender_type, sender_id, sender_name, body, attachments,
             created_at, updated_at)
         VALUES (?1, 'team', ?2, ?3, ?4, '[]', ?5, ?5)",
        params![client_id, user.id, user.username, body, now],
    )?;
    let id = tx.last_insert_rowid();
    let msg = message_by_id(tx, id)?.ok_or_else(|| Error::internal("message vanished"))?;
    tx.event_for(
        "client_message.sent",
        json!({"id": id, "client_id": client_id, "user_id": user.id}),
        &Audience::new().client(client_id),
    )?;
    Ok(msg)
}

// ==================== Portal password setup ====================

pub fn set_password_setup_token(tx: &Tx, client_id: i64) -> Result<(String, String)> {
    let token = twb_core::auth::random_token();
    let expires = tx.now().add_seconds(24 * 3600);
    tx.execute(
        "UPDATE clients SET password_setup_token = ?1, password_setup_token_expires = ?2, updated_at = ?3 WHERE id = ?4",
        params![token, expires, tx.now(), client_id],
    )?;
    Ok((token, expires.to_string()))
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct ReminderPolicy {
    pub id: i64,
    pub name: String,
    pub is_default: bool,
}

/// Active reminder policies for the choice of a client (the table belongs to the reminders area).
pub fn reminder_policies(r: &Reader) -> Result<Vec<ReminderPolicy>> {
    let mut q = r.prepare(
        "SELECT id, name, is_default FROM reminder_policies WHERE active = 1 ORDER BY name, id",
    )?;
    let rows = q.query_map([], |x| {
        Ok(ReminderPolicy {
            id: x.get(0)?,
            name: x.get(1)?,
            is_default: x.get(2)?,
        })
    })?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

/// Listener of `custom_field_definition.deleted` (owned by notes): removes the value from every
/// client that has one, so notes never writes the clients table.
pub async fn on_custom_field_definition_deleted(app: App, event: Event) -> Result<()> {
    let Some(key) = event
        .payload
        .get("field_key")
        .and_then(Value::as_str)
        .map(str::to_owned)
    else {
        return Ok(());
    };
    app.write(move |tx| {
        let rows: Vec<(i64, String, Option<String>)> = {
            let mut q = tx.prepare(
                "SELECT id, name, custom_fields FROM clients WHERE custom_fields IS NOT NULL",
            )?;
            let rows = q.query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?;
            rows.collect::<twb_core::rusqlite::Result<_>>()?
        };
        let now = tx.now();
        for (id, name, text) in rows {
            let Some(mut map) = text
                .as_deref()
                .and_then(|t| serde_json::from_str::<BTreeMap<String, Value>>(t).ok())
            else {
                continue;
            };
            let has_value = map.get(&key).is_some_and(|v| match v {
                Value::Null => false,
                Value::String(s) => !s.trim().is_empty(),
                _ => true,
            });
            if !has_value {
                continue;
            }
            let before = Value::Object(map.clone().into_iter().collect());
            map.remove(&key);
            let after = Value::Object(map.clone().into_iter().collect());
            let stored = if map.is_empty() {
                None
            } else {
                Some(after.to_string())
            };
            tx.execute(
                "UPDATE clients SET custom_fields = ?1, updated_at = ?2 WHERE id = ?3",
                params![stored, now, id],
            )?;
            tx.log(
                Change::updated("client", id, &name)
                    .describe("Removed a deleted custom field")
                    .before(&json!({"custom_fields": before}))
                    .after(&json!({"custom_fields": after})),
            )?;
        }
        Ok(())
    })
    .await
}

/// Fields an import gives a client (the Harvest move).
pub struct ImportClient {
    pub name: String,
    pub address: Option<String>,
    pub created_by: i64,
    pub status: String,
}

/// Import mode: makes a client with the given fields and logs it (`Loaded from Harvest`).
/// No welcome mail, no events, no status change.
pub fn import_client(tx: &Tx, new: ImportClient) -> Result<i64> {
    let now = tx.now();
    tx.execute(
        "INSERT INTO clients (name, address, created_by, status, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?5)",
        params![new.name, new.address, new.created_by, new.status, now],
    )?;
    let id = tx.last_insert_rowid();
    tx.log(
        Change::created("client", id, &new.name)
            .describe("Loaded from Harvest")
            .after(&json!({"name": new.name})),
    )?;
    Ok(id)
}

/// Fields an import gives a contact of a client (the Harvest move).
pub struct ImportContact {
    pub client_id: i64,
    pub first_name: String,
    pub last_name: String,
    pub created_by: i64,
    pub email: Option<String>,
    pub phone: Option<String>,
    pub mobile: Option<String>,
    pub title: Option<String>,
    pub label: String,
}

/// Import mode: makes a contact with the given fields and logs it (`Loaded from Harvest`).
pub fn import_contact(tx: &Tx, new: ImportContact) -> Result<i64> {
    let now = tx.now();
    tx.execute(
        "INSERT INTO contacts (client_id, first_name, last_name, created_by, email, phone, mobile, title,
             role, is_active, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 'contact', 1, ?9, ?9)",
        params![
            new.client_id,
            new.first_name,
            new.last_name,
            new.created_by,
            new.email,
            new.phone,
            new.mobile,
            new.title,
            now
        ],
    )?;
    let id = tx.last_insert_rowid();
    tx.log(
        Change::created("contact", id, &new.label)
            .describe("Loaded from Harvest")
            .after(&json!({"client_id": new.client_id})),
    )?;
    Ok(id)
}

/// One synced mail thread linked to a client (old `EmailThread.to_dict` of the CRM e-mail sync).
#[derive(Debug, Clone, Serialize, TS)]
pub struct EmailThread {
    pub id: i64,
    pub provider: String,
    pub external_thread_id: String,
    pub subject: Option<String>,
    pub snippet: Option<String>,
    pub participants: Vec<String>,
    pub client_id: Option<i64>,
    pub lead_id: Option<i64>,
    pub deal_id: Option<i64>,
    pub last_message_at: Option<Instant>,
    pub message_count: i64,
}

/// The synced email threads of a client, newest message first (old `threads_for_client`, limit 20).
pub fn client_email_threads(r: &Reader, client_id: i64, limit: i64) -> Result<Vec<EmailThread>> {
    let mut q = r.prepare(
        "SELECT t.id, t.provider, t.external_thread_id, t.subject, t.snippet, t.participants, t.client_id,
                t.lead_id, t.deal_id, t.last_message_at,
                (SELECT count(*) FROM email_messages m WHERE m.thread_id = t.id)
         FROM email_threads t WHERE t.client_id = ?1
         ORDER BY t.last_message_at DESC LIMIT ?2",
    )?;
    let rows = q.query_map(params![client_id, limit], |x| {
        let participants: Option<String> = x.get(5)?;
        let participants: Vec<String> = participants
            .as_deref()
            .and_then(|text| serde_json::from_str(text).ok())
            .unwrap_or_default();
        Ok(EmailThread {
            id: x.get(0)?,
            provider: x.get(1)?,
            external_thread_id: x.get(2)?,
            subject: x.get(3)?,
            snippet: x.get(4)?,
            participants,
            client_id: x.get(6)?,
            lead_id: x.get(7)?,
            deal_id: x.get(8)?,
            last_message_at: x.get(9)?,
            message_count: x.get(10)?,
        })
    })?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn custom_fields_are_text_pairs() {
        let map: CustomFields = [("erp".to_owned(), "42".to_owned())].into_iter().collect();
        let text = fields_json(&map).unwrap();
        let stored = StoredClient {
            id: 1,
            name: "A".into(),
            description: None,
            contact_person: None,
            email: None,
            phone: None,
            address: None,
            street: None,
            postcode: None,
            city: None,
            country: None,
            vat_id: None,
            leitweg_id: None,
            sdi_codice_destinatario: None,
            pec_email: None,
            codice_fiscale: None,
            provincia: None,
            default_hourly_rate: None,
            billable: true,
            status: ClientStatus::Active,
            prepaid_hours_monthly: None,
            prepaid_reset_day: 1,
            created_by: None,
            created_at: Instant::parse("2026-03-04T10:00:00Z").unwrap(),
            updated_at: Instant::parse("2026-03-04T10:00:00Z").unwrap(),
            portal_enabled: false,
            portal_username: None,
            portal_issues_enabled: true,
            custom_domain: None,
            custom_fields: Some(text),
            reminder_policy_id: None,
            portal_password_hash: None,
            password_setup_token: None,
            password_setup_token_expires: None,
        };
        assert_eq!(custom_fields_of(&stored).get("erp"), Some(&"42".to_owned()));
    }
}
