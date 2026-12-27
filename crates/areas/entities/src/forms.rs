//! What the invoice forms need from this area: From / Pay to, Bill to, the seller view for PDFs,
//! and the helper functions the old program kept in `app/utils/billing_entities.py` and
//! `app/utils/client_entities.py`.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use twb_core::rusqlite::OptionalExtension;
use twb_core::{Date, Dec4, Reader, Result};

use crate::store::{
    self, BillingEntity, BuyerSnapshot, ClientEntity, PaymentAccount, SellerSnapshot, Series,
};

// --- invoice references ----------------------------------------------------------------------------

/// What the form shows about an invoice (number, client name, issue date).
#[derive(Debug, Clone, Serialize, Deserialize, TS, PartialEq, Eq)]
pub struct InvoiceRef {
    pub number: String,
    pub client: String,
    pub date: String,
}

/// `invoice_ref` plus the printed number and id, for hints that name an invoice.
#[derive(Debug, Clone, Serialize, Deserialize, TS, PartialEq, Eq)]
pub struct PrintedRef {
    pub number: String,
    pub client: String,
    pub date: String,
    pub id: i64,
    pub printed: String,
}

pub fn invoice_ref(number: &str, client: &str, issue_date: Option<Date>) -> InvoiceRef {
    InvoiceRef {
        number: number.to_owned(),
        client: client.to_owned(),
        date: issue_date.map(|d| d.to_string()).unwrap_or_default(),
    }
}

pub fn printed_ref_of(
    id: i64,
    number: &str,
    client: &str,
    issue_date: Option<Date>,
    printed: Option<&str>,
) -> PrintedRef {
    PrintedRef {
        number: number.to_owned(),
        client: client.to_owned(),
        date: issue_date.map(|d| d.to_string()).unwrap_or_default(),
        id,
        printed: printed.unwrap_or_default().to_owned(),
    }
}

/// {billing_entity_id: number, client and issue date of its latest invoice}.
pub fn latest_invoice_by_entity(r: &Reader) -> Result<BTreeMap<i64, InvoiceRef>> {
    let mut q = r.prepare(
        "SELECT billing_entity_id, invoice_number, client_name, issue_date FROM invoices
         WHERE billing_entity_id IS NOT NULL ORDER BY issue_date ASC, id ASC",
    )?;
    let rows = q.query_map([], |row| {
        Ok((
            row.get::<_, i64>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, Option<String>>(2)?,
            row.get::<_, Option<Date>>(3)?,
        ))
    })?;
    let mut out = BTreeMap::new();
    for row in rows {
        let (entity_id, number, client, issue_date) = row?;
        out.insert(
            entity_id,
            invoice_ref(&number, client.as_deref().unwrap_or(""), issue_date),
        );
    }
    Ok(out)
}

/// The latest invoice of each entity, limited to the clients named (the visible ones of the form).
pub fn latest_invoice_by_entity_for(
    r: &Reader,
    client_ids: &[i64],
) -> Result<BTreeMap<i64, InvoiceRef>> {
    if client_ids.is_empty() {
        return Ok(BTreeMap::new());
    }
    let sql = format!(
        "SELECT billing_entity_id, invoice_number, client_name, issue_date FROM invoices
         WHERE billing_entity_id IS NOT NULL AND client_id IN ({})
         ORDER BY issue_date ASC, id ASC",
        placeholders(client_ids.len())
    );
    let mut q = r.prepare(&sql)?;
    let rows = q.query_map(
        twb_core::rusqlite::params_from_iter(client_ids.iter()),
        |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, Option<String>>(2)?,
                row.get::<_, Option<Date>>(3)?,
            ))
        },
    )?;
    let mut out = BTreeMap::new();
    for row in rows {
        let (entity_id, number, client, issue_date) = row?;
        out.insert(
            entity_id,
            invoice_ref(&number, client.as_deref().unwrap_or(""), issue_date),
        );
    }
    Ok(out)
}

fn placeholders(count: usize) -> String {
    (0..count).map(|_| "?").collect::<Vec<_>>().join(",")
}

