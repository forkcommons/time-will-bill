//! File-based accounting exports: Dexxter (ZIP of PDF invoices + manifest) and DATEV (EXTF CSV).
//! The old code: `app/utils/dexxter_export.py`, `app/utils/datev_export.py`,
//! `app/integrations/dexxter.py` and `app/integrations/datev.py`.

use std::io::{Cursor, Write};

use serde_json::{Value, json};
use twb_core::rusqlite::{OptionalExtension, params};
use twb_core::{App, Dec4, Error, Reader, Result};

use crate::providers::SyncResult;
use crate::store::{self, Integration};
use crate::sync::{self, flag, text};

fn money(value: Dec4) -> String {
    value.format(2).unwrap_or_else(|_| "0.00".to_owned())
}

fn safe_filename(input: &str, fallback: &str) -> String {
    let raw = input.trim();
    let source = if raw.is_empty() { fallback } else { raw };
    let cleaned: String = source
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || matches!(c, '-' | '_' | '.') {
                c
            } else {
                '_'
            }
        })
        .take(80)
        .collect();
    if cleaned.is_empty() {
        fallback.to_owned()
    } else {
        cleaned
    }
}

fn manifest_row(
    invoice: &sync::InvoiceRow,
    client_vat: &str,
    tax_rate: Dec4,
    tax_amount: Dec4,
    currency: &str,
) -> Vec<(String, String)> {
    let rate_text = {
        let t = tax_rate.to_string();
        match t.split_once('.') {
            Some((_, decimals)) if decimals.len() >= 2 => t,
            Some((_, decimals)) if decimals.len() == 1 => format!("{t}0"),
            Some(_) => t,
            None => format!("{t}.00"),
        }
    };
    vec![
        ("invoice_number".to_owned(), invoice.invoice_number.clone()),
        ("issue_date".to_owned(), invoice.issue_date.to_string()),
        ("client_name".to_owned(), invoice.client_name.clone()),
        ("client_vat".to_owned(), client_vat.to_owned()),
        ("currency".to_owned(), currency.to_owned()),
        ("net".to_owned(), money(invoice.subtotal)),
        ("tax_rate".to_owned(), rate_text),
        ("tax_amount".to_owned(), money(tax_amount)),
        ("gross".to_owned(), money(invoice.total_amount)),
        ("status".to_owned(), invoice.status.clone()),
    ]
}

fn manifest_csv(rows: &[Vec<(String, String)>]) -> String {
    let headers = [
        "invoice_number",
        "issue_date",
        "client_name",
        "client_vat",
        "currency",
        "net",
        "tax_rate",
        "tax_amount",
        "gross",
        "status",
    ];
    let escape = |v: &str| -> String {
        if v.contains(';') || v.contains('"') || v.contains('\n') || v.contains('\r') {
            format!("\"{}\"", v.replace('"', "\"\""))
        } else {
            v.to_owned()
        }
    };
    let mut out = String::new();
    out.push('\u{feff}');
    out.push_str(&headers.join(";"));
    out.push_str("\r\n");
    for row in rows {
        let cells: Vec<String> = headers
            .iter()
            .map(|h| {
                row.iter()
                    .find(|(k, _)| k == h)
                    .map(|(_, v)| escape(v))
                    .unwrap_or_default()
            })
            .collect();
        out.push_str(&cells.join(";"));
        out.push_str("\r\n");
    }
    out
}

fn build_zip(entries: &[(String, Vec<u8>)], manifest: &str) -> Result<Vec<u8>> {
    let mut buffer = Cursor::new(Vec::new());
    {
        let mut zip = zip::ZipWriter::new(&mut buffer);
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        zip.start_file("manifest.csv", options)
            .map_err(Error::internal)?;
        zip.write_all(manifest.as_bytes()).map_err(Error::from)?;
        for (name, content) in entries {
            zip.start_file(name.as_str(), options)
                .map_err(Error::internal)?;
            zip.write_all(content).map_err(Error::from)?;
        }
        zip.finish().map_err(Error::internal)?;
    }
    Ok(buffer.into_inner())
}

