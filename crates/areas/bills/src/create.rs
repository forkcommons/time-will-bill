//! Making a bill: its header, its number and the lines typed in with it.

use serde::Deserialize;
use ts_rs::TS;
use twb_core::rusqlite::{OptionalExtension, params};
use twb_core::serde_json::{Value, json};
use twb_core::{Change, Date, Dec4, Error, Reader, Result, Tx, User};
use twb_entities::forms;
use twb_entities::numbering::{self, InvoiceNumber, NewDraftNumber};
use twb_entities::store as entities;

use crate::store::{self, Invoice, Item};

/// A line typed in.
#[derive(Debug, Clone, Default, Deserialize, TS)]
#[serde(default)]
pub struct NewLine {
    pub description: String,
    /// Empty: 1.
    pub quantity: Option<Dec4>,
    pub unit_price: Option<Dec4>,
    pub tax_rate: Option<Dec4>,
    pub tax2_applies: Option<bool>,
    pub vat_category: Option<String>,
    pub discount_percent: Option<Dec4>,
    pub discount_amount: Option<Dec4>,
    /// Empty: `manual`; `manual_hours` is listed with the hours.
    pub kind: Option<String>,
}

/// A new bill. What is left empty comes from the client, the project and the settings.
#[derive(Debug, Clone, Default)]
pub struct NewBill {
    pub client_id: i64,
    pub project_id: Option<i64>,
    pub issue_date: Option<Date>,
    pub due_date: Option<Date>,
    pub currency_code: Option<String>,
    pub client_name: Option<String>,
    pub client_email: Option<String>,
    pub client_address: Option<String>,
    pub buyer_reference: Option<String>,
    pub notes: Option<String>,
    pub terms: Option<String>,
    pub tax_rate: Option<Dec4>,
    pub tax2_rate: Option<Dec4>,
    pub tax2_compound: bool,
    pub discount_percent: Option<Dec4>,
    pub discount_amount: Option<Dec4>,
    pub vat_category: Option<String>,
    pub vat_exemption_reason: Option<String>,
    pub vat_exemption_code: Option<String>,
    pub cig: Option<String>,
    pub cup: Option<String>,
    pub billing_entity_id: Option<i64>,
    pub payment_account_id: Option<i64>,
    pub client_entity_id: Option<i64>,
    /// A number typed by hand. Empty: the next number.
    pub invoice_number: Option<String>,
    /// With a number series: give `invoice_number` now instead of when the bill is issued.
    pub number_set_now: bool,
    /// Printed on the bill instead of the number (number series only).
    pub printed_number: Option<String>,
    pub quote_id: Option<i64>,
    pub recurring_invoice_id: Option<i64>,
    pub template_id: Option<i64>,
    pub period_start: Option<Date>,
    pub period_end: Option<Date>,
    pub lines: Vec<NewLine>,
}

/// The line checked and turned into a row.
pub(crate) fn line_row(invoice: i64, position: i64, line: &NewLine) -> Result<Item> {
    let description = line.description.replace("\r\n", "\n");
    if description.trim().is_empty() {
        return Err(Error::field("description", "Enter a description."));
    }
    let quantity = match line.quantity {
        Some(q) => q,
        None => Dec4::from_int(1)?,
    };
    let percent = line.discount_percent.unwrap_or(Dec4::ZERO);
    if percent.is_negative() || percent > Dec4::from_int(100)? {
        return Err(Error::field(
            "discount_percent",
            "The discount must be from 0 to 100 percent.",
        ));
    }
    let amount = line.discount_amount.unwrap_or(Dec4::ZERO);
    if amount.is_negative() {
        return Err(Error::field(
            "discount_amount",
            "The discount cannot be below 0.",
        ));
    }
    let kind = match line.kind.as_deref() {
        None | Some("") | Some("manual") => "manual",
        Some("manual_hours") => "manual_hours",
        Some(_) => return Err(Error::field("kind", "Unknown kind of line.")),
    };
    check_rate("tax_rate", line.tax_rate)?;
    let mut item = store::blank_item(invoice, position);
    item.description = description;
    item.quantity = quantity;
    item.unit_price = line.unit_price.unwrap_or(Dec4::ZERO);
    item.tax_rate = line.tax_rate;
    item.tax2_applies = line.tax2_applies.unwrap_or(true);
    item.vat_category = vat_category(line.vat_category.as_deref())?;
    item.discount_percent = percent;
    item.discount_amount = amount;
    item.kind = kind.into();
    Ok(item)
}

