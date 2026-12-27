//! Reading and writing `billing_entities`, `payment_accounts`, `billing_entity_number_series`,
//! `billing_entity_number_counters` and `client_entities`.
//!
//! Other areas' tables (`invoices`, `clients`, `settings`, template tables) are only read.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use twb_core::rusqlite::{OptionalExtension, Row, params};
use twb_core::{
    Audience, Change, Date, Dec4, Error, Filter, Instant, ListQuery, ListSpec, Page, Reader,
    Result, Tx, User, list, modules,
};

use crate::rules;

/// Admin events go only to people who may manage the office settings (live screens).
fn admin_audience() -> Audience {
    Audience::new().permission("manage_settings")
}

pub const MODULE_ID: &str = "billing_entities";
pub const CLIENT_ENTITIES_MODULE_ID: &str = "client_entities";

fn in_use(message: &str) -> Error {
    Error::new(
        twb_core::axum::http::StatusCode::CONFLICT,
        "in_use",
        message,
    )
}

// --- modules ---------------------------------------------------------------------------------------

/// Whether a module is on for the whole office (Settings only, as old `_module_on_by_settings`).
fn module_on_settings(id: &str, disabled: &BTreeSet<String>) -> bool {
    let Some(module) = modules::module(id) else {
        return false;
    };
    if module.category == "core" {
        return true;
    }
    if !module
        .depends_on
        .iter()
        .all(|dep| module_on_settings(dep, disabled))
    {
        return false;
    }
    !disabled.contains(id)
}

/// Whether a module is on in Settings (whoever is signed in).
pub fn module_enabled_settings(r: &Reader, id: &str) -> Result<bool> {
    let text: String = r.setting("disabled_module_ids")?;
    let disabled: BTreeSet<String> = serde_json::from_str(&text).unwrap_or_default();
    Ok(module_on_settings(id, &disabled))
}

/// True when invoice numbers come from the entities' series: the Legal entities module is on.
pub fn numbering_on(r: &Reader) -> Result<bool> {
    module_enabled_settings(r, MODULE_ID)
}

/// Whether the Client legal entities module is on (Settings only).
pub fn client_entities_on(r: &Reader) -> Result<bool> {
    module_enabled_settings(r, CLIENT_ENTITIES_MODULE_ID)
}

// --- billing entities ------------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, TS)]
pub struct BillingEntity {
    pub id: i64,
    pub short_name: String,
    pub legal_name: String,
    pub country: Option<String>,
    pub registration_number: Option<String>,
    pub vat_number: Option<String>,
    pub address: Option<String>,
    pub email: Option<String>,
    pub phone: Option<String>,
    pub website: Option<String>,
    pub logo_filename: Option<String>,
    pub pdf_template: Option<String>,
    pub number_format: Option<String>,
    pub number_counter: i64,
    pub default_vat_category: Option<String>,
    pub default_tax_rate: Option<Dec4>,
    pub default_vat_exemption_code: Option<String>,
    pub default_vat_exemption_reason: Option<String>,
    pub default_terms: Option<String>,
    pub default_notes: Option<String>,
    pub status: String,
    pub created_at: Instant,
    pub updated_at: Instant,
}

impl BillingEntity {
    pub fn is_active(&self) -> bool {
        self.status == "active"
    }

    /// The "From" block of an invoice, copied into the invoice when it is created.
    pub fn seller_snapshot(&self) -> SellerSnapshot {
        let legal_name = if self.legal_name.trim().is_empty() {
            self.short_name.clone()
        } else {
            self.legal_name.clone()
        };
        SellerSnapshot {
            billing_entity_id: self.id,
            legal_name,
            registration_number: self.registration_number.clone().unwrap_or_default(),
            vat_number: self.vat_number.clone().unwrap_or_default(),
            address: self.address.clone().unwrap_or_default(),
            country: self.country.clone().unwrap_or_default(),
            email: self.email.clone().unwrap_or_default(),
            phone: self.phone.clone().unwrap_or_default(),
            website: self.website.clone().unwrap_or_default(),
            logo_filename: self.logo_filename.clone().unwrap_or_default(),
        }
    }

    /// The active payment accounts of this entity (by currency, as the old relation).
    pub fn active_payment_accounts(&self, r: &Reader) -> Result<Vec<PaymentAccount>> {
        let accounts = list_accounts(r, self.id)?;
        Ok(accounts.into_iter().filter(|a| a.is_active()).collect())
    }
}

/// The "From" block copied into an invoice.
#[derive(Debug, Clone, Serialize, Deserialize, TS, Default)]
pub struct SellerSnapshot {
    pub billing_entity_id: i64,
    pub legal_name: String,
    pub registration_number: String,
    pub vat_number: String,
    pub address: String,
    pub country: String,
    pub email: String,
    pub phone: String,
    pub website: String,
    pub logo_filename: String,
}

const ENTITY_COLUMNS: &str = "id, short_name, legal_name, country, registration_number, vat_number, address, email,
    phone, website, logo_filename, pdf_template, number_format, number_counter, default_vat_category,
    default_tax_rate, default_vat_exemption_code, default_vat_exemption_reason, default_terms,
    default_notes, status, created_at, updated_at";

fn entity_from_row(row: &Row) -> twb_core::rusqlite::Result<BillingEntity> {
    Ok(BillingEntity {
        id: row.get(0)?,
        short_name: row.get(1)?,
        legal_name: row.get(2)?,
        country: row.get(3)?,
        registration_number: row.get(4)?,
        vat_number: row.get(5)?,
        address: row.get(6)?,
        email: row.get(7)?,
        phone: row.get(8)?,
        website: row.get(9)?,
        logo_filename: row.get(10)?,
        pdf_template: row.get(11)?,
        number_format: row.get(12)?,
        number_counter: row.get(13)?,
        default_vat_category: row.get(14)?,
        default_tax_rate: row.get(15)?,
        default_vat_exemption_code: row.get(16)?,
        default_vat_exemption_reason: row.get(17)?,
        default_terms: row.get(18)?,
        default_notes: row.get(19)?,
        status: row.get(20)?,
        created_at: row.get(21)?,
        updated_at: row.get(22)?,
    })
}