fn invoice_ubl(
    invoice: &sync::InvoiceRow,
    vat: &str,
    address: &str,
    rate: Dec4,
    currency: &str,
    tax_amount: Dec4,
    company: &Company,
) -> Result<String> {
    use twb_einvoice::model::{EInvoice, EItem, Party};
    use twb_einvoice::ubl::{UblOptions, build_invoice};
    let supplier = Party {
        name: company.name.clone(),
        tax_id: (!company.tax_id.is_empty()).then(|| company.tax_id.clone()),
        street: (!company.street.is_empty()).then(|| company.street.clone()),
        city: (!company.city.is_empty()).then(|| company.city.clone()),
        country_code: (!company.country.is_empty()).then(|| company.country.clone()),
        ..Party::default()
    };
    let customer = Party {
        name: invoice.client_name.clone(),
        tax_id: (!vat.is_empty()).then(|| vat.to_owned()),
        address_line: (!address.is_empty()).then(|| address.to_owned()),
        country_code: Some("BE".to_owned()),
        ..Party::default()
    };
    let items = invoice
        .items
        .iter()
        .map(|item| EItem {
            description: item.description.clone(),
            quantity: item.quantity,
            unit_price: item.unit_price,
            line_total: item
                .quantity
                .mul_round(item.unit_price, 4)
                .unwrap_or(Dec4::ZERO),
            tax_rate: Some(rate),
            ..EItem::default()
        })
        .collect();
    let xml_invoice = EInvoice {
        id: invoice.id,
        number: invoice.invoice_number.clone(),
        issue_date: Some(invoice.issue_date),
        due_date: Some(invoice.due_date),
        currency_code: currency.to_owned(),
        subtotal: invoice.subtotal,
        tax_rate: rate,
        tax_amount,
        total_amount: invoice.total_amount,
        notes: invoice.notes.clone(),
        client_id: Some(invoice.client_id),
        client_name: invoice.client_name.clone(),
        items,
        ..EInvoice::default()
    };
    let (xml, _hash) = build_invoice(
        &xml_invoice,
        &supplier,
        &customer,
        &[],
        &UblOptions::default(),
    )?;
    Ok(xml)
}

struct Company {
    name: String,
    street: String,
    city: String,
    country: String,
    tax_id: String,
}

async fn load_company(app: &App) -> Company {
    let values = app
        .read(|r| {
            let get = |key: &str| r.setting::<String>(key).unwrap_or_default();
            Ok((
                get("company_name"),
                get("company_street"),
                get("company_city"),
                get("company_country"),
                get("company_tax_id"),
            ))
        })
        .await
        .unwrap_or_else(|_| {
            (
                String::new(),
                String::new(),
                String::new(),
                String::new(),
                String::new(),
            )
        });
    let (name, street, city, country, tax_id) = values;
    Company {
        name: if name.is_empty() {
            "Company".to_owned()
        } else {
            name
        },
        street,
        city,
        country: if country.is_empty() {
            "BE".to_owned()
        } else {
            country
        },
        tax_id,
    }
}

fn invoice_details(
    r: &Reader,
    invoice_id: i64,
    client_id: i64,
) -> Result<(String, String, Dec4, String, Dec4)> {
    let row = r
        .query_row(
            "SELECT coalesce(c.vat_id, ''), coalesce(c.address, c.street, ''), i.tax_rate, i.currency_code,
                    i.buyer_snapshot, i.tax_amount
             FROM invoices i JOIN clients c ON c.id = ?2 WHERE i.id = ?1",
            params![invoice_id, client_id],
            |x| {
                Ok((
                    x.get::<_, String>(0)?,
                    x.get::<_, String>(1)?,
                    x.get::<_, Dec4>(2)?,
                    x.get::<_, String>(3)?,
                    x.get::<_, Option<String>>(4)?,
                    x.get::<_, Dec4>(5)?,
                ))
            },
        )
        .optional()?;
    let Some((mut vat, address, rate, currency, snapshot, tax_amount)) = row else {
        return Ok((
            String::new(),
            String::new(),
            Dec4::ZERO,
            "EUR".to_owned(),
            Dec4::ZERO,
        ));
    };
    if vat.trim().is_empty()
        && let Some(snap) = snapshot
            .as_deref()
            .and_then(|s| serde_json::from_str::<Value>(s).ok())
    {
        for key in ["vat_id", "vat_number", "tax_id", "enterprise_number"] {
            if let Some(v) = snap.get(key).and_then(Value::as_str)
                && !v.trim().is_empty()
            {
                vat = v.trim().to_owned();
                break;
            }
        }
    }
    Ok((vat.trim().to_owned(), address, rate, currency, tax_amount))
}