/// {client_id: number, client and issue date of that client's latest invoice}.
pub fn latest_invoice_by_client(
    r: &Reader,
    client_ids: &[i64],
) -> Result<BTreeMap<i64, InvoiceRef>> {
    if client_ids.is_empty() {
        return Ok(BTreeMap::new());
    }
    let sql = format!(
        "SELECT client_id, invoice_number, client_name, issue_date FROM invoices
         WHERE client_id IN ({}) ORDER BY issue_date ASC, id ASC",
        placeholders(client_ids.len())
    );
    let mut q = r.prepare(&sql)?;
    let rows = q.query_map(
        twb_core::rusqlite::params_from_iter(client_ids.iter()),
        |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, Option<String>>(2)?,
                row.get::<_, Option<Date>>(3)?,
            ))
        },
    )?;
    let mut out = BTreeMap::new();
    for row in rows {
        let (client_id, number, client, issue_date) = row?;
        out.insert(
            client_id,
            invoice_ref(&number, client.as_deref().unwrap_or(""), issue_date),
        );
    }
    Ok(out)
}

/// {client_id: billing_entity_id of that client's latest invoice that has one}.
pub fn default_entity_ids_by_client(r: &Reader) -> Result<BTreeMap<i64, i64>> {
    let mut q = r.prepare(
        "SELECT client_id, billing_entity_id FROM invoices
         WHERE client_id IS NOT NULL AND billing_entity_id IS NOT NULL
         ORDER BY issue_date ASC, id ASC",
    )?;
    let rows = q.query_map([], |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?)))?;
    let mut out = BTreeMap::new();
    for row in rows {
        let (client_id, entity_id) = row?;
        out.insert(client_id, entity_id);
    }
    Ok(out)
}

/// The entity of each client's latest invoice, limited to the clients named.
pub fn default_entity_ids_by_client_for(
    r: &Reader,
    client_ids: &[i64],
) -> Result<BTreeMap<i64, i64>> {
    if client_ids.is_empty() {
        return Ok(BTreeMap::new());
    }
    let sql = format!(
        "SELECT client_id, billing_entity_id FROM invoices
         WHERE client_id IN ({}) AND billing_entity_id IS NOT NULL
         ORDER BY issue_date ASC, id ASC",
        placeholders(client_ids.len())
    );
    let mut q = r.prepare(&sql)?;
    let rows = q.query_map(
        twb_core::rusqlite::params_from_iter(client_ids.iter()),
        |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?)),
    )?;
    let mut out = BTreeMap::new();
    for row in rows {
        let (client_id, entity_id) = row?;
        out.insert(client_id, entity_id);
    }
    Ok(out)
}

/// The entity of this client's latest invoice that has one, when it is still active.
pub fn default_entity_for_client(r: &Reader, client_id: i64) -> Result<Option<BillingEntity>> {
    let Some(entity_id) = default_entity_ids_by_client(r)?.get(&client_id).copied() else {
        return Ok(None);
    };
    let entity = store::find_entity(r, entity_id)?;
    Ok(entity.filter(|e| e.is_active()))
}

// --- billing entities: form context ----------------------------------------------------------------

/// Form defaults for a new invoice from this entity (Notes have none: they differ on every invoice).
#[derive(Debug, Clone, Serialize, TS)]
pub struct EntityDefaults {
    pub vat_category: String,
    pub tax_rate: String,
    pub vat_exemption_code: String,
    pub vat_exemption_reason: String,
    pub terms: String,
}

pub fn entity_defaults(entity: &BillingEntity) -> EntityDefaults {
    EntityDefaults {
        vat_category: entity.default_vat_category.clone().unwrap_or_default(),
        tax_rate: entity
            .default_tax_rate
            .map(|r| r.to_string())
            .unwrap_or_default(),
        vat_exemption_code: entity
            .default_vat_exemption_code
            .clone()
            .unwrap_or_default(),
        vat_exemption_reason: entity
            .default_vat_exemption_reason
            .clone()
            .unwrap_or_default(),
        terms: entity.default_terms.clone().unwrap_or_default(),
    }
}

