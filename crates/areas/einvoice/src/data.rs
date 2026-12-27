//! Reading the rows the e-invoice rules need.

use std::collections::BTreeMap;

use twb_core::rusqlite::OptionalExtension;
use twb_core::{Dec4, Error, Reader, Result};
use twb_taxes::math::Kind;

use crate::model::{ClientInfo, ECreditNote, EInvoice, EItem, Office, TaxGroup};

/// The office settings, with secrets opened.
pub fn office(r: &Reader) -> Result<Office> {
    let text = |key: &str| r.setting::<String>(key);
    let flag = |key: &str| r.setting::<bool>(key);
    let int = |key: &str| r.setting::<i64>(key);
    let secret = |key: &str| -> Result<String> { r.secret_setting(key) };
    Ok(Office {
        company_name: text("company_name")?,
        company_address: text("company_address")?,
        company_email: text("company_email")?,
        company_phone: text("company_phone")?,
        company_website: text("company_website")?,
        company_tax_id: text("company_tax_id")?,
        company_street: text("company_street")?,
        company_postcode: text("company_postcode")?,
        company_city: text("company_city")?,
        company_country: text("company_country")?,
        company_iban: text("company_iban")?,
        company_bic: text("company_bic")?,
        company_codice_fiscale: text("company_codice_fiscale")?,
        company_regime_fiscale: text("company_regime_fiscale")?,
        company_provincia: text("company_provincia")?,
        invoice_terms: text("invoice_terms")?,
        peppol_enabled: flag("peppol_enabled")?,
        peppol_sender_endpoint_id: text("peppol_sender_endpoint_id")?,
        peppol_sender_scheme_id: text("peppol_sender_scheme_id")?,
        peppol_sender_country: text("peppol_sender_country")?,
        peppol_provider: text("peppol_provider")?,
        peppol_transport_mode: text("peppol_transport_mode")?,
        peppol_sml_url: text("peppol_sml_url")?,
        peppol_native_cert_path: text("peppol_native_cert_path")?,
        peppol_native_key_path: secret("peppol_native_key_path")?,
        peppol_access_point_url: text("peppol_access_point_url")?,
        peppol_access_point_timeout: int("peppol_access_point_timeout")?,
        peppol_access_point_token: secret("peppol_access_point_token")?,
        peppol_inbox_enabled: flag("peppol_inbox_enabled")?,
        invoices_peppol_compliant: flag("invoices_peppol_compliant")?,
        invoices_zugferd_pdf: flag("invoices_zugferd_pdf")?,
        invoices_pdfa3_compliant: flag("invoices_pdfa3_compliant")?,
        invoices_validate_export: flag("invoices_validate_export")?,
        invoices_verapdf_path: text("invoices_verapdf_path")?,
        invoices_default_vat_category: text("invoices_default_vat_category")?,
        invoices_default_vat_exemption_reason: text("invoices_default_vat_exemption_reason")?,
        invoices_default_vat_exemption_code: text("invoices_default_vat_exemption_code")?,
        sdi_enabled: flag("sdi_enabled")?,
        sdi_transport_url: text("sdi_transport_url")?,
        sdi_transport_token: secret("sdi_transport_token")?,
        sdi_timeout: int("sdi_timeout")?,
        sdi_transmitter_id: text("sdi_transmitter_id")?,
    })
}

fn custom_fields(raw: Option<&str>) -> BTreeMap<String, String> {
    raw.and_then(|text| serde_json::from_str::<BTreeMap<String, serde_json::Value>>(text).ok())
        .map(|map| {
            map.into_iter()
                .filter_map(|(k, v)| match v {
                    serde_json::Value::Null => None,
                    serde_json::Value::String(s) => Some((k, s)),
                    other => Some((k, other.to_string())),
                })
                .collect()
        })
        .unwrap_or_default()
}

/// One client with its custom fields. `None` when there is no such client.
pub fn client(r: &Reader, id: i64) -> Result<Option<ClientInfo>> {
    let stored = twb_clients::store::load_stored(r, id)?;
    Ok(stored.map(|c| ClientInfo {
        id: c.id,
        name: c.name,
        email: c.email,
        phone: c.phone,
        address: c.address,
        street: c.street,
        postcode: c.postcode,
        city: c.city,
        country: c.country,
        vat_id: c.vat_id,
        leitweg_id: c.leitweg_id,
        sdi_codice_destinatario: c.sdi_codice_destinatario,
        pec_email: c.pec_email,
        codice_fiscale: c.codice_fiscale,
        provincia: c.provincia,
        custom_fields: custom_fields(c.custom_fields.as_deref()),
    }))
}

fn empty() -> EItem {
    EItem {
        quantity: Dec4::ZERO,
        unit_price: Dec4::ZERO,
        line_total: Dec4::ZERO,
        discount_percent: Dec4::ZERO,
        discount_amount: Dec4::ZERO,
        ..EItem::default()
    }
}