pub const VAT_CATEGORIES: [&str; 9] = ["S", "Z", "E", "AE", "K", "G", "O", "L", "M"];

pub(crate) fn vat_category(value: Option<&str>) -> Result<Option<String>> {
    let text = value.unwrap_or("").trim().to_ascii_uppercase();
    if text.is_empty() {
        return Ok(None);
    }
    if !VAT_CATEGORIES.contains(&text.as_str()) {
        return Err(Error::field("vat_category", "Unknown VAT category."));
    }
    Ok(Some(text))
}

fn clean(value: &Option<String>) -> Option<String> {
    value
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

pub(crate) fn currency(code: &str) -> Result<String> {
    let code = code.trim().to_ascii_uppercase();
    if !twb_core::is_currency(&code) {
        return Err(Error::field("currency_code", "Unknown currency."));
    }
    Ok(code)
}

pub(crate) fn check_rate(field: &'static str, rate: Option<Dec4>) -> Result<()> {
    if rate.is_some_and(|r| r.is_negative() || r > Dec4::from_int(100).unwrap_or(Dec4::ZERO)) {
        return Err(Error::field(field, "Enter a rate from 0 to 100."));
    }
    Ok(())
}

/// The number-fields of a bill, as the numbering of legal entities reads them.
pub(crate) fn number_of(inv: &Invoice) -> InvoiceNumber {
    InvoiceNumber {
        id: Some(inv.id),
        invoice_number: inv.invoice_number.clone(),
        printed_number: inv.printed_number.clone(),
        printed_number_edited: inv.printed_number_edited,
        billing_entity_id: inv.billing_entity_id,
        client_id: Some(inv.client_id),
        client_entity_id: inv.client_entity_id,
        number_series_id: inv.number_series_id,
        issue_date: Some(inv.issue_date),
        period_end: inv.period_end,
        status: inv.status.clone(),
        expected_number: None,
        confirm_duplicate_printed: None,
    }
}

/// A number given by hand must be free.
pub(crate) fn check_free(r: &Reader, number: &str, except: Option<i64>) -> Result<()> {
    if numbering::is_draft_placeholder(number) {
        return Err(Error::field(
            "invoice_number",
            "This number is reserved for drafts.",
        ));
    }
    if number.chars().count() > 50 {
        return Err(Error::field("invoice_number", "The number is too long."));
    }
    numbering::check_set_number(r, number, except)?.map_err(|taken| taken.into_error())
}

fn client_row(r: &Reader, id: i64) -> Result<(String, Option<String>, Option<String>)> {
    r.query_row(
        "SELECT name, email, address FROM clients WHERE id = ?1",
        [id],
        |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?)),
    )
    .optional()?
    .ok_or_else(|| Error::field("client_id", "Choose a client."))
}

/// The details of the client's legal entity, copied onto the bill.
pub(crate) fn buyer(r: &Reader, client: i64, entity: i64) -> Result<Value> {
    r.query_row(
        "SELECT legal_name, registration_number, vat_number, country, address, email
         FROM client_entities WHERE id = ?1 AND client_id = ?2",
        [entity, client],
        |x| {
            Ok(json!({
                "legal_name": x.get::<_, String>(0)?,
                "registration_number": x.get::<_, Option<String>>(1)?,
                "vat_number": x.get::<_, Option<String>>(2)?,
                "country": x.get::<_, Option<String>>(3)?,
                "address": x.get::<_, Option<String>>(4)?,
                "email": x.get::<_, Option<String>>(5)?,
            }))
        },
    )
    .optional()?
    .ok_or_else(|| {
        Error::field(
            "client_entity_id",
            "This legal entity is not one of the client.",
        )
    })
}