/// One active payment account as the invoice form offers it.
#[derive(Debug, Clone, Serialize, TS)]
pub struct AccountChoice {
    pub id: i64,
    pub currency: String,
    pub label: String,
    pub text: String,
}

/// What the invoice form shows for one From entity.
#[derive(Debug, Clone, Serialize, TS)]
pub struct EntityFormData {
    pub name: String,
    pub number: String,
    pub taken: Option<InvoiceRef>,
    pub next_free: String,
    /// Numbered by its series: the Number row shows "Will be …" even without an entity number format.
    pub series: bool,
    pub previous: Option<InvoiceRef>,
    pub defaults: EntityDefaults,
    pub accounts: Vec<AccountChoice>,
    pub seller: SellerSnapshot,
}

/// Data the invoice create form needs for From / Pay to (empty when the module is off).
#[derive(Debug, Clone, Serialize, TS)]
pub struct BillingFormContext {
    pub billing_enabled: bool,
    pub billing_entities: Vec<BillingEntity>,
    pub billing_entity_data: BTreeMap<String, EntityFormData>,
    pub billing_entity_by_client: BTreeMap<String, i64>,
    pub billing_project_clients: BTreeMap<String, i64>,
    pub billing_last_by_client: BTreeMap<String, InvoiceRef>,
}

impl BillingFormContext {
    fn off() -> BillingFormContext {
        BillingFormContext {
            billing_enabled: false,
            billing_entities: Vec::new(),
            billing_entity_data: BTreeMap::new(),
            billing_entity_by_client: BTreeMap::new(),
            billing_project_clients: BTreeMap::new(),
            billing_last_by_client: BTreeMap::new(),
        }
    }
}

/// `projects`: (project id, client id) of the selectable projects.
pub fn form_context(
    r: &Reader,
    projects: &[(i64, i64)],
    issue_date: Option<Date>,
    period: Option<Date>,
) -> Result<BillingFormContext> {
    if !store::numbering_on(r)? {
        return Ok(BillingFormContext::off());
    }
    let entities = store::list_entities(r)?
        .into_iter()
        .filter(|e| e.is_active())
        .collect::<Vec<_>>();
    if entities.is_empty() {
        return Ok(BillingFormContext::off());
    }
    let issue = issue_date.unwrap_or(r.today()?);
    // Only the clients of the selectable projects (the project list is already the user's scope).
    let mut form_clients: Vec<i64> = projects.iter().map(|(_, client_id)| *client_id).collect();
    form_clients.sort_unstable();
    form_clients.dedup();
    let by_client = default_entity_ids_by_client_for(r, &form_clients)?;
    let latest_entity = latest_invoice_by_entity_for(r, &form_clients)?;
    let mut data = BTreeMap::new();
    for entity in &entities {
        let preview = crate::numbering::number_preview(r, entity, Some(issue), period)?;
        let accounts = entity
            .active_payment_accounts(r)?
            .into_iter()
            .map(|a| AccountChoice {
                id: a.id,
                currency: a.currency.clone(),
                label: a.label(),
                text: a.printed_text(),
            })
            .collect();
        data.insert(
            entity.id.to_string(),
            EntityFormData {
                name: entity.short_name.clone(),
                number: preview.number,
                taken: preview.taken,
                next_free: preview.next_free,
                series: store::entity_has_series(r, entity.id)?,
                previous: latest_entity.get(&entity.id).cloned(),
                defaults: entity_defaults(entity),
                accounts,
                seller: entity.seller_snapshot(),
            },
        );
    }
    let project_clients: BTreeMap<String, i64> = projects
        .iter()
        .map(|(project_id, client_id)| (project_id.to_string(), *client_id))
        .collect();
    let mut client_ids: Vec<i64> = project_clients.values().copied().collect();
    client_ids.sort_unstable();
    client_ids.dedup();
    let last_by_client = latest_invoice_by_client(r, &client_ids)?
        .into_iter()
        .map(|(k, v)| (k.to_string(), v))
        .collect();
    Ok(BillingFormContext {
        billing_enabled: true,
        billing_entities: entities,
        billing_entity_data: data,
        billing_entity_by_client: by_client
            .into_iter()
            .map(|(k, v)| (k.to_string(), v))
            .collect(),
        billing_project_clients: project_clients,
        billing_last_by_client: last_by_client,
    })
}