fn tax_groups(r: &Reader, inv: &twb_bills::store::Invoice) -> Result<Vec<TaxGroup>> {
    let totals = twb_bills::calc::totals(r, inv)?;
    Ok(totals
        .tax_lines
        .into_iter()
        .filter(|line| line.kind == Kind::First)
        .map(|line| TaxGroup {
            category: line.category,
            rate: line.rate,
            taxable: line.taxable,
            tax: line.amount,
        })
        .collect())
}

/// An invoice as the XML builders see it.
pub fn invoice_data(r: &Reader, inv: &twb_bills::store::Invoice) -> Result<EInvoice> {
    let items = twb_bills::store::items(r, inv.id)?;
    let others = twb_bills::calc::others(r, inv)?;
    let mut charged: Vec<EItem> = Vec::new();
    // As the old program: expenses first, then extra goods.
    for other in others.iter().filter(|o| o.kind == "expense") {
        let mut line = empty();
        line.description = if other.description.trim().is_empty() {
            "Expense".to_owned()
        } else {
            other.description.clone()
        };
        line.quantity = other.quantity;
        line.unit_price = other.unit_price;
        line.line_total = other.amount;
        charged.push(line);
    }
    for other in others.iter().filter(|o| o.kind == "goods") {
        let mut line = empty();
        line.description = if other.description.trim().is_empty() {
            "Good".to_owned()
        } else {
            other.description.clone()
        };
        line.quantity = other.quantity;
        line.unit_price = other.unit_price;
        line.line_total = other.amount;
        charged.push(line);
    }
    let project_name: Option<String> = match inv.project_id {
        Some(id) => r
            .query_row("SELECT name FROM projects WHERE id = ?1", [id], |x| {
                x.get(0)
            })
            .optional()?,
        None => None,
    };
    let items: Vec<EItem> = items
        .into_iter()
        .map(|item| EItem {
            description: if item.description.trim().is_empty() {
                "Item".to_owned()
            } else {
                item.description.clone()
            },
            quantity: item.quantity,
            unit_price: item.unit_price,
            line_total: item.total_amount,
            tax_rate: item.tax_rate,
            vat_category: item.vat_category.clone(),
            discount_percent: item.discount_percent,
            discount_amount: item.discount_amount,
            unit_code: None,
            time_entry_id: None,
        })
        .collect();
    Ok(EInvoice {
        id: inv.id,
        number: inv.display_number().to_owned(),
        issue_date: Some(inv.issue_date),
        due_date: Some(inv.due_date),
        currency_code: inv.currency_code.clone(),
        subtotal: inv.subtotal,
        tax_rate: inv.tax_rate,
        tax_amount: inv.tax_amount,
        tax2_rate: inv.tax2_rate,
        tax2_amount: inv.tax2_amount,
        total_amount: inv.total_amount,
        amount_paid: inv.amount_paid,
        notes: inv.notes.clone(),
        terms: inv.terms.clone(),
        buyer_reference: inv.buyer_reference.clone(),
        payment_terms: inv.terms.clone(),
        vat_category: inv.vat_category.clone(),
        vat_exemption_reason: inv.vat_exemption_reason.clone(),
        vat_exemption_code: inv.vat_exemption_code.clone(),
        cig: inv.cig.clone(),
        cup: inv.cup.clone(),
        project_name,
        client_id: Some(inv.client_id),
        client_name: inv.client_name.clone(),
        client_email: inv.client_email.clone(),
        client_address: inv.client_address.clone(),
        items,
        others: charged,
        tax_groups: tax_groups(r, inv)?,
    })
}