/// The project must be of the client and one the person may see.
pub(crate) fn check_project(r: &Reader, user: &User, client: i64, project: i64) -> Result<()> {
    let owner: Option<i64> = r
        .query_row(
            "SELECT client_id FROM projects WHERE id = ?1",
            [project],
            |x| x.get(0),
        )
        .optional()?
        .flatten();
    if owner != Some(client) || !user.scope(r)?.allows_project(project) {
        return Err(Error::field("project_id", "Invalid project"));
    }
    Ok(())
}

/// Makes a draft. `user` is the person it belongs to; quotes, repeating bills and the screens all
/// come through here, in their own transaction.
pub fn create_bill(tx: &Tx, user: &User, new: NewBill) -> Result<Invoice> {
    let scope = user.scope(tx)?;
    if !scope.allows_client(new.client_id) {
        return Err(Error::field("client_id", "Invalid client"));
    }
    let (name, email, address) = client_row(tx, new.client_id)?;
    if let Some(project) = new.project_id {
        check_project(tx, user, new.client_id, project)?;
    }
    check_rate("tax_rate", new.tax_rate)?;
    check_rate("tax2_rate", new.tax2_rate)?;
    let discount_percent = new.discount_percent.unwrap_or(Dec4::ZERO);
    let discount_amount = new.discount_amount.unwrap_or(Dec4::ZERO);
    if discount_percent.is_negative() || discount_percent > Dec4::from_int(100)? {
        return Err(Error::field(
            "discount_percent",
            "The discount must be from 0 to 100 percent.",
        ));
    }
    if discount_amount.is_negative() {
        return Err(Error::field(
            "discount_amount",
            "The discount cannot be below 0.",
        ));
    }
    let issue_date = match new.issue_date {
        Some(d) => d,
        None => tx.today()?,
    };
    let due_date = match new.due_date {
        Some(d) => d,
        None => issue_date.add_days(twb_clients::helpers::due_days_for(tx, new.client_id)?),
    };
    if due_date < issue_date {
        return Err(Error::field(
            "due_date",
            "The due date is before the issue date",
        ));
    }
    let code = match clean(&new.currency_code) {
        Some(c) => currency(&c)?,
        None => twb_prices::default_currency_for_client(tx, Some(new.client_id))?,
    };
    let tax_rate = match new.tax_rate {
        Some(r) => r,
        None => twb_taxes::store::default_rate(tx, new.project_id, issue_date)?,
    };

    // From, payment account and Bill to.
    let (mut billing_entity_id, mut payment_account_id) = (None, None);
    let (mut seller_snapshot, mut payment_text) = (None::<String>, None);
    let numbering_on = entities::numbering_on(tx)?;
    let mut entity = None;
    if numbering_on {
        let from =
            forms::resolve_from_form(tx, new.billing_entity_id, new.payment_account_id, &code)?;
        if let Some(problem) = from.error {
            return Err(Error::field("billing_entity_id", problem));
        }
        let seller = forms::apply_to_invoice(from.entity.as_ref(), from.account.as_ref());
        billing_entity_id = seller.billing_entity_id;
        payment_account_id = seller.payment_account_id;
        seller_snapshot = seller
            .seller_snapshot
            .as_ref()
            .map(twb_core::serde_json::to_string)
            .transpose()?;
        payment_text = seller.payment_details_text;
        entity = from.entity;
    }
    let mut client_entity_id = None;
    let mut buyer_snapshot = None::<String>;
    if entities::client_entities_on(tx)?
        && let Some(id) = new.client_entity_id
    {
        buyer_snapshot = Some(buyer(tx, new.client_id, id)?.to_string());
        client_entity_id = Some(id);
    }

    // The number.
    let typed = clean(&new.invoice_number).unwrap_or_default();
    let mut draft = InvoiceNumber {
        billing_entity_id,
        client_id: Some(new.client_id),
        client_entity_id,
        issue_date: Some(issue_date),
        period_end: new.period_end,
        status: "draft".into(),
        ..Default::default()
    };
    let by_series =
        billing_entity_id.is_some() && numbering::numbers_by_series(tx, billing_entity_id)?;
    let token = format!("new-{}", &twb_core::auth::random_token()[..12]);
    let mut number = String::new();
    if by_series {
        let set_now = numbering::set_now_number(new.number_set_now, &typed);
        if !set_now.is_empty() {
            check_free(tx, &set_now, None)?;
        }
        match numbering::number_new_draft(tx, &mut draft, &set_now, &token)? {
            NewDraftNumber::Set(n) | NewDraftNumber::Series(n) => number = n,
            NewDraftNumber::Settings => {}
        }
        numbering::apply_printed_from_form(&mut draft, new.printed_number.as_deref(), None);
    } else if !typed.is_empty() {
        if let Err(taken) = numbering::check_number(
            tx,
            entity.as_ref(),
            &typed,
            Some(issue_date),
            None,
            new.period_end,
        )? {
            return Err(taken.into_error());
        }
        if let Some(entity) = &entity {
            numbering::claim_number(tx, entity.id, &typed, Some(issue_date), new.period_end)?;
        }
        number = typed;
    } else if let Some(entity) = &entity {
        number =
            numbering::allocate_invoice_number(tx, entity.id, Some(issue_date), new.period_end)?
                .map_err(|taken| taken.into_error())?
                .unwrap_or_default();
    }
    if number.is_empty() {
        number = crate::numbering::next(tx)?;
    }

    let now = tx.now();
    tx.execute(
        "INSERT INTO invoices (invoice_number, printed_number, printed_number_edited, project_id,
           client_id, client_name, client_email, client_address, client_entity_id, buyer_snapshot,
           buyer_reference, quote_id, recurring_invoice_id, issue_date, due_date, status, tax_rate,
           tax2_rate, tax2_compound, currency_code, notes, terms, vat_category, vat_exemption_reason,
           vat_exemption_code, discount_percent, discount_amount, cig, cup, template_id,
           billing_entity_id, payment_account_id, seller_snapshot, payment_details_text,
           period_start, period_end, created_by, created_at, updated_at)
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,'draft',?16,?17,?18,?19,?20,?21,
           ?22,?23,?24,?25,?26,?27,?28,?29,?30,?31,?32,?33,?34,?35,?36,?37,?37)",
        params![
            number,
            draft.printed_number,
            draft.printed_number_edited,
            new.project_id,
            new.client_id,
            clean(&new.client_name).unwrap_or(name),
            clean(&new.client_email).or(email),
            clean(&new.client_address).or(address),
            client_entity_id,
            buyer_snapshot,
            clean(&new.buyer_reference),
            new.quote_id,
            new.recurring_invoice_id,
            issue_date,
            due_date,
            tax_rate,
            new.tax2_rate,
            new.tax2_compound,
            code,
            clean(&new.notes),
            clean(&new.terms),
            vat_category(new.vat_category.as_deref())?,
            clean(&new.vat_exemption_reason),
            clean(&new.vat_exemption_code),
            discount_percent,
            discount_amount,
            clean(&new.cig),
            clean(&new.cup),
            new.template_id,
            billing_entity_id,
            payment_account_id,
            seller_snapshot,
            payment_text,
            new.period_start,
            new.period_end,
            user.id,
            now
        ],
    )?;
    let id = tx.last_insert_rowid();
    let named = numbering::name_new_draft(id, &number);
    if named != number {
        tx.execute(
            "UPDATE invoices SET invoice_number = ?1 WHERE id = ?2",
            params![named, id],
        )?;
    }
    let d = twb_core::currency_decimals(&code);
    for (position, line) in new.lines.iter().enumerate() {
        let item = line_row(id, i64::try_from(position).unwrap_or(0), line)?;
        store::insert_item(tx, &item, d)?;
    }
    let inv = crate::calc::recalculate(tx, id)?;
    tx.log(Change::created("invoice", id, &inv.invoice_number).after(&inv))?;
    store::announce(tx, "invoice.created", &inv)?;
    Ok(inv)
}