pub fn list_entities(r: &Reader) -> Result<Vec<BillingEntity>> {
    let mut q = r.prepare(&format!(
        "SELECT {ENTITY_COLUMNS} FROM billing_entities ORDER BY status, short_name, id"
    ))?;
    let rows = q.query_map([], entity_from_row)?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

/// One row of the legal-entities list.
#[derive(Debug, Clone, Serialize, TS)]
pub struct EntityListItem {
    pub id: i64,
    pub short_name: String,
    pub legal_name: String,
    pub country: Option<String>,
    pub status: String,
    pub logo_filename: Option<String>,
    pub account_count: i64,
    pub is_used: bool,
}

/// One page of the legal-entities list (`?q&sort&page&per_page`).
pub fn page_entities(r: &Reader, user: &User, query: &ListQuery) -> Result<Page<EntityListItem>> {
    const SPEC: ListSpec = ListSpec {
        select: "e.id, e.short_name, e.legal_name, e.country, e.status, e.logo_filename,
                 (SELECT count(*) FROM payment_accounts a WHERE a.billing_entity_id = e.id),
                 EXISTS (SELECT 1 FROM invoices i WHERE i.billing_entity_id = e.id)",
        from: "billing_entities e",
        sort: &[
            ("short_name", "e.short_name"),
            ("legal_name", "e.legal_name"),
            ("status", "e.status"),
            ("country", "e.country"),
        ],
        default_sort: "short_name",
        search: &["e.short_name", "e.legal_name"],
        ..ListSpec::DEFAULT
    };
    list(r, user, &SPEC, query, Filter::new(), |row| {
        Ok(EntityListItem {
            id: row.get(0)?,
            short_name: row.get(1)?,
            legal_name: row.get(2)?,
            country: row.get(3)?,
            status: row.get(4)?,
            logo_filename: row.get(5)?,
            account_count: row.get(6)?,
            is_used: row.get(7)?,
        })
    })
}

pub fn find_entity(r: &Reader, id: i64) -> Result<Option<BillingEntity>> {
    Ok(r.query_row(
        &format!("SELECT {ENTITY_COLUMNS} FROM billing_entities WHERE id = ?1"),
        [id],
        entity_from_row,
    )
    .optional()?)
}

pub fn get_entity(r: &Reader, id: i64) -> Result<BillingEntity> {
    find_entity(r, id)?.ok_or_else(|| Error::not_found("Legal entity not found"))
}

/// True when an invoice names this entity (then it can only be archived).
pub fn entity_is_used(r: &Reader, id: i64) -> Result<bool> {
    Ok(r.query_row(
        "SELECT EXISTS (SELECT 1 FROM invoices WHERE billing_entity_id = ?1)",
        [id],
        |x| x.get(0),
    )?)
}

/// The cleaned values of an entity form.
#[derive(Debug, Clone, Default)]
pub struct EntityValues {
    pub short_name: String,
    pub legal_name: String,
    pub country: Option<String>,
    pub registration_number: Option<String>,
    pub vat_number: Option<String>,
    pub address: Option<String>,
    pub email: Option<String>,
    pub phone: Option<String>,
    pub website: Option<String>,
    pub pdf_template: Option<Option<String>>,
    pub default_vat_category: Option<String>,
    pub default_tax_rate: Option<Dec4>,
    pub default_vat_exemption_code: Option<String>,
    pub default_vat_exemption_reason: Option<String>,
    pub default_terms: Option<String>,
}

/// A value that was sent or left out (old `if "key" in request.form`).
pub fn pdf_template_value(
    was_sent: bool,
    value: Option<&str>,
    r: &Reader,
) -> Result<Option<Option<String>>> {
    if !was_sent {
        return Ok(None);
    }
    let Some(clean) = rules::clean_field(value, Some(64)) else {
        return Ok(Some(None));
    };
    let exists = template_ref_exists(r, &clean)?;
    Ok(Some(if exists { Some(clean) } else { None }))
}

/// Clean an entity form's values. `old` is the saved entity on update.
pub fn clean_entity_values(
    r: &Reader,
    raw: &EntityRawInput,
    old: Option<&BillingEntity>,
) -> Result<EntityValues> {
    let short_name = match rules::clean_field(raw.short_name.as_deref(), Some(200)) {
        Some(name) => name,
        None => match old {
            Some(e) => e.short_name.clone(),
            None => String::new(),
        },
    };
    if old.is_none() && short_name.is_empty() {
        return Err(Error::invalid("Short name is required")
            .and_field("short_name", "Short name is required"));
    }
    let legal_name = rules::clean_field(raw.legal_name.as_deref(), Some(255))
        .unwrap_or_else(|| short_name.clone());
    let country = rules::clean_field(raw.country.as_deref(), Some(2)).map(|c| c.to_uppercase());
    let vat = rules::clean_field(raw.default_vat_category.as_deref(), Some(5))
        .map(|c| c.to_uppercase())
        .filter(|c| rules::VAT_CATEGORIES.contains(&c.as_str()));
    let tax_rate = parse_tax_rate_input(raw.default_tax_rate.as_ref())?;
    let pdf_template = match &raw.pdf_template {
        Some(value) => pdf_template_value(true, value.as_deref(), r)?,
        None => None,
    };
    Ok(EntityValues {
        short_name,
        legal_name,
        country,
        registration_number: rules::clean_field(raw.registration_number.as_deref(), Some(100)),
        vat_number: rules::clean_field(raw.vat_number.as_deref(), Some(100)),
        address: rules::clean_field(raw.address.as_deref(), None),
        email: rules::clean_field(raw.email.as_deref(), Some(200)),
        phone: rules::clean_field(raw.phone.as_deref(), Some(50)),
        website: rules::clean_field(raw.website.as_deref(), Some(200)),
        pdf_template,
        default_vat_category: vat,
        default_tax_rate: tax_rate,
        default_vat_exemption_code: rules::clean_field(
            raw.default_vat_exemption_code.as_deref(),
            Some(50),
        ),
        default_vat_exemption_reason: rules::clean_field(
            raw.default_vat_exemption_reason.as_deref(),
            None,
        ),
        default_terms: rules::clean_field(raw.default_terms.as_deref(), None),
    })
}

fn parse_tax_rate_input(value: Option<&serde_json::Value>) -> Result<Option<Dec4>> {
    let wrong = || Error::field("default_tax_rate", "Invalid tax rate format");
    let Some(value) = value else {
        return Ok(None);
    };
    match value {
        serde_json::Value::Null => Ok(None),
        serde_json::Value::String(text) => {
            if text.trim().is_empty() {
                return Ok(None);
            }
            rules::parse_tax_rate(text).map(Some).map_err(|_| wrong())
        }
        serde_json::Value::Number(number) => rules::parse_tax_rate(&number.to_string())
            .map(Some)
            .map_err(|_| wrong()),
        _ => Err(wrong()),
    }
}

/// The raw entity form as sent by the API (before cleaning).
#[derive(Debug, Clone, Default)]
pub struct EntityRawInput {
    pub short_name: Option<String>,
    pub legal_name: Option<String>,
    pub country: Option<String>,
    pub registration_number: Option<String>,
    pub vat_number: Option<String>,
    pub address: Option<String>,
    pub email: Option<String>,
    pub phone: Option<String>,
    pub website: Option<String>,
    /// `None`: not sent (kept on update); `Some(None)`: cleared; `Some(Some(v))`: set.
    pub pdf_template: Option<Option<String>>,
    pub default_vat_category: Option<String>,
    pub default_tax_rate: Option<serde_json::Value>,
    pub default_vat_exemption_code: Option<String>,
    pub default_vat_exemption_reason: Option<String>,
    pub default_terms: Option<String>,
}

fn insert_default_series(tx: &Tx, entity_id: i64, number_format: &str) -> Result<()> {
    let now = tx.now();
    tx.execute(
        "INSERT INTO billing_entity_number_series (billing_entity_id, client_id, client_entity_id,
             number_format, printed_format, reset_yearly, status, created_at, updated_at)
         VALUES (?1, NULL, NULL, ?2, ?3, 0, 'active', ?4, ?4)",
        params![entity_id, number_format, rules::DEFAULT_PRINTED_FORMAT, now],
    )?;
    let id = tx.last_insert_rowid();
    let saved = get_series(tx, entity_id, id)?;
    let label = crate::numbering::series_label(tx, &saved)?;
    tx.log(Change::created("billing_entity_number_series", id, &label).after(&saved))?;
    tx.event_for(
        "billing_entity_series.created",
        serde_json::json!({"id": id, "billing_entity_id": entity_id}),
        &admin_audience(),
    )?;
    Ok(())
}

