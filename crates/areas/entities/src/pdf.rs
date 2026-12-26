//! A trial invoice PDF from a legal entity, printed with the Visual layout.
//!
//! HTML templates (`html:<id>`) are printed by the design area, which is not built yet; this
//! door says so clearly. The visual layout uses the entity's latest invoice (else the latest
//! invoice without a legal entity), as the old preview did.

use twb_core::axum::http::StatusCode;
use twb_core::axum::response::Response;
use twb_core::rusqlite::OptionalExtension;
use twb_core::{Ctx, Date, Dec4, Error, Reader, Result};
use twb_pdf::{BillDoc, BillKind, BillLine, BillStatus, ImageData, Look, Party, TaxLine};

use crate::store::{self, BuyerSnapshot, PaymentAccount};

/// The template chosen for the preview (a ref such as `visual` or `html:3`).
fn resolve_template(
    r: &Reader,
    entity: &store::BillingEntity,
    wanted: Option<&str>,
) -> Result<String> {
    let mut wanted = wanted
        .map(str::trim)
        .filter(|w| !w.is_empty())
        .map(str::to_owned)
        .or_else(|| entity.pdf_template.clone())
        .unwrap_or_else(|| "default".to_owned());
    if wanted == "default" || !store::template_ref_exists(r, &wanted)? {
        wanted = store::default_template_ref(r)?;
    }
    if !store::template_ref_exists(r, &wanted)? {
        wanted = "visual".to_owned();
    }
    Ok(wanted)
}

struct InvoiceRow {
    invoice_number: String,
    printed_number: Option<String>,
    issue_date: Date,
    due_date: Option<Date>,
    currency_code: String,
    notes: Option<String>,
    terms: Option<String>,
    subtotal: Dec4,
    tax_rate: Dec4,
    tax_amount: Dec4,
    tax2_rate: Option<Dec4>,
    tax2_amount: Dec4,
    tax2_compound: bool,
    total_amount: Dec4,
    client_id: i64,
    client_name: String,
    client_email: Option<String>,
    client_address: Option<String>,
    buyer_snapshot: Option<String>,
    status: String,
}

fn latest_invoice_id(r: &Reader, entity_id: i64) -> Result<Option<i64>> {
    if let Some(id) = r
        .query_row(
            "SELECT id FROM invoices WHERE billing_entity_id = ?1 ORDER BY id DESC LIMIT 1",
            [entity_id],
            |x| x.get::<_, i64>(0),
        )
        .optional()?
    {
        return Ok(Some(id));
    }
    Ok(r.query_row(
        "SELECT id FROM invoices WHERE billing_entity_id IS NULL ORDER BY id DESC LIMIT 1",
        [],
        |x| x.get::<_, i64>(0),
    )
    .optional()?)
}

fn load_invoice(r: &Reader, id: i64) -> Result<InvoiceRow> {
    Ok(r.query_row(
        "SELECT invoice_number, printed_number, issue_date, due_date, currency_code, notes, terms,
                subtotal, tax_rate, tax_amount, tax2_rate, tax2_amount, tax2_compound, total_amount,
                client_id, client_name, client_email, client_address, buyer_snapshot, status
         FROM invoices WHERE id = ?1",
        [id],
        |row| {
            Ok(InvoiceRow {
                invoice_number: row.get(0)?,
                printed_number: row.get(1)?,
                issue_date: row.get(2)?,
                due_date: row.get(3)?,
                currency_code: row.get(4)?,
                notes: row.get(5)?,
                terms: row.get(6)?,
                subtotal: row.get(7)?,
                tax_rate: row.get(8)?,
                tax_amount: row.get(9)?,
                tax2_rate: row.get(10)?,
                tax2_amount: row.get(11)?,
                tax2_compound: row.get(12)?,
                total_amount: row.get(13)?,
                client_id: row.get(14)?,
                client_name: row.get(15)?,
                client_email: row.get(16)?,
                client_address: row.get(17)?,
                buyer_snapshot: row.get(18)?,
                status: row.get(19)?,
            })
        },
    )?)
}

fn buyer_party(r: &Reader, invoice: &InvoiceRow) -> Result<Party> {
    if let Some(snapshot) = invoice
        .buyer_snapshot
        .as_deref()
        .and_then(|text| serde_json::from_str::<BuyerSnapshot>(text).ok())
    {
        return Ok(Party {
            name: snapshot.legal_name,
            address: snapshot.address,
            vat_number: Some(snapshot.vat_number).filter(|v| !v.is_empty()),
            registration_number: Some(snapshot.registration_number).filter(|v| !v.is_empty()),
            country: Some(snapshot.country).filter(|v| !v.is_empty()),
            email: Some(snapshot.email).filter(|v| !v.is_empty()),
            ..Party::default()
        });
    }
    let client = r
        .query_row(
            "SELECT name, address, email, vat_id, country, codice_fiscale FROM clients WHERE id = ?1",
            [invoice.client_id],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, Option<String>>(1)?,
                    row.get::<_, Option<String>>(2)?,
                    row.get::<_, Option<String>>(3)?,
                    row.get::<_, Option<String>>(4)?,
                    row.get::<_, Option<String>>(5)?,
                ))
            },
        )
        .optional()?;
    let (name, address, email, vat, country, cf) = client.unwrap_or_default();
    let name = if invoice.client_name.trim().is_empty() {
        name
    } else {
        invoice.client_name.clone()
    };
    Ok(Party {
        name,
        address: invoice
            .client_address
            .clone()
            .or(address)
            .unwrap_or_default(),
        email: invoice.client_email.clone().or(email),
        vat_number: vat.or(cf),
        country,
        ..Party::default()
    })
}