/// A credit note with its original invoice.
pub fn credit_note_data(
    r: &Reader,
    cn_id: i64,
    inv: &twb_bills::store::Invoice,
) -> Result<Option<ECreditNote>> {
    let found = r
        .query_row(
            "SELECT id, credit_number, issue_date, currency_code, subtotal, tax_rate, tax_amount,
                    tax2_rate, tax2_amount, total_amount, amount, vat_category, reason, notes
             FROM credit_notes WHERE id = ?1",
            [cn_id],
            |x| {
                Ok((
                    x.get::<_, i64>(0)?,
                    x.get::<_, String>(1)?,
                    x.get::<_, Option<twb_core::Date>>(2)?,
                    x.get::<_, Option<String>>(3)?,
                    x.get::<_, Option<Dec4>>(4)?,
                    x.get::<_, Option<Dec4>>(5)?,
                    x.get::<_, Option<Dec4>>(6)?,
                    x.get::<_, Option<Dec4>>(7)?,
                    x.get::<_, Option<Dec4>>(8)?,
                    x.get::<_, Option<Dec4>>(9)?,
                    x.get::<_, Dec4>(10)?,
                    x.get::<_, Option<String>>(11)?,
                    x.get::<_, Option<String>>(12)?,
                    x.get::<_, Option<String>>(13)?,
                ))
            },
        )
        .optional()?;
    let Some((
        id,
        number,
        issue_date,
        currency,
        subtotal,
        tax_rate,
        tax_amount,
        tax2_rate,
        tax2_amount,
        total_amount,
        amount,
        vat_category,
        reason,
        notes,
    )) = found
    else {
        return Ok(None);
    };
    let mut q = r.prepare(
        "SELECT description, quantity, unit_price, total_amount, tax_rate, vat_category,
                discount_percent, discount_amount
         FROM credit_note_items WHERE credit_note_id = ?1 ORDER BY position, id",
    )?;
    let items = q
        .query_map([id], |x| {
            Ok(EItem {
                description: x.get::<_, String>(0)?,
                quantity: x.get::<_, Dec4>(1)?,
                unit_price: x.get::<_, Dec4>(2)?,
                line_total: x.get::<_, Dec4>(3)?,
                tax_rate: x.get::<_, Option<Dec4>>(4)?,
                vat_category: x.get::<_, Option<String>>(5)?,
                discount_percent: x.get::<_, Option<Dec4>>(6)?.unwrap_or(Dec4::ZERO),
                discount_amount: x.get::<_, Option<Dec4>>(7)?.unwrap_or(Dec4::ZERO),
                ..EItem::default()
            })
        })?
        .collect::<twb_core::rusqlite::Result<Vec<_>>>()?;
    let subtotal = subtotal.unwrap_or(amount);
    let total_amount = total_amount.unwrap_or(amount);
    let tax_rate = tax_rate.unwrap_or(inv.tax_rate);
    let tax_amount = tax_amount.unwrap_or(Dec4::ZERO);
    Ok(Some(ECreditNote {
        id,
        number,
        issue_date: issue_date.or(Some(inv.issue_date)),
        currency_code: currency.unwrap_or_else(|| inv.currency_code.clone()),
        subtotal,
        tax_rate,
        tax_amount,
        tax2_rate,
        tax2_amount: tax2_amount.unwrap_or(Dec4::ZERO),
        total_amount,
        vat_category: vat_category.or_else(|| inv.vat_category.clone()),
        reason,
        notes,
        items,
    }))
}

/// Refuse a bill with a second tax, as the old e-invoice exports did.
pub fn refuse_invoice_second_tax(inv: &twb_bills::store::Invoice) -> Result<()> {
    twb_taxes::words::refuse_second_tax(inv.tax2_rate, inv.tax2_amount)
}

/// Refuse a credit note with a second tax.
pub fn refuse_credit_second_tax(cn: &ECreditNote) -> Result<()> {
    twb_taxes::words::refuse_second_tax(cn.tax2_rate, cn.tax2_amount)
}

/// One client by Peppol endpoint, as the inbound poll matches it.
pub fn find_client_by_peppol(r: &Reader, peppol_id: Option<&str>) -> Result<Option<ClientInfo>> {
    let Some(raw) = peppol_id.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    let (scheme, endpoint) = match raw.split_once(':') {
        Some((s, e)) => {
            let s = s.trim();
            let e = e.trim();
            (
                if s.is_empty() {
                    None
                } else {
                    Some(s.to_owned())
                },
                e,
            )
        }
        None => (None, raw),
    };
    let mut q = r.prepare("SELECT id FROM clients ORDER BY id ASC LIMIT 5000")?;
    let ids: Vec<i64> = q
        .query_map([], |x| x.get(0))?
        .collect::<twb_core::rusqlite::Result<_>>()?;
    for id in ids {
        let Some(c) = client(r, id)? else {
            continue;
        };
        let cf_endpoint = c.custom("peppol_endpoint_id");
        let cf_endpoint = cf_endpoint.trim();
        if cf_endpoint.is_empty() {
            continue;
        }
        let cf_scheme = c.custom("peppol_scheme_id");
        let cf_scheme = cf_scheme.trim();
        let cf_scheme = if cf_scheme.is_empty() {
            None
        } else {
            Some(cf_scheme)
        };
        if (cf_endpoint == raw || cf_endpoint == endpoint)
            && (scheme.is_none() || cf_scheme.is_none() || cf_scheme == scheme.as_deref())
        {
            return Ok(Some(c));
        }
        let combined = match cf_scheme {
            Some(s) => format!("{s}:{cf_endpoint}"),
            None => cf_endpoint.to_owned(),
        };
        if combined == raw {
            return Ok(Some(c));
        }
    }
    Ok(None)
}

/// A client by id, or a not-found error.
pub fn require_client(r: &Reader, id: i64) -> Result<ClientInfo> {
    client(r, id)?.ok_or_else(|| Error::not_found("Client not found"))
}

/// Read one setting with a default, used for the bridge settings.
pub fn setting_or(r: &Reader, key: &str, default: &str) -> String {
    r.setting::<String>(key)
        .ok()
        .filter(|v| !v.trim().is_empty())
        .unwrap_or_else(|| default.to_owned())
}