/// Make a legal entity. `number_format` (old Add page field) becomes its default series.
pub fn create_entity(
    tx: &Tx,
    raw: &EntityRawInput,
    number_format: Option<&str>,
    logo_filename: Option<String>,
) -> Result<BillingEntity> {
    let values = clean_entity_values(tx, raw, None)?;
    let now = tx.now();
    let pdf_template = values.pdf_template.flatten();
    tx.execute(
        "INSERT INTO billing_entities (short_name, legal_name, country, registration_number, vat_number,
             address, email, phone, website, logo_filename, pdf_template, number_format, number_counter,
             default_vat_category, default_tax_rate, default_vat_exemption_code,
             default_vat_exemption_reason, default_terms, status, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, NULL, 0, ?12, ?13, ?14, ?15, ?16,
             'active', ?17, ?17)",
        params![
            values.short_name,
            values.legal_name,
            values.country,
            values.registration_number,
            values.vat_number,
            values.address,
            values.email,
            values.phone,
            values.website,
            logo_filename,
            pdf_template,
            values.default_vat_category,
            values.default_tax_rate,
            values.default_vat_exemption_code,
            values.default_vat_exemption_reason,
            values.default_terms,
            now
        ],
    )?;
    let id = tx.last_insert_rowid();
    if let Some(format) = rules::clean_field(number_format, Some(120)) {
        insert_default_series(tx, id, &format)?;
    }
    let entity = get_entity(tx, id)?;
    tx.log(Change::created("billing_entity", id, &entity.short_name).after(&entity))?;
    tx.event_for(
        "billing_entity.created",
        serde_json::json!({"id": id, "short_name": entity.short_name}),
        &admin_audience(),
    )?;
    Ok(entity)
}

/// Save the details and invoice defaults of a legal entity. `default_notes` is kept (the page has no field).
pub fn update_entity_values(
    tx: &Tx,
    entity: &BillingEntity,
    values: &EntityValues,
) -> Result<BillingEntity> {
    let now = tx.now();
    let pdf_template = match &values.pdf_template {
        Some(value) => value.clone(),
        None => entity.pdf_template.clone(),
    };
    tx.execute(
        "UPDATE billing_entities SET short_name = ?1, legal_name = ?2, country = ?3,
             registration_number = ?4, vat_number = ?5, address = ?6, email = ?7, phone = ?8,
             website = ?9, pdf_template = ?10, default_vat_category = ?11, default_tax_rate = ?12,
             default_vat_exemption_code = ?13, default_vat_exemption_reason = ?14,
             default_terms = ?15, updated_at = ?16
         WHERE id = ?17",
        params![
            values.short_name,
            values.legal_name,
            values.country,
            values.registration_number,
            values.vat_number,
            values.address,
            values.email,
            values.phone,
            values.website,
            pdf_template,
            values.default_vat_category,
            values.default_tax_rate,
            values.default_vat_exemption_code,
            values.default_vat_exemption_reason,
            values.default_terms,
            now,
            entity.id
        ],
    )?;
    get_entity(tx, entity.id)
}

pub fn set_entity_logo(
    tx: &Tx,
    entity: &BillingEntity,
    logo_filename: Option<&str>,
) -> Result<BillingEntity> {
    tx.execute(
        "UPDATE billing_entities SET logo_filename = ?1, updated_at = ?2 WHERE id = ?3",
        params![logo_filename, tx.now(), entity.id],
    )?;
    let new = get_entity(tx, entity.id)?;
    tx.log(
        Change::updated("billing_entity", entity.id, &new.short_name)
            .before(entity)
            .after(&new),
    )?;
    tx.event_for(
        "billing_entity.updated",
        serde_json::json!({"id": entity.id}),
        &admin_audience(),
    )?;
    Ok(new)
}

pub fn toggle_entity_archive(tx: &Tx, id: i64) -> Result<BillingEntity> {
    let old = get_entity(tx, id)?;
    let status = if old.status == "archived" {
        "active"
    } else {
        "archived"
    };
    tx.execute(
        "UPDATE billing_entities SET status = ?1, updated_at = ?2 WHERE id = ?3",
        params![status, tx.now(), id],
    )?;
    let new = get_entity(tx, id)?;
    let text = if status == "archived" {
        "Legal entity archived"
    } else {
        "Legal entity restored"
    };
    tx.log(
        Change::updated("billing_entity", id, &new.short_name)
            .describe(text)
            .before(&old)
            .after(&new),
    )?;
    tx.event_for(
        "billing_entity.updated",
        serde_json::json!({"id": id}),
        &admin_audience(),
    )?;
    Ok(new)
}

/// Delete an unused legal entity. Its accounts, series and counters go with it (cascade).
pub fn delete_entity(tx: &Tx, id: i64) -> Result<()> {
    let old = get_entity(tx, id)?;
    if entity_is_used(tx, id)? {
        return Err(in_use("Used on invoices, archive it instead"));
    }
    tx.execute("DELETE FROM billing_entities WHERE id = ?1", [id])?;
    tx.log(Change::deleted("billing_entity", id, &old.short_name).before(&old))?;
    tx.event_for(
        "billing_entity.deleted",
        serde_json::json!({"id": id}),
        &admin_audience(),
    )?;
    Ok(())
}

// --- payment accounts ------------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, TS)]
pub struct PaymentAccount {
    pub id: i64,
    pub billing_entity_id: i64,
    pub currency: String,
    pub iban: String,
    pub bank_name: Option<String>,
    pub status: String,
    pub details_text: Option<String>,
    pub created_at: Instant,
    pub updated_at: Instant,
}

impl PaymentAccount {
    pub fn is_active(&self) -> bool {
        self.status == "active"
    }

    pub fn iban_short(&self) -> String {
        let iban: String = self.iban.chars().filter(|c| !c.is_whitespace()).collect();
        if iban.chars().count() > 8 {
            let first: String = iban.chars().take(4).collect();
            let last: String = iban
                .chars()
                .rev()
                .take(4)
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .collect();
            format!("{first}…{last}")
        } else {
            iban
        }
    }

    pub fn label(&self) -> String {
        let parts: Vec<String> = [
            self.bank_name.clone().unwrap_or_default(),
            self.currency.clone(),
            self.iban_short(),
        ]
        .into_iter()
        .filter(|p| !p.is_empty())
        .collect();
        parts.join(" · ")
    }

    /// Payment details as printed on documents, with `{IBAN}` filled in.
    pub fn printed_text(&self) -> String {
        self.details_text
            .clone()
            .unwrap_or_default()
            .replace("{IBAN}", &self.iban)
    }
}

/// A payment account as the screens show it.
#[derive(Debug, Clone, Serialize, TS)]
pub struct AccountView {
    pub id: i64,
    pub billing_entity_id: i64,
    pub currency: String,
    pub iban: String,
    pub bank_name: Option<String>,
    pub status: String,
    pub details_text: Option<String>,
    pub created_at: Instant,
    pub updated_at: Instant,
    pub label: String,
    pub iban_short: String,
    pub printed_text: String,
    pub is_active: bool,
    pub is_used: bool,
}

impl AccountView {
    pub fn of(account: &PaymentAccount, is_used: bool) -> AccountView {
        AccountView {
            id: account.id,
            billing_entity_id: account.billing_entity_id,
            currency: account.currency.clone(),
            iban: account.iban.clone(),
            bank_name: account.bank_name.clone(),
            status: account.status.clone(),
            details_text: account.details_text.clone(),
            created_at: account.created_at,
            updated_at: account.updated_at,
            label: account.label(),
            iban_short: account.iban_short(),
            printed_text: account.printed_text(),
            is_active: account.is_active(),
            is_used,
        }
    }
}