struct ItemRow {
    description: String,
    quantity: Dec4,
    unit_price: Dec4,
    total_amount: Dec4,
    kind: String,
}

fn load_items(r: &Reader, invoice_id: i64) -> Result<Vec<ItemRow>> {
    let mut q = r.prepare(
        "SELECT description, quantity, unit_price, total_amount, kind FROM invoice_items
         WHERE invoice_id = ?1 ORDER BY position, id",
    )?;
    let rows = q.query_map([invoice_id], |row| {
        Ok(ItemRow {
            description: row.get(0)?,
            quantity: row.get(1)?,
            unit_price: row.get(2)?,
            total_amount: row.get(3)?,
            kind: row.get(4)?,
        })
    })?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

fn seller_party(entity: &store::BillingEntity, account: Option<&PaymentAccount>) -> Party {
    let legal_name = if entity.legal_name.trim().is_empty() {
        entity.short_name.clone()
    } else {
        entity.legal_name.clone()
    };
    Party {
        name: legal_name,
        address: entity.address.clone().unwrap_or_default(),
        vat_number: entity.vat_number.clone().filter(|v| !v.trim().is_empty()),
        registration_number: entity
            .registration_number
            .clone()
            .filter(|v| !v.trim().is_empty()),
        email: entity.email.clone(),
        phone: entity.phone.clone(),
        website: entity.website.clone(),
        country: entity.country.clone(),
        bank_details: account.map(PaymentAccount::printed_text),
        tax_id: None,
    }
}

async fn logo_of(c: &Ctx, entity: &store::BillingEntity) -> Option<ImageData> {
    let name = entity.logo_filename.as_deref()?;
    let bytes = c.app.files().read(name).await.ok()?;
    let lower = name.to_ascii_lowercase();
    if lower.ends_with(".png") {
        Some(ImageData::png(bytes))
    } else if lower.ends_with(".jpg") || lower.ends_with(".jpeg") {
        Some(ImageData::jpg(bytes))
    } else {
        None
    }
}

/// Build and return the preview PDF of a legal entity.
pub async fn preview_pdf(c: &Ctx, entity_id: i64, template: Option<String>) -> Result<Response> {
    let data = c
        .read(move |r| {
            let entity = store::get_entity(r, entity_id)?;
            let resolved = resolve_template(r, &entity, template.as_deref())?;
            if resolved != "visual" {
                return Err(Error::new(
                    StatusCode::NOT_IMPLEMENTED,
                    "template_not_built",
                    "HTML invoice templates are printed by the design area, which is not built yet.",
                ));
            }
            let account = entity.active_payment_accounts(r)?.into_iter().next();
            let invoice_id = latest_invoice_id(r, entity_id)?;
            let Some(invoice_id) = invoice_id else {
                return Err(Error::new(
                    StatusCode::CONFLICT,
                    "no_invoice",
                    "Create an invoice first: the Visual layout is previewed on a real invoice.",
                ));
            };
            let invoice = load_invoice(r, invoice_id)?;
            let items = load_items(r, invoice_id)?;
            let buyer = buyer_party(r, &invoice)?;
            Ok((entity, account, invoice, items, buyer))
        })
        .await?;
    let (entity, account, invoice, items, buyer) = data;
    let logo = logo_of(c, &entity).await;

    let mut doc = BillDoc::invoice(
        invoice
            .printed_number
            .clone()
            .filter(|p| !p.trim().is_empty())
            .unwrap_or_else(|| invoice.invoice_number.clone()),
        seller_party(&entity, account.as_ref()),
        buyer,
    );
    doc.kind = BillKind::Invoice;
    doc.issue_date = invoice.issue_date.to_string();
    doc.due_date = invoice.due_date.map(|d| d.to_string());
    doc.currency = invoice.currency_code.clone();
    doc.status = match invoice.status.as_str() {
        "draft" => Some(BillStatus::Draft),
        "paid" => Some(BillStatus::Paid),
        "overdue" => Some(BillStatus::Overdue),
        _ => None,
    };
    doc.lines = items
        .into_iter()
        .map(|item| BillLine {
            description: item.description,
            quantity: Some(item.quantity.to_string()),
            unit_price: Some(item.unit_price.to_string()),
            amount: item.total_amount.to_string(),
            kind: item.kind,
            ..BillLine::default()
        })
        .collect();
    doc.subtotal = Some(invoice.subtotal.to_string());
    doc.tax_total = Some(invoice.tax_amount.to_string());
    doc.taxes.push(TaxLine {
        rate: Some(invoice.tax_rate.to_string()),
        amount: invoice.tax_amount.to_string(),
        ..TaxLine::default()
    });
    if let Some(rate2) = invoice.tax2_rate {
        doc.taxes.push(TaxLine {
            rate: Some(rate2.to_string()),
            amount: invoice.tax2_amount.to_string(),
            compound: invoice.tax2_compound,
            ..TaxLine::default()
        });
    }
    doc.total = invoice.total_amount.to_string();
    doc.notes = invoice.notes.clone().filter(|n| !n.trim().is_empty());
    doc.terms = invoice.terms.clone().filter(|t| !t.trim().is_empty());
    doc.payment_details = account.as_ref().map(PaymentAccount::printed_text);
    doc.logo = logo;
    let look = Look::default();
    let pdf = twb_core::tokio::task::spawn_blocking(move || twb_pdf::render_bill(&doc, &look))
        .await
        .map_err(Error::internal)?
        .map_err(|e| Error::internal(format!("preview PDF: {e}")))?;
    twb_core::files::download(pdf, "preview.pdf")
}