// --- billing entities: resolving and applying the form ---------------------------------------------

/// (entity, account, error) from the posted billing_entity_id / payment_account_id.
#[derive(Debug, Clone)]
pub struct FormResolution {
    pub entity: Option<BillingEntity>,
    pub account: Option<PaymentAccount>,
    pub error: Option<&'static str>,
}

pub fn resolve_from_form(
    r: &Reader,
    billing_entity_id: Option<i64>,
    payment_account_id: Option<i64>,
    currency_code: &str,
) -> Result<FormResolution> {
    let Some(entity_id) = billing_entity_id else {
        return Ok(FormResolution {
            entity: None,
            account: None,
            error: None,
        });
    };
    let Some(entity) = store::find_entity(r, entity_id)? else {
        return Ok(FormResolution {
            entity: None,
            account: None,
            error: Some("Selected legal entity not found"),
        });
    };
    if !entity.is_active() {
        return Ok(FormResolution {
            entity: None,
            account: None,
            error: Some("Selected legal entity not found"),
        });
    }
    let mut account = None;
    if let Some(account_id) = payment_account_id {
        let found = store::find_account(r, entity.id, account_id)?;
        let Some(found) = found.filter(|a| a.is_active()) else {
            return Ok(FormResolution {
                entity: None,
                account: None,
                error: Some("Selected payment account does not belong to the legal entity"),
            });
        };
        if !currency_code.is_empty() && found.currency != currency_code {
            return Ok(FormResolution {
                entity: None,
                account: None,
                error: Some("Payment account currency does not match the invoice currency"),
            });
        }
        account = Some(found);
    }
    Ok(FormResolution {
        entity: Some(entity),
        account,
        error: None,
    })
}

/// The invoice fields that link it to its seller and payment account.
#[derive(Debug, Clone, Default)]
pub struct SellerApplication {
    pub billing_entity_id: Option<i64>,
    pub payment_account_id: Option<i64>,
    pub seller_snapshot: Option<SellerSnapshot>,
    pub payment_details_text: Option<String>,
}

/// Link the invoice to its seller and payment account and copy their texts into it.
pub fn apply_to_invoice(
    entity: Option<&BillingEntity>,
    account: Option<&PaymentAccount>,
) -> SellerApplication {
    SellerApplication {
        billing_entity_id: entity.map(|e| e.id),
        payment_account_id: account.map(|a| a.id),
        seller_snapshot: entity.map(BillingEntity::seller_snapshot),
        payment_details_text: account.map(PaymentAccount::printed_text),
    }
}

/// Settings as seen by the PDF generators for one invoice: the seller comes from the invoice.
#[derive(Debug, Clone, Default)]
pub struct SellerSettings {
    pub snapshot: Option<SellerSnapshot>,
    pub payment_text: String,
    pub iban: String,
}

fn html_escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#x27;"),
            _ => out.push(ch),
        }
    }
    out
}

impl SellerSettings {
    pub fn new(
        snapshot: Option<SellerSnapshot>,
        payment_text: impl Into<String>,
        iban: impl Into<String>,
    ) -> SellerSettings {
        SellerSettings {
            snapshot,
            payment_text: payment_text.into(),
            iban: iban.into(),
        }
    }

    /// Settings to render an invoice with: its own seller when it has one, else None (use Settings).
    pub fn for_invoice(
        snapshot: Option<&SellerSnapshot>,
        payment_text: Option<&str>,
        iban: Option<&str>,
    ) -> Option<SellerSettings> {
        let snapshot = snapshot?;
        Some(SellerSettings {
            snapshot: Some(snapshot.clone()),
            payment_text: payment_text.unwrap_or_default().to_owned(),
            iban: iban.unwrap_or_default().to_owned(),
        })
    }

    pub fn company_name(&self) -> String {
        self.snapshot
            .as_ref()
            .map(|s| s.legal_name.clone())
            .unwrap_or_default()
    }