const ACCOUNT_COLUMNS: &str = "id, billing_entity_id, currency, iban, bank_name, status, details_text, created_at, updated_at";

fn account_from_row(row: &Row) -> twb_core::rusqlite::Result<PaymentAccount> {
    Ok(PaymentAccount {
        id: row.get(0)?,
        billing_entity_id: row.get(1)?,
        currency: row.get(2)?,
        iban: row.get(3)?,
        bank_name: row.get(4)?,
        status: row.get(5)?,
        details_text: row.get(6)?,
        created_at: row.get(7)?,
        updated_at: row.get(8)?,
    })
}

pub fn list_accounts(r: &Reader, entity_id: i64) -> Result<Vec<PaymentAccount>> {
    let mut q = r.prepare(&format!(
        "SELECT {ACCOUNT_COLUMNS} FROM payment_accounts WHERE billing_entity_id = ?1 ORDER BY currency, id"
    ))?;
    let rows = q.query_map([entity_id], account_from_row)?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

pub fn find_account(r: &Reader, entity_id: i64, account_id: i64) -> Result<Option<PaymentAccount>> {
    Ok(r.query_row(
        &format!(
            "SELECT {ACCOUNT_COLUMNS} FROM payment_accounts WHERE id = ?1 AND billing_entity_id = ?2"
        ),
        params![account_id, entity_id],
        account_from_row,
    )
    .optional()?)
}

pub fn get_account(r: &Reader, entity_id: i64, account_id: i64) -> Result<PaymentAccount> {
    find_account(r, entity_id, account_id)?
        .ok_or_else(|| Error::not_found("Payment account not found"))
}

pub fn account_is_used(r: &Reader, account_id: i64) -> Result<bool> {
    Ok(r.query_row(
        "SELECT EXISTS (SELECT 1 FROM invoices WHERE payment_account_id = ?1)",
        [account_id],
        |x| x.get(0),
    )?)
}

pub fn account_views(r: &Reader, entity_id: i64) -> Result<Vec<AccountView>> {
    let mut out = Vec::new();
    for account in list_accounts(r, entity_id)? {
        let used = account_is_used(r, account.id)?;
        out.push(AccountView::of(&account, used));
    }
    Ok(out)
}

/// The raw account form.
#[derive(Debug, Clone, Default)]
pub struct AccountInput {
    pub currency: Option<String>,
    pub iban: Option<String>,
    pub bank_name: Option<String>,
    pub status: Option<String>,
    pub details_text: Option<String>,
}

fn save_account(
    tx: &Tx,
    entity: &BillingEntity,
    existing: Option<&PaymentAccount>,
    input: &AccountInput,
) -> Result<PaymentAccount> {
    let currency = rules::clean_field(input.currency.as_deref(), Some(3))
        .map(|c| c.to_uppercase())
        .unwrap_or_default();
    let iban = rules::clean_field(input.iban.as_deref(), Some(64))
        .map(|i| i.replace(' ', "").to_uppercase())
        .unwrap_or_default();
    if currency.chars().count() != 3 || iban.is_empty() {
        return Err(Error::invalid("Currency and IBAN are required"));
    }
    let duplicate: Option<i64> = tx
        .query_row(
            "SELECT id FROM payment_accounts WHERE iban = ?1 AND currency = ?2",
            params![iban, currency],
            |x| x.get(0),
        )
        .optional()?;
    if let Some(dup) = duplicate
        && existing.is_none_or(|a| a.id != dup)
    {
        return Err(Error::invalid(
            "An account with this IBAN and currency already exists",
        ));
    }
    let bank_name = rules::clean_field(input.bank_name.as_deref(), Some(120));
    let status = rules::status_or_active(input.status.as_deref());
    let details_text = input
        .details_text
        .as_deref()
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .map(str::to_owned);
    let now = tx.now();
    match existing {
        None => {
            tx.execute(
                "INSERT INTO payment_accounts (billing_entity_id, currency, iban, bank_name, status,
                     details_text, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7)",
                params![entity.id, currency, iban, bank_name, status, details_text, now],
            )?;
            let id = tx.last_insert_rowid();
            let account = get_account(tx, entity.id, id)?;
            tx.log(Change::created("payment_account", id, account.label()).after(&account))?;
            tx.event_for(
                "payment_account.created",
                serde_json::json!({"id": id, "billing_entity_id": entity.id}),
                &admin_audience(),
            )?;
            Ok(account)
        }
        Some(old) => {
            tx.execute(
                "UPDATE payment_accounts SET currency = ?1, iban = ?2, bank_name = ?3, status = ?4,
                     details_text = ?5, updated_at = ?6 WHERE id = ?7",
                params![currency, iban, bank_name, status, details_text, now, old.id],
            )?;
            let account = get_account(tx, entity.id, old.id)?;
            tx.log(
                Change::updated("payment_account", old.id, account.label())
                    .before(old)
                    .after(&account),
            )?;
            tx.event_for(
                "payment_account.updated",
                serde_json::json!({"id": old.id, "billing_entity_id": entity.id}),
                &admin_audience(),
            )?;
            Ok(account)
        }
    }
}

pub fn create_account(tx: &Tx, entity_id: i64, input: &AccountInput) -> Result<PaymentAccount> {
    let entity = get_entity(tx, entity_id)?;
    save_account(tx, &entity, None, input)
}

pub fn update_account(
    tx: &Tx,
    entity_id: i64,
    account_id: i64,
    input: &AccountInput,
) -> Result<PaymentAccount> {
    let entity = get_entity(tx, entity_id)?;
    let old = get_account(tx, entity_id, account_id)?;
    save_account(tx, &entity, Some(&old), input)
}

pub fn toggle_account_archive(tx: &Tx, entity_id: i64, account_id: i64) -> Result<PaymentAccount> {
    let entity = get_entity(tx, entity_id)?;
    let old = get_account(tx, entity_id, account_id)?;
    let status = if old.status == "archived" {
        "active"
    } else {
        "archived"
    };
    tx.execute(
        "UPDATE payment_accounts SET status = ?1, updated_at = ?2 WHERE id = ?3",
        params![status, tx.now(), account_id],
    )?;
    let new = get_account(tx, entity.id, account_id)?;
    let text = if status == "archived" {
        "Payment account archived"
    } else {
        "Payment account restored"
    };
    tx.log(
        Change::updated("payment_account", account_id, new.label())
            .describe(text)
            .before(&old)
            .after(&new),
    )?;
    tx.event_for(
        "payment_account.updated",
        serde_json::json!({"id": account_id, "billing_entity_id": entity.id}),
        &admin_audience(),
    )?;
    Ok(new)
}

pub fn delete_account(tx: &Tx, entity_id: i64, account_id: i64) -> Result<()> {
    let _entity = get_entity(tx, entity_id)?;
    let old = get_account(tx, entity_id, account_id)?;
    if account_is_used(tx, account_id)? {
        return Err(in_use("Used on an invoice, archive it instead"));
    }
    tx.execute("DELETE FROM payment_accounts WHERE id = ?1", [account_id])?;
    tx.log(Change::deleted("payment_account", account_id, old.label()).before(&old))?;
    tx.event_for(
        "payment_account.deleted",
        serde_json::json!({"id": account_id, "billing_entity_id": entity_id}),
        &admin_audience(),
    )?;
    Ok(())
}