pub async fn dexxter_sync(app: &App, integration: &Integration) -> SyncResult {
    let config = &integration.config;
    let include_ubl = match config.get("include_ubl") {
        Some(Value::Bool(b)) => *b,
        Some(Value::String(s)) => {
            matches!(s.to_ascii_lowercase().as_str(), "1" | "true" | "yes" | "on")
        }
        _ => true,
    };
    let include_prev = match config.get("include_previously_exported") {
        Some(Value::Bool(b)) => *b,
        Some(Value::String(s)) => {
            matches!(s.to_ascii_lowercase().as_str(), "1" | "true" | "yes" | "on")
        }
        _ => false,
    };
    let ids: Vec<i64> = match app
        .read(|r| {
            let mut q = r.prepare(
                "SELECT id FROM invoices WHERE status IN ('sent', 'paid') ORDER BY issue_date, id LIMIT 500",
            )?;
            let rows = q.query_map([], |x| x.get::<_, i64>(0))?;
            Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
        })
        .await
    {
        Ok(v) => v,
        Err(e) => return SyncResult::failed(e.message),
    };
    let mut invoices = Vec::new();
    for id in ids {
        let exported = app
            .read(move |r| {
                    let link: Option<String> = r
                        .query_row(
                            "SELECT external_id FROM integration_object_links
                             WHERE provider = 'dexxter' AND entity_type = 'invoice' AND entity_id = ?1",
                            [id],
                            |x| x.get(0),
                        )
                        .optional()?;
                    Ok(link.is_some())
            })
            .await
            .unwrap_or(false);
        if exported && !include_prev {
            continue;
        }
        if let Ok(Some(inv)) = app.read(move |r| sync::load_invoice(r, id)).await {
            invoices.push(inv);
        }
    }
    if invoices.is_empty() {
        return SyncResult {
            success: true,
            message: "No new sent/paid invoices to export for Dexxter".to_owned(),
            synced_count: 0,
            synced_items: Some(0),
            ..SyncResult::default()
        };
    }
    let now = app.now();
    let batch = format!(
        "dexxter_export_{}",
        now.to_string()
            .replace(['-', ':', 'T', 'Z'], "")
            .chars()
            .take(15)
            .collect::<String>()
    );
    let company = load_company(app).await;
    let mut entries: Vec<(String, Vec<u8>)> = Vec::new();
    let mut manifest_rows: Vec<Vec<(String, String)>> = Vec::new();
    let mut exported_ids: Vec<i64> = Vec::new();
    let mut errors: Vec<String> = Vec::new();
    for invoice in &invoices {
        let base = safe_filename(&invoice.invoice_number, "invoice");
        let pdf_name = format!("{base}.pdf");
        let rendered = match twb_bills::pdf::render(app, invoice.id, false).await {
            Ok(r) => r,
            Err(e) => {
                errors.push(format!("{base}: PDF failed ({})", e.message));
                continue;
            }
        };
        let (vat, address, rate, currency, tax_amount) = app
            .read({
                let id = invoice.id;
                let client_id = invoice.client_id;
                move |r| invoice_details(r, id, client_id)
            })
            .await
            .unwrap_or_else(|_| {
                (
                    String::new(),
                    String::new(),
                    Dec4::ZERO,
                    "EUR".to_owned(),
                    Dec4::ZERO,
                )
            });
        manifest_rows.push(manifest_row(invoice, &vat, rate, tax_amount, &currency));
        entries.push((pdf_name.clone(), rendered.bytes));
        if include_ubl {
            match invoice_ubl(
                invoice, &vat, &address, rate, &currency, tax_amount, &company,
            ) {
                Ok(xml) => entries.push((format!("{base}.xml"), xml.into_bytes())),
                Err(e) => errors.push(format!("{base}: UBL failed ({})", e.message)),
            }
        }
        exported_ids.push(invoice.id);
    }
    if exported_ids.is_empty() {
        return SyncResult {
            success: false,
            message: format!(
                "Could not generate any invoice PDFs for Dexxter export{}",
                if errors.is_empty() {
                    String::new()
                } else {
                    format!(
                        " ({})",
                        errors
                            .iter()
                            .take(3)
                            .cloned()
                            .collect::<Vec<_>>()
                            .join("; ")
                    )
                }
            ),
            errors,
            ..SyncResult::default()
        };
    }
    let manifest = manifest_csv(&manifest_rows);
    let zip_bytes = match build_zip(&entries, &manifest) {
        Ok(b) => b,
        Err(e) => return SyncResult::failed(e.message),
    };
    let filename = format!("{batch}.zip");
    let stored = match app
        .files()
        .save(
            "integration_exports",
            &filename,
            &zip_bytes,
            twb_core::files::Rules::DOCUMENTS,
        )
        .await
    {
        Ok(s) => s,
        Err(e) => {
            return SyncResult::failed(format!("Could not save the Dexxter export: {}", e.message));
        }
    };
    let count = exported_ids.len() as i64;
    for id in exported_ids {
        let filename_c = filename.clone();
        let _ = app
            .write(move |tx| sync::save_object_ref(tx, "dexxter", "invoice", id, &filename_c))
            .await;
    }
    let config_id = integration.id;
    let mut cfg = integration.config.clone();
    if let Some(obj) = cfg.as_object_mut() {
        obj.insert(
            "last_export_filename".to_owned(),
            Value::String(filename.clone()),
        );
        obj.insert(
            "last_export_path".to_owned(),
            Value::String(stored.path.clone()),
        );
        obj.insert("last_export_at".to_owned(), Value::String(now.to_string()));
        obj.insert("last_export_count".to_owned(), json!(count));
        obj.insert("last_export_batch".to_owned(), Value::String(batch.clone()));
        obj.insert(
            "last_export_preview".to_owned(),
            Value::String(manifest.chars().take(2000).collect()),
        );
    }
    let _ = app
        .write(move |tx| store::save_config(tx, config_id, &cfg))
        .await;
    let mut message = format!("Generated Dexxter export with {count} invoice(s)");
    if !errors.is_empty() {
        message.push_str(&format!("; {} skipped", errors.len()));
    }
    SyncResult {
        success: true,
        message,
        synced_count: count,
        synced_items: Some(count),
        errors,
        filename: Some(filename),
        path: Some(stored.path),
        ..SyncResult::default()
    }
}