    pub fn company_address(&self) -> String {
        self.snapshot
            .as_ref()
            .map(|s| s.address.clone())
            .unwrap_or_default()
    }

    pub fn company_email(&self) -> String {
        self.snapshot
            .as_ref()
            .map(|s| s.email.clone())
            .unwrap_or_default()
    }

    pub fn company_phone(&self) -> String {
        self.snapshot
            .as_ref()
            .map(|s| s.phone.clone())
            .unwrap_or_default()
    }

    pub fn company_website(&self) -> String {
        self.snapshot
            .as_ref()
            .map(|s| s.website.clone())
            .unwrap_or_default()
    }

    /// The VAT number, else the registration number, as the old seller view.
    pub fn company_tax_id(&self) -> String {
        let Some(snapshot) = &self.snapshot else {
            return String::new();
        };
        if !snapshot.vat_number.is_empty() {
            snapshot.vat_number.clone()
        } else {
            snapshot.registration_number.clone()
        }
    }

    pub fn company_country(&self) -> String {
        self.snapshot
            .as_ref()
            .map(|s| s.country.clone())
            .unwrap_or_default()
    }

    pub fn company_iban(&self) -> String {
        self.iban.clone()
    }

    /// Payment details as typed, escaped for HTML and with line breaks kept (old `company_bank_info`).
    pub fn company_bank_info(&self) -> String {
        html_escape(&self.payment_text).replace('\n', "<br/>")
    }

    pub fn company_logo_filename(&self) -> String {
        self.snapshot
            .as_ref()
            .map(|s| s.logo_filename.clone())
            .unwrap_or_default()
    }

    /// The old `SellerSettings.__getattr__` names, for callers that look them up by name.
    pub fn field(&self, name: &str) -> Option<String> {
        Some(match name {
            "company_name" => self.company_name(),
            "company_address" => self.company_address(),
            "company_email" => self.company_email(),
            "company_phone" => self.company_phone(),
            "company_website" => self.company_website(),
            "company_tax_id" => self.company_tax_id(),
            "company_country" => self.company_country(),
            "company_street" | "company_postcode" | "company_city" | "company_bic" => String::new(),
            "company_iban" => self.company_iban(),
            "company_bank_info" => self.company_bank_info(),
            "company_logo_filename" => self.company_logo_filename(),
            _ => return None,
        })
    }
}

// --- client legal entities: helpers and form context -----------------------------------------------

/// Latest invoice's Bill to per client: {client_id: entity id or None}.
pub fn latest_choices(r: &Reader, client_ids: &[i64]) -> Result<BTreeMap<i64, Option<i64>>> {
    if client_ids.is_empty() {
        return Ok(BTreeMap::new());
    }
    let sql = format!(
        "SELECT client_id, client_entity_id FROM invoices WHERE client_id IN ({})
         ORDER BY issue_date ASC, id ASC",
        placeholders(client_ids.len())
    );
    let mut q = r.prepare(&sql)?;
    let rows = q.query_map(
        twb_core::rusqlite::params_from_iter(client_ids.iter()),
        |row| Ok((row.get::<_, i64>(0)?, row.get::<_, Option<i64>>(1)?)),
    )?;
    let mut out = BTreeMap::new();
    for row in rows {
        let (client_id, entity_id) = row?;
        out.insert(client_id, entity_id);
    }
    Ok(out)
}

/// Bill to for a new invoice of this client.
///
/// The choice of the client's latest invoice (an archived entity is skipped), else the client's only
/// active entity, else None ("Client details").
pub fn default_entity_id(
    client_id: i64,
    active_ids: &BTreeSet<i64>,
    by_client: &BTreeMap<i64, Option<i64>>,
) -> Option<i64> {
    if let Some(value) = by_client.get(&client_id) {
        match value {
            None => return None,
            Some(entity_id) if active_ids.contains(entity_id) => return Some(*entity_id),
            _ => {}
        }
    }
    if active_ids.len() == 1 {
        return active_ids.iter().next().copied();
    }
    None
}