// --- number series ---------------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, TS)]
pub struct Series {
    pub id: i64,
    pub billing_entity_id: i64,
    pub client_id: Option<i64>,
    pub client_entity_id: Option<i64>,
    pub number_format: String,
    pub printed_format: String,
    pub reset_yearly: bool,
    pub status: String,
    pub created_at: Instant,
    pub updated_at: Instant,
}

impl Series {
    pub fn is_active(&self) -> bool {
        self.status == "active"
    }

    pub fn is_default(&self) -> bool {
        self.client_id.is_none()
    }

    /// The counter row a number issued on `issue_date` uses: its year, or 0 without a yearly restart.
    pub fn counter_year(&self, issue_date: Option<Date>) -> i32 {
        if self.reset_yearly {
            issue_date.map(Date::year).unwrap_or(0)
        } else {
            0
        }
    }
}

const SERIES_COLUMNS: &str =
    "id, billing_entity_id, client_id, client_entity_id, number_format, printed_format,
    reset_yearly, status, created_at, updated_at";

fn series_from_row(row: &Row) -> twb_core::rusqlite::Result<Series> {
    Ok(Series {
        id: row.get(0)?,
        billing_entity_id: row.get(1)?,
        client_id: row.get(2)?,
        client_entity_id: row.get(3)?,
        number_format: row.get(4)?,
        printed_format: row.get(5)?,
        reset_yearly: row.get(6)?,
        status: row.get(7)?,
        created_at: row.get(8)?,
        updated_at: row.get(9)?,
    })
}

pub fn list_series(r: &Reader, entity_id: i64) -> Result<Vec<Series>> {
    let mut q = r.prepare(&format!(
        "SELECT {SERIES_COLUMNS} FROM billing_entity_number_series
         WHERE billing_entity_id = ?1 ORDER BY status ASC, id ASC"
    ))?;
    let rows = q.query_map([entity_id], series_from_row)?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

pub fn find_series(r: &Reader, entity_id: i64, series_id: i64) -> Result<Option<Series>> {
    Ok(r.query_row(
        &format!(
            "SELECT {SERIES_COLUMNS} FROM billing_entity_number_series
             WHERE id = ?1 AND billing_entity_id = ?2"
        ),
        params![series_id, entity_id],
        series_from_row,
    )
    .optional()?)
}

pub fn get_series(r: &Reader, entity_id: i64, series_id: i64) -> Result<Series> {
    find_series(r, entity_id, series_id)?.ok_or_else(|| Error::not_found("Series not found"))
}

pub fn find_series_by_id(r: &Reader, series_id: i64) -> Result<Option<Series>> {
    Ok(r.query_row(
        &format!("SELECT {SERIES_COLUMNS} FROM billing_entity_number_series WHERE id = ?1"),
        [series_id],
        series_from_row,
    )
    .optional()?)
}

/// The last `{SEQ}` the series gave in `year` (0 without a yearly restart); 0 when none.
pub fn last_seq(r: &Reader, series_id: i64, year: i32) -> Result<i64> {
    Ok(r.query_row(
        "SELECT last_seq FROM billing_entity_number_counters WHERE series_id = ?1 AND year = ?2",
        params![series_id, year],
        |x| x.get(0),
    )
    .optional()?
    .unwrap_or(0))
}

/// INSERT ... ON CONFLICT DO NOTHING; true when this call made the row (old `_insert_counter`).
pub fn insert_counter(tx: &Tx, series_id: i64, year: i32, value: i64) -> Result<bool> {
    let changed = tx.execute(
        "INSERT INTO billing_entity_number_counters (series_id, year, last_seq) VALUES (?1, ?2, ?3)
         ON CONFLICT(series_id, year) DO NOTHING",
        params![series_id, year, value],
    )?;
    Ok(changed == 1)
}

/// Move the counter up to `seq` (never down) (old `_raise_counter`).
pub fn raise_counter(tx: &Tx, series_id: i64, year: i32, seq: i64) -> Result<()> {
    if insert_counter(tx, series_id, year, seq)? {
        return Ok(());
    }
    tx.execute(
        "UPDATE billing_entity_number_counters SET last_seq = ?1
         WHERE series_id = ?2 AND year = ?3 AND last_seq < ?1",
        params![seq, series_id, year],
    )?;
    Ok(())
}

/// Move the series' counter for `year` up to `seq`: max(last_seq, seq) (old `claim_seq`).
pub fn claim_seq(tx: &Tx, series_id: i64, year: i32, seq: Option<i64>) -> Result<()> {
    match seq {
        Some(seq) => raise_counter(tx, series_id, year, seq),
        None => Ok(()),
    }
}

/// Set the counter as typed on the series form (Next {SEQ} minus one) (old `set_last_seq`).
pub fn set_last_seq(tx: &Tx, series_id: i64, year: i32, value: i64) -> Result<()> {
    tx.execute(
        "INSERT INTO billing_entity_number_counters (series_id, year, last_seq) VALUES (?1, ?2, ?3)
         ON CONFLICT(series_id, year) DO UPDATE SET last_seq = excluded.last_seq",
        params![series_id, year, value],
    )?;
    Ok(())
}

/// Store Next {SEQ} as typed: the counter of each year becomes Next minus one.
pub fn save_next_seqs(
    tx: &Tx,
    series_id: i64,
    next_seqs: &std::collections::BTreeMap<i32, i64>,
) -> Result<()> {
    for (year, value) in next_seqs {
        if *value >= 1 {
            set_last_seq(tx, series_id, *year, value - 1)?;
        }
    }
    Ok(())
}

/// True when the entity numbers by series (it has any series, active or archived).
pub fn entity_has_series(r: &Reader, entity_id: i64) -> Result<bool> {
    Ok(r.query_row(
        "SELECT EXISTS (SELECT 1 FROM billing_entity_number_series WHERE billing_entity_id = ?1)",
        [entity_id],
        |x| x.get(0),
    )?)
}

/// The active series an invoice from `entity_id` to this client takes, or None.
pub fn resolve_series(
    r: &Reader,
    entity_id: Option<i64>,
    client_id: Option<i64>,
    client_entity_id: Option<i64>,
) -> Result<Option<Series>> {
    let Some(entity_id) = entity_id else {
        return Ok(None);
    };
    let find = |sql: &str, args: &[&dyn twb_core::rusqlite::ToSql]| -> Result<Option<Series>> {
        Ok(r.query_row(sql, args, series_from_row).optional()?)
    };
    let base = format!(
        "SELECT {SERIES_COLUMNS} FROM billing_entity_number_series
         WHERE billing_entity_id = ?1 AND status = 'active'"
    );
    if let (Some(client_id), Some(client_entity_id)) = (client_id, client_entity_id) {
        let sql =
            format!("{base} AND client_id = ?2 AND client_entity_id = ?3 ORDER BY id LIMIT 1");
        if let Some(found) = find(&sql, &[&entity_id, &client_id, &client_entity_id])? {
            return Ok(Some(found));
        }
    }
    if let Some(client_id) = client_id {
        let sql =
            format!("{base} AND client_id = ?2 AND client_entity_id IS NULL ORDER BY id LIMIT 1");
        if let Some(found) = find(&sql, &[&entity_id, &client_id])? {
            return Ok(Some(found));
        }
    }
    let sql = format!("{base} AND client_id IS NULL ORDER BY id LIMIT 1");
    find(&sql, &[&entity_id])
}

/// Another active series for the same entity, client and Bill to (only one may be active).
pub fn active_clash(
    r: &Reader,
    entity_id: i64,
    client_id: Option<i64>,
    client_entity_id: Option<i64>,
    status: &str,
    exclude_id: Option<i64>,
) -> Result<Option<Series>> {
    if status != "active" {
        return Ok(None);
    }
    let mut q = r.prepare(&format!(
        "SELECT {SERIES_COLUMNS} FROM billing_entity_number_series
         WHERE billing_entity_id = ?1 AND status = 'active'
           AND client_id IS ?2 AND client_entity_id IS ?3
           AND (?4 IS NULL OR id <> ?4) ORDER BY id LIMIT 1"
    ))?;
    Ok(q.query_row(
        params![entity_id, client_id, client_entity_id, exclude_id],
        series_from_row,
    )
    .optional()?)
}

/// Check and save a series (new or edited). Returns warnings.
#[allow(clippy::too_many_arguments)]
pub fn save_series(
    tx: &Tx,
    entity_id: i64,
    existing: Option<&Series>,
    client_id: i64,
    client_entity_id: Option<i64>,
    number_format: &str,
    printed_format: &str,
    status: &str,
    next_seq_0: Option<i64>,
) -> Result<crate::numbering::CheckOutcome> {
    let entity = get_entity(tx, entity_id)?;
    let client_exists: Option<i64> = tx
        .query_row(
            "SELECT id FROM clients WHERE id = ?1",
            [client_id],
            |x| x.get(0),
        )
        .optional()?;
    if client_exists.is_none() {
        return Ok(crate::numbering::CheckOutcome {
            errors: vec![crate::numbering::CheckItem {
                field: "client_id".to_owned(),
                message: "This client does not exist.".to_owned(),
                use_number: None,
            }],
            warnings: Vec::new(),
            saved: None,
        });
    }
    let now = tx.now();
    let target = Series {
        id: existing.map(|s| s.id).unwrap_or(0),
        billing_entity_id: entity_id,
        client_id: Some(client_id),
        client_entity_id,
        number_format: existing
            .map(|s| s.number_format.clone())
            .unwrap_or_default(),
        printed_format: existing
            .map(|s| s.printed_format.clone())
            .unwrap_or_default(),
        reset_yearly: existing.map(|s| s.reset_yearly).unwrap_or(false),
        status: status.to_owned(),
        created_at: existing.map(|s| s.created_at).unwrap_or(now),
        updated_at: now,
    };
    let mut check = crate::numbering::check_series(
        tx,
        &target,
        number_format,
        printed_format,
        false,
        &[(0, next_seq_0)],
    )?;
    if active_clash(
        tx,
        entity_id,
        Some(client_id),
        client_entity_id,
        status,
        existing.map(|s| s.id),
    )?
    .is_some()
    {
        let message = if existing.is_some_and(|s| s.status == "archived") {
            "Archive the active series first"
        } else {
            "This client already has a series for this Bill to: edit that one"
        };
        check.errors.push(crate::numbering::CheckItem {
            field: "client_entity_id".to_owned(),
            message: message.to_owned(),
            use_number: None,
        });
    }
    if !check.errors.is_empty() {
        return Ok(check);
    }
    let id = match existing {
        None => {
            let inserted = tx.execute(
                "INSERT INTO billing_entity_number_series (billing_entity_id, client_id, client_entity_id,
                     number_format, printed_format, reset_yearly, status, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, 0, ?6, ?7, ?7)",
                params![entity_id, client_id, client_entity_id, number_format, printed_format, status, now],
            );
            if let Err(e) = inserted {
                let text = e.to_string();
                if text.contains("UNIQUE") || text.contains("constraint") {
                    check.errors.push(crate::numbering::CheckItem {
                        field: "client_entity_id".to_owned(),
                        message: "This client already has a series for this Bill to: edit that one"
                            .to_owned(),
                        use_number: None,
                    });
                    check.warnings.clear();
                    return Ok(check);
                }
                return Err(e.into());
            }
            tx.last_insert_rowid()
        }
        Some(old) => {
            let updated = tx.execute(
                "UPDATE billing_entity_number_series SET client_id = ?1, client_entity_id = ?2,
                     number_format = ?3, printed_format = ?4, reset_yearly = 0, status = ?5,
                     updated_at = ?6 WHERE id = ?7",
                params![
                    client_id,
                    client_entity_id,
                    number_format,
                    printed_format,
                    status,
                    now,
                    old.id
                ],
            );
            if let Err(e) = updated {
                let text = e.to_string();
                if text.contains("UNIQUE") || text.contains("constraint") {
                    check.errors.push(crate::numbering::CheckItem {
                        field: "client_entity_id".to_owned(),
                        message: "This client already has a series for this Bill to: edit that one"
                            .to_owned(),
                        use_number: None,
                    });
                    check.warnings.clear();
                    return Ok(check);
                }
                return Err(e.into());
            }
            old.id
        }
    };
    let mut next = std::collections::BTreeMap::new();
    if let Some(value) = next_seq_0 {
        next.insert(0, value);
    }
    save_next_seqs(tx, id, &next)?;
    let saved = get_series(tx, entity_id, id)?;
    let label = crate::numbering::series_label(tx, &saved)?;
    match existing {
        None => {
            tx.log(Change::created("billing_entity_number_series", id, &label).after(&saved))?;
            tx.event_for(
                "billing_entity_series.created",
                serde_json::json!({"id": id, "billing_entity_id": entity_id}),
                &admin_audience(),
            )?;
        }
        Some(old) => {
            tx.log(
                Change::updated("billing_entity_number_series", id, &label)
                    .before(old)
                    .after(&saved),
            )?;
            tx.event_for(
                "billing_entity_series.updated",
                serde_json::json!({"id": id, "billing_entity_id": entity_id}),
                &admin_audience(),
            )?;
        }
    }
    let _ = entity;
    check.saved = Some(saved);
    Ok(check)
}