fn datev_invoices(invoices: &[sync::InvoiceRow]) -> Vec<twb_einvoice::datev::DatevInvoice> {
    invoices
        .iter()
        .map(|inv| twb_einvoice::datev::DatevInvoice {
            total_amount: inv.total_amount,
            issue_date: Some(inv.issue_date),
            invoice_number: inv.invoice_number.clone(),
            id: inv.id,
            client_name: Some(inv.client_name.clone()),
        })
        .collect()
}

pub async fn datev_sync(app: &App, integration: &Integration) -> SyncResult {
    let config = &integration.config;
    let consultant = {
        let a = text(config, "consultant_number");
        if a.is_empty() {
            text(config, "berater_nr")
        } else {
            a
        }
    };
    let client = {
        let a = text(config, "client_number");
        if a.is_empty() {
            text(config, "mandant_nr")
        } else {
            a
        }
    };
    let account_revenue = {
        let a = text(config, "account_revenue");
        if a.is_empty() { "8400".to_owned() } else { a }
    };
    let account_receivable = {
        let a = text(config, "account_receivable");
        if a.is_empty() { "10000".to_owned() } else { a }
    };
    let ids: Vec<i64> = match app
        .read(|r| {
            let mut q = r.prepare(
                "SELECT id FROM invoices WHERE status IN ('sent', 'paid') ORDER BY issue_date, id LIMIT 500",
            )?;
            let rows = q.query_map([], |x| x.get::<_, i64>(0))?;
            Ok(rows.collect::<std::result::Result<Vec<_>, _>>()?)
        })
        .await
    {
        Ok(v) => v,
        Err(e) => return SyncResult::failed(e.message),
    };
    let mut invoices = Vec::new();
    for id in ids {
        if let Ok(Some(inv)) = app.read(move |r| sync::load_invoice(r, id)).await {
            invoices.push(inv);
        }
    }
    let content = twb_einvoice::datev::build_datev_buchungsstapel(
        &datev_invoices(&invoices),
        &consultant,
        &client,
        &account_revenue,
        &account_receivable,
        None,
    );
    let now = app.now();
    let filename = format!(
        "EXTF_Buchungsstapel_{}.csv",
        now.to_string().replace(['-', ':', 'T', 'Z'], "")
    );
    let stored = match app
        .files()
        .save(
            "integration_exports",
            &filename,
            content.as_bytes(),
            twb_core::files::Rules::DOCUMENTS,
        )
        .await
    {
        Ok(s) => s,
        Err(e) => {
            return SyncResult::failed(format!("Could not save the DATEV export: {}", e.message));
        }
    };
    let count = invoices.len() as i64;
    let config_id = integration.id;
    let mut cfg = integration.config.clone();
    if let Some(obj) = cfg.as_object_mut() {
        obj.insert(
            "last_export_filename".to_owned(),
            Value::String(filename.clone()),
        );
        obj.insert(
            "last_export_path".to_owned(),
            Value::String(stored.path.clone()),
        );
        obj.insert("last_export_at".to_owned(), Value::String(now.to_string()));
        obj.insert(
            "last_export_preview".to_owned(),
            Value::String(content.chars().take(2000).collect()),
        );
    }
    let _ = app
        .write(move |tx| store::save_config(tx, config_id, &cfg))
        .await;
    SyncResult {
        success: true,
        message: format!("Generated DATEV export with {count} invoices"),
        synced_count: count,
        synced_items: Some(count),
        filename: Some(filename),
        path: Some(stored.path),
        ..SyncResult::default()
    }
}

#[allow(dead_code)]
fn _unused(_: &dyn Fn(&Value)) {
    let _ = flag;
}