/// What the form needs to show and fill for one entity.
#[derive(Debug, Clone, Serialize, TS, PartialEq, Eq)]
pub struct EntityView {
    pub id: i64,
    pub legal_name: String,
    pub registration_number: String,
    pub vat_number: String,
    pub country: String,
    pub address: String,
    pub email: String,
    pub active: bool,
}

pub fn entity_view(entity: &ClientEntity) -> EntityView {
    EntityView {
        id: entity.id,
        legal_name: entity.legal_name.clone(),
        registration_number: entity.registration_number.clone().unwrap_or_default(),
        vat_number: entity.vat_number.clone().unwrap_or_default(),
        country: entity.country.clone().unwrap_or_default(),
        address: entity.address.clone().unwrap_or_default(),
        email: entity.email.clone().unwrap_or_default(),
        active: entity.is_active(),
    }
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct ClientDetails {
    pub name: String,
    pub email: String,
    pub address: String,
}

/// Data the invoice form needs for Bill to.
#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct ClientFormData {
    pub by_client: BTreeMap<String, Vec<EntityView>>,
    pub clients: BTreeMap<String, ClientDetails>,
    pub project_clients: BTreeMap<String, i64>,
    pub defaults: BTreeMap<String, Option<i64>>,
    pub current: Option<i64>,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct ClientFormContext {
    pub client_entities_enabled: bool,
    pub client_entity_data: Option<ClientFormData>,
}

/// Data the invoice form needs for "Bill to" (empty when the module is off).
///
/// `projects`: (project id, client id). For a draft: `invoice` is its id, project and client.
pub fn client_form_context(
    r: &Reader,
    projects: &[(i64, i64)],
    invoice: Option<(Option<i64>, i64, Option<i64>)>,
    client_id: Option<i64>,
) -> Result<ClientFormContext> {
    if !store::client_entities_on(r)? {
        return Ok(ClientFormContext {
            client_entities_enabled: false,
            client_entity_data: None,
        });
    }
    let project_clients: BTreeMap<String, i64> = match invoice {
        Some((project_id, inv_client_id, _)) => {
            let key = project_id.map(|p| p.to_string()).unwrap_or_default();
            BTreeMap::from([(key, inv_client_id)])
        }
        None => {
            let mut map: BTreeMap<String, i64> = projects
                .iter()
                .map(|(project_id, cid)| (project_id.to_string(), *cid))
                .collect();
            if let Some(cid) = client_id {
                map.insert(String::new(), cid);
            }
            map
        }
    };
    let mut client_ids: Vec<i64> = project_clients.values().copied().collect();
    client_ids.sort_unstable();
    client_ids.dedup();
    let current_id = invoice.and_then(|(_, _, entity_id)| entity_id);
    let mut by_client: BTreeMap<String, Vec<EntityView>> = BTreeMap::new();
    let mut entities_by_client: BTreeMap<i64, Vec<ClientEntity>> = BTreeMap::new();
    if !client_ids.is_empty() {
        let sql = format!(
            "SELECT id, client_id, legal_name, registration_number, vat_number, country, address, email,
                    status, created_at, updated_at
             FROM client_entities WHERE client_id IN ({}) ORDER BY legal_name, id",
            placeholders(client_ids.len())
        );
        let mut q = r.prepare(&sql)?;
        let rows = q.query_map(
            twb_core::rusqlite::params_from_iter(client_ids.iter()),
            |row| {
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
            },
        )?;
        for row in rows {
            let entity = row?;
            if entity.is_active() || Some(entity.id) == current_id {
                by_client
                    .entry(entity.client_id.to_string())
                    .or_default()
                    .push(entity_view(&entity));
            }
            entities_by_client
                .entry(entity.client_id)
                .or_default()
                .push(entity);
        }
    }
    let mut defaults: BTreeMap<String, Option<i64>> = BTreeMap::new();
    if invoice.is_none() && !by_client.is_empty() {
        let latest = latest_choices(r, &client_ids)?;
        for (project_key, cid) in &project_clients {
            let active_ids: BTreeSet<i64> = by_client
                .get(&cid.to_string())
                .map(|list| list.iter().filter(|e| e.active).map(|e| e.id).collect())
                .unwrap_or_default();
            if !active_ids.is_empty() {
                defaults.insert(
                    project_key.clone(),
                    default_entity_id(*cid, &active_ids, &latest),
                );
            }
        }
    }
    let mut clients: BTreeMap<String, ClientDetails> = BTreeMap::new();
    for cid in by_client.keys().filter_map(|k| k.parse::<i64>().ok()) {
        if let Some(client) = r
            .query_row(
                "SELECT name, email, address FROM clients WHERE id = ?1",
                [cid],
                |row| {
                    Ok(ClientDetails {
                        name: row.get(0)?,
                        email: row.get::<_, Option<String>>(1)?.unwrap_or_default(),
                        address: row.get::<_, Option<String>>(2)?.unwrap_or_default(),
                    })
                },
            )
            .optional()?
        {
            clients.insert(cid.to_string(), client);
        }
    }
    Ok(ClientFormContext {
        client_entities_enabled: true,
        client_entity_data: Some(ClientFormData {
            by_client,
            clients,
            project_clients,
            defaults,
            current: current_id,
        }),
    })
}

/// (entity or None, error) from the posted client_entity_id for an invoice of this client.
#[derive(Debug, Clone)]
pub struct ClientFormResolution {
    pub entity: Option<ClientEntity>,
    pub error: Option<&'static str>,
}

pub fn resolve_from_form_client(
    r: &Reader,
    client_entity_id: Option<i64>,
    client_id: i64,
    current_entity_id: Option<i64>,
) -> Result<ClientFormResolution> {
    let Some(entity_id) = client_entity_id else {
        return Ok(ClientFormResolution {
            entity: None,
            error: None,
        });
    };
    let Some(entity) = store::find_client_entity(r, client_id, entity_id)? else {
        return Ok(ClientFormResolution {
            entity: None,
            error: Some("The Bill to legal entity does not belong to the invoice's client"),
        });
    };
    if !entity.is_active() && Some(entity.id) != current_entity_id {
        return Ok(ClientFormResolution {
            entity: None,
            error: Some("The Bill to legal entity is archived"),
        });
    }
    Ok(ClientFormResolution {
        entity: Some(entity),
        error: None,
    })
}

/// The invoice fields that link it to its Bill to entity.
#[derive(Debug, Clone, Default)]
pub struct BuyerApplication {
    pub client_entity_id: Option<i64>,
    pub buyer_snapshot: Option<BuyerSnapshot>,
}

/// Link the invoice to its Bill to entity and copy the entity's details into it.
pub fn apply_bill_to(entity: Option<&ClientEntity>) -> BuyerApplication {
    BuyerApplication {
        client_entity_id: entity.map(|e| e.id),
        buyer_snapshot: entity.map(ClientEntity::buyer_snapshot),
    }
}

/// [(label, value)] the built-in PDFs print under the client name: registration number, VAT.
pub fn buyer_lines(snapshot: Option<&BuyerSnapshot>) -> Vec<(String, String)> {
    let mut lines = Vec::new();
    let Some(snap) = snapshot else {
        return lines;
    };
    if !snap.registration_number.is_empty() {
        lines.push((
            "Registration number".to_owned(),
            snap.registration_number.clone(),
        ));
    }
    if !snap.vat_number.is_empty() {
        lines.push(("VAT".to_owned(), snap.vat_number.clone()));
    }
    lines
}

/// The default_entity_ids_by_client helper the clients area calls.
pub fn entity_ids_for_clients(r: &Reader) -> Result<BTreeMap<i64, i64>> {
    default_entity_ids_by_client(r)
}

/// A series' label, re-exported here for callers that only import forms.
pub fn label_of_series(r: &Reader, series: &Series) -> Result<String> {
    crate::numbering::series_label(r, series)
}

/// A date is today when none is given (old `default_issue_date`).
pub fn default_issue_date(r: &Reader) -> Result<Date> {
    r.today()
}

/// Used by tests for the default tax rate parsing helper.
pub fn dec_zero() -> Dec4 {
    Dec4::ZERO
}