pub fn toggle_series_archive(tx: &Tx, entity_id: i64, series_id: i64) -> Result<Series> {
    let old = get_series(tx, entity_id, series_id)?;
    let status = if old.status == "archived" {
        "active"
    } else {
        "archived"
    };
    if status == "active"
        && active_clash(
            tx,
            entity_id,
            old.client_id,
            old.client_entity_id,
            status,
            Some(series_id),
        )?
        .is_some()
    {
        return Err(Error::conflict("Archive the active series first"));
    }
    tx.execute(
        "UPDATE billing_entity_number_series SET status = ?1, updated_at = ?2 WHERE id = ?3",
        params![status, tx.now(), series_id],
    )?;
    let new = get_series(tx, entity_id, series_id)?;
    let label = crate::numbering::series_label(tx, &new)?;
    let text = if status == "archived" {
        "Series archived"
    } else {
        "Series restored"
    };
    tx.log(
        Change::updated("billing_entity_number_series", series_id, &label)
            .describe(text)
            .before(&old)
            .after(&new),
    )?;
    tx.event_for(
        "billing_entity_series.updated",
        serde_json::json!({"id": series_id, "billing_entity_id": entity_id}),
        &admin_audience(),
    )?;
    Ok(new)
}

// --- client entities -------------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, TS)]
pub struct ClientEntity {
    pub id: i64,
    pub client_id: i64,
    pub legal_name: String,
    pub registration_number: Option<String>,
    pub vat_number: Option<String>,
    pub country: Option<String>,
    pub address: Option<String>,
    pub email: Option<String>,
    pub status: String,
    pub created_at: Instant,
    pub updated_at: Instant,
}

impl ClientEntity {
    pub fn is_active(&self) -> bool {
        self.status == "active"
    }

    pub fn label(&self) -> String {
        match &self.country {
            Some(country) if !country.is_empty() => format!("{} · {country}", self.legal_name),
            _ => self.legal_name.clone(),
        }
    }

    /// The "Bill to" details, copied into the invoice.
    pub fn buyer_snapshot(&self) -> BuyerSnapshot {
        BuyerSnapshot {
            client_entity_id: self.id,
            legal_name: self.legal_name.clone(),
            registration_number: self.registration_number.clone().unwrap_or_default(),
            vat_number: self.vat_number.clone().unwrap_or_default(),
            country: self.country.clone().unwrap_or_default(),
            address: self.address.clone().unwrap_or_default(),
            email: self.email.clone().unwrap_or_default(),
        }
    }
}

/// The "Bill to" details copied into an invoice.
#[derive(Debug, Clone, Serialize, Deserialize, TS, Default)]
pub struct BuyerSnapshot {
    pub client_entity_id: i64,
    pub legal_name: String,
    pub registration_number: String,
    pub vat_number: String,
    pub country: String,
    pub address: String,
    pub email: String,
}

/// A client legal entity as the screens show it.
#[derive(Debug, Clone, Serialize, TS)]
pub struct ClientEntityView {
    pub id: i64,
    pub client_id: i64,
    pub legal_name: String,
    pub registration_number: Option<String>,
    pub vat_number: Option<String>,
    pub country: Option<String>,
    pub address: Option<String>,
    pub email: Option<String>,
    pub status: String,
    pub created_at: Instant,
    pub updated_at: Instant,
    pub label: String,
    pub is_active: bool,
    pub is_used: bool,
}

impl ClientEntityView {
    pub fn of(entity: &ClientEntity, is_used: bool) -> ClientEntityView {
        ClientEntityView {
            id: entity.id,
            client_id: entity.client_id,
            legal_name: entity.legal_name.clone(),
            registration_number: entity.registration_number.clone(),
            vat_number: entity.vat_number.clone(),
            country: entity.country.clone(),
            address: entity.address.clone(),
            email: entity.email.clone(),
            status: entity.status.clone(),
            created_at: entity.created_at,
            updated_at: entity.updated_at,
            label: entity.label(),
            is_active: entity.is_active(),
            is_used,
        }
    }
}

const CLIENT_ENTITY_COLUMNS: &str = "id, client_id, legal_name, registration_number, vat_number, country, address, email, status, created_at, updated_at";

fn client_entity_from_row(row: &Row) -> twb_core::rusqlite::Result<ClientEntity> {
    Ok(ClientEntity {
        id: row.get(0)?,
        client_id: row.get(1)?,
        legal_name: row.get(2)?,
        registration_number: row.get(3)?,
        vat_number: row.get(4)?,
        country: row.get(5)?,
        address: row.get(6)?,
        email: row.get(7)?,
        status: row.get(8)?,
        created_at: row.get(9)?,
        updated_at: row.get(10)?,
    })
}

/// A client of the clients table, for the client-entity screens.
#[derive(Debug, Clone, Serialize, TS)]
pub struct ClientRecord {
    pub id: i64,
    pub name: String,
    pub email: Option<String>,
    pub address: Option<String>,
    #[serde(skip)]
    pub created_by: Option<i64>,
}

pub fn get_client(r: &Reader, id: i64) -> Result<Option<ClientRecord>> {
    Ok(r.query_row(
        "SELECT id, name, email, address, created_by FROM clients WHERE id = ?1",
        [id],
        |row| {
            Ok(ClientRecord {
                id: row.get(0)?,
                name: row.get(1)?,
                email: row.get(2)?,
                address: row.get(3)?,
                created_by: row.get(4)?,
            })
        },
    )
    .optional()?)
}

/// Whether this person may edit this client (old `user_can_edit_client`).
pub fn can_edit_client(user: &User, client: &ClientRecord) -> bool {
    if user.is_admin {
        return true;
    }
    if user.can_any(&["edit_all_clients", "edit_clients"]) {
        return true;
    }
    user.can("edit_own_clients") && client.created_by == Some(user.id)
}

/// The client if this person may see it; 404 when it is not there or the scope hides it.
pub fn client_for_view(r: &Reader, user: &User, client_id: i64) -> Result<ClientRecord> {
    let client = get_client(r, client_id)?.ok_or_else(|| Error::not_found("Client not found"))?;
    let scope = user.scope(r)?;
    if !scope.allows_client(client_id) {
        return Err(Error::not_found("Client not found"));
    }
    Ok(client)
}

/// The client if this person may see and edit it (old `_client_for_edit`).
pub fn client_for_edit(r: &Reader, user: &User, client_id: i64) -> Result<ClientRecord> {
    let client = client_for_view(r, user, client_id)?;
    if !can_edit_client(user, &client) {
        return Err(Error::forbidden());
    }
    Ok(client)
}

pub fn list_client_entities(r: &Reader, client_id: i64) -> Result<Vec<ClientEntity>> {
    let mut q = r.prepare(&format!(
        "SELECT {CLIENT_ENTITY_COLUMNS} FROM client_entities WHERE client_id = ?1
         ORDER BY status, legal_name, id"
    ))?;
    let rows = q.query_map([client_id], client_entity_from_row)?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

pub fn find_client_entity(
    r: &Reader,
    client_id: i64,
    entity_id: i64,
) -> Result<Option<ClientEntity>> {
    Ok(r.query_row(
        &format!(
            "SELECT {CLIENT_ENTITY_COLUMNS} FROM client_entities WHERE id = ?1 AND client_id = ?2"
        ),
        params![entity_id, client_id],
        client_entity_from_row,
    )
    .optional()?)
}

pub fn get_client_entity(r: &Reader, client_id: i64, entity_id: i64) -> Result<ClientEntity> {
    find_client_entity(r, client_id, entity_id)?
        .ok_or_else(|| Error::not_found("Legal entity not found"))
}

pub fn client_entity_is_used(r: &Reader, entity_id: i64) -> Result<bool> {
    Ok(r.query_row(
        "SELECT EXISTS (SELECT 1 FROM invoices WHERE client_entity_id = ?1)",
        [entity_id],
        |x| x.get(0),
    )?)
}

pub fn client_entity_views(r: &Reader, client_id: i64) -> Result<Vec<ClientEntityView>> {
    let mut out = Vec::new();
    for entity in list_client_entities(r, client_id)? {
        let used = client_entity_is_used(r, entity.id)?;
        out.push(ClientEntityView::of(&entity, used));
    }
    Ok(out)
}

/// The raw client legal entity form.
#[derive(Debug, Clone, Default)]
pub struct ClientEntityInput {
    pub legal_name: Option<String>,
    pub registration_number: Option<String>,
    pub vat_number: Option<String>,
    pub country: Option<String>,
    pub address: Option<String>,
    pub email: Option<String>,
    pub status: Option<String>,
}

pub fn create_client_entity(
    tx: &Tx,
    client_id: i64,
    input: &ClientEntityInput,
) -> Result<ClientEntity> {
    let legal_name = rules::clean_field(input.legal_name.as_deref(), Some(255)).unwrap_or_default();
    if legal_name.is_empty() {
        return Err(Error::invalid("Legal name is required")
            .and_field("legal_name", "Legal name is required"));
    }
    let now = tx.now();
    let country = rules::clean_field(input.country.as_deref(), Some(2)).map(|c| c.to_uppercase());
    tx.execute(
        "INSERT INTO client_entities (client_id, legal_name, registration_number, vat_number, country,
             address, email, status, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?9)",
        params![
            client_id,
            legal_name,
            rules::clean_field(input.registration_number.as_deref(), Some(100)),
            rules::clean_field(input.vat_number.as_deref(), Some(100)),
            country,
            rules::clean_field(input.address.as_deref(), None),
            rules::clean_field(input.email.as_deref(), Some(200)),
            rules::status_or_active(input.status.as_deref()),
            now
        ],
    )?;
    let id = tx.last_insert_rowid();
    let entity = get_client_entity(tx, client_id, id)?;
    tx.log(Change::created("client_entity", id, &entity.legal_name).after(&entity))?;
    tx.event_for(
        "client_entity.created",
        serde_json::json!({"id": id, "client_id": client_id}),
        &Audience::new().client(client_id),
    )?;
    Ok(entity)
}

pub fn update_client_entity(
    tx: &Tx,
    client_id: i64,
    entity_id: i64,
    input: &ClientEntityInput,
) -> Result<ClientEntity> {
    let old = get_client_entity(tx, client_id, entity_id)?;
    let legal_name = rules::clean_field(input.legal_name.as_deref(), Some(255))
        .unwrap_or_else(|| old.legal_name.clone());
    let country = rules::clean_field(input.country.as_deref(), Some(2)).map(|c| c.to_uppercase());
    tx.execute(
        "UPDATE client_entities SET legal_name = ?1, registration_number = ?2, vat_number = ?3,
             country = ?4, address = ?5, email = ?6, status = ?7, updated_at = ?8
         WHERE id = ?9 AND client_id = ?10",
        params![
            legal_name,
            rules::clean_field(input.registration_number.as_deref(), Some(100)),
            rules::clean_field(input.vat_number.as_deref(), Some(100)),
            country,
            rules::clean_field(input.address.as_deref(), None),
            rules::clean_field(input.email.as_deref(), Some(200)),
            rules::status_or_active(input.status.as_deref()),
            tx.now(),
            entity_id,
            client_id
        ],
    )?;
    let new = get_client_entity(tx, client_id, entity_id)?;
    tx.log(
        Change::updated("client_entity", entity_id, &new.legal_name)
            .before(&old)
            .after(&new),
    )?;
    tx.event_for(
        "client_entity.updated",
        serde_json::json!({"id": entity_id, "client_id": client_id}),
        &Audience::new().client(client_id),
    )?;
    Ok(new)
}

pub fn toggle_client_entity_archive(
    tx: &Tx,
    client_id: i64,
    entity_id: i64,
) -> Result<ClientEntity> {
    let old = get_client_entity(tx, client_id, entity_id)?;
    let status = if old.status == "archived" {
        "active"
    } else {
        "archived"
    };
    tx.execute(
        "UPDATE client_entities SET status = ?1, updated_at = ?2 WHERE id = ?3 AND client_id = ?4",
        params![status, tx.now(), entity_id, client_id],
    )?;
    let new = get_client_entity(tx, client_id, entity_id)?;
    let text = if status == "archived" {
        "Legal entity archived"
    } else {
        "Legal entity restored"
    };
    tx.log(
        Change::updated("client_entity", entity_id, &new.legal_name)
            .describe(text)
            .before(&old)
            .after(&new),
    )?;
    tx.event_for(
        "client_entity.updated",
        serde_json::json!({"id": entity_id, "client_id": client_id}),
        &Audience::new().client(client_id),
    )?;
    Ok(new)
}

pub fn delete_client_entity(tx: &Tx, client_id: i64, entity_id: i64) -> Result<()> {
    let old = get_client_entity(tx, client_id, entity_id)?;
    if client_entity_is_used(tx, entity_id)? {
        return Err(in_use("Used on invoices, archive it instead"));
    }
    tx.execute(
        "DELETE FROM client_entities WHERE id = ?1 AND client_id = ?2",
        params![entity_id, client_id],
    )?;
    tx.log(Change::deleted("client_entity", entity_id, &old.legal_name).before(&old))?;
    tx.event_for(
        "client_entity.deleted",
        serde_json::json!({"id": entity_id, "client_id": client_id}),
        &Audience::new().client(client_id),
    )?;
    Ok(())
}

// --- invoice templates (read only; the design area owns them) ---------------------------------------

/// (ref, label) for the template select: user HTML templates, then the Visual layout.
pub fn template_choices(r: &Reader) -> Result<Vec<(String, String)>> {
    let mut out = Vec::new();
    let mut q = r.prepare(
        "SELECT id, name FROM invoice_html_templates WHERE deleted_at IS NULL ORDER BY name",
    )?;
    let rows = q.query_map([], |row| {
        Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
    })?;
    for row in rows {
        let (id, name) = row?;
        out.push((format!("html:{id}"), name));
    }
    for name in twb_pdf::builtin_names() {
        out.push((format!("builtin:{name}"), format!("{name} (built-in)")));
    }
    out.push(("visual".to_owned(), "Visual layout".to_owned()));
    Ok(out)
}

/// The template set in Settings for invoices whose legal entity has none.
pub fn default_template_ref(r: &Reader) -> Result<String> {
    let value: Option<String> = r
        .query_row(
            "SELECT invoice_pdf_template FROM settings ORDER BY id LIMIT 1",
            [],
            |row| row.get(0),
        )
        .optional()?;
    Ok(value
        .filter(|v| !v.trim().is_empty())
        .unwrap_or_else(|| "visual".to_owned()))
}

/// The label of a template reference, or None when the reference does not exist.
pub fn template_label(r: &Reader, reference: &str) -> Result<Option<String>> {
    if reference == "visual" {
        return Ok(Some("Visual layout".to_owned()));
    }
    if let Some(rest) = reference.strip_prefix("html:") {
        let id: i64 = match rest.parse() {
            Ok(id) => id,
            Err(_) => return Ok(None),
        };
        let name: Option<String> = r
            .query_row(
                "SELECT name FROM invoice_html_templates WHERE id = ?1 AND deleted_at IS NULL",
                [id],
                |row| row.get(0),
            )
            .optional()?;
        return Ok(name);
    }
    if let Some(name) = reference.strip_prefix("builtin:")
        && twb_pdf::builtin_html(name).is_some()
    {
        return Ok(Some(format!("{name} (built-in)")));
    }
    Ok(None)
}

pub fn template_ref_exists(r: &Reader, reference: &str) -> Result<bool> {
    Ok(template_label(r, reference)?.is_some())
}

/// The choices the entity form offers, with the default from Settings.
#[derive(Debug, Clone, Serialize, TS)]
pub struct TemplateChoice {
    #[serde(rename = "ref")]
    pub reference: String,
    pub label: String,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct TemplateOptions {
    pub default_ref: String,
    pub default_label: String,
    pub choices: Vec<TemplateChoice>,
}

pub fn template_options(r: &Reader) -> Result<TemplateOptions> {
    let default_ref = default_template_ref(r)?;
    let default_label =
        template_label(r, &default_ref)?.unwrap_or_else(|| "Visual layout".to_owned());
    let choices = template_choices(r)?
        .into_iter()
        .map(|(reference, label)| TemplateChoice { reference, label })
        .collect();
    Ok(TemplateOptions {
        default_ref,
        default_label,
        choices,
    })
}
