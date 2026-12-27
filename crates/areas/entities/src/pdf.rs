//! A trial invoice PDF from a legal entity, printed with the Visual layout.
//!
//! HTML templates (`html:<id>`) are printed by the design area, which is not built yet; this
//! door says so clearly. The visual layout uses the entity's latest invoice (else the latest
//! invoice without a legal entity), as the old preview did.

use twb_core::axum::http::StatusCode;
use twb_core::axum::response::Response;
use twb_core::rusqlite::OptionalExtension;
use twb_core::{Ctx, Date, Dec4, Error, Instant, Reader, Result};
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
    payment_date: Option<Date>,
    payment_method: Option<String>,
    payment_reference: Option<String>,
    payment_notes: Option<String>,
    payment_status: String,
    amount_paid: Dec4,
    created_at: Instant,
    updated_at: Instant,
    discount_percent: Dec4,
    discount_amount: Dec4,
    late_fee_amount: Dec4,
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
                client_id, client_name, client_email, client_address, buyer_snapshot, status,
                payment_date, payment_method, payment_reference, payment_notes,
                coalesce(payment_status, 'unpaid'), coalesce(amount_paid, 0), created_at, updated_at,
                coalesce(discount_percent, 0), coalesce(discount_amount, 0),
                coalesce(late_fee_amount, 0)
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
                payment_date: row.get(20)?,
                payment_method: row.get(21)?,
                payment_reference: row.get(22)?,
                payment_notes: row.get(23)?,
                payment_status: row.get(24)?,
                amount_paid: row.get(25)?,
                created_at: row.get(26)?,
                updated_at: row.get(27)?,
                discount_percent: row.get(28)?,
                discount_amount: row.get(29)?,
                late_fee_amount: row.get(30)?,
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
        contact_person: None,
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

fn html_date_pattern(office: &str) -> &'static str {
    match office.trim() {
        "MM/DD/YYYY" => "%m/%d/%Y",
        "DD/MM/YYYY" => "%d/%m/%Y",
        "DD.MM.YYYY" => "%d.%m.%Y",
        _ => "%Y-%m-%d",
    }
}

/// The date style of `doc_date()` in HTML templates (old HTML default when the office has none).
fn html_doc_date_format(r: &Reader) -> Result<String> {
    let office: String = r.setting("date_format")?;
    let key = office.trim();
    if key.is_empty() || key == "YYYY-MM-DD" {
        Ok("%d/%m/%Y".to_owned())
    } else {
        Ok(html_date_pattern(key).to_owned())
    }
}

fn paper_size(currency: &str) -> &'static str {
    if currency.eq_ignore_ascii_case("USD") || currency.eq_ignore_ascii_case("CAD") {
        "Letter"
    } else {
        "A4"
    }
}

/// The HTML body of a resolved template, when it has one.
fn template_html(r: &Reader, reference: &str) -> Result<Option<String>> {
    if let Some(name) = reference.strip_prefix("builtin:") {
        return Ok(twb_pdf::builtin_html(name).map(str::to_owned));
    }
    if let Some(id) = reference.strip_prefix("html:") {
        let id: i64 = match id.parse() {
            Ok(id) => id,
            Err(_) => return Ok(None),
        };
        let html: Option<String> = r
            .query_row(
                "SELECT html FROM invoice_html_templates WHERE id = ?1 AND deleted_at IS NULL",
                [id],
                |row| row.get(0),
            )
            .optional()?;
        return Ok(html);
    }
    Ok(None)
}

/// `2.00`, `1.3333`: two decimals, more only when the number has them.
fn quantity_text(q: Dec4) -> String {
    let two = q.round_to(2).ok();
    if two == Some(q) {
        q.format(2).unwrap_or_else(|_| q.to_string())
    } else {
        q.to_string()
    }
}

/// Build and return the preview PDF of a legal entity.
pub async fn preview_pdf(c: &Ctx, entity_id: i64, template: Option<String>) -> Result<Response> {
    struct Data {
        entity: store::BillingEntity,
        account: Option<PaymentAccount>,
        invoice: Option<(InvoiceRow, Vec<ItemRow>, Party)>,
        source: Option<String>,
        resolved: String,
        date_format: String,
        page_size: String,
        today: Date,
        currency: String,
    }
    let data = c
        .read(move |r| {
            let entity = store::get_entity(r, entity_id)?;
            let resolved = resolve_template(r, &entity, template.as_deref())?;
            let source = if resolved == "visual" {
                None
            } else {
                template_html(r, &resolved)?
            };
            let account = entity.active_payment_accounts(r)?.into_iter().next();
            let invoice_id = latest_invoice_id(r, entity_id)?;
            if resolved == "visual" && invoice_id.is_none() {
                return Err(Error::new(
                    StatusCode::CONFLICT,
                    "no_invoice",
                    "Create an invoice first: the Visual layout is previewed on a real invoice.",
                ));
            }
            let invoice = match invoice_id {
                Some(id) => {
                    let invoice = load_invoice(r, id)?;
                    let items = load_items(r, id)?;
                    let buyer = buyer_party(r, &invoice)?;
                    Some((invoice, items, buyer))
                }
                None => None,
            };
            let today = r.today()?;
            let currency = match invoice.as_ref() {
                Some((i, _, _)) => i.currency_code.clone(),
                None => r
                    .setting::<String>("currency")
                    .ok()
                    .filter(|c| !c.trim().is_empty())
                    .unwrap_or_else(|| "EUR".to_owned()),
            };
            Ok(Data {
                entity,
                account,
                invoice,
                source,
                resolved,
                date_format: html_doc_date_format(r)?,
                page_size: paper_size(&currency).to_owned(),
                today,
                currency,
            })
        })
        .await?;
    let Data {
        entity,
        account,
        invoice,
        source,
        resolved,
        date_format,
        page_size,
        today,
        currency,
    } = data;
    let logo = logo_of(c, &entity).await;
    let seller = seller_party(&entity, account.as_ref());
    let payment_details = account.as_ref().map(PaymentAccount::printed_text);

    let mut doc = match invoice {
        Some((invoice, items, buyer)) => {
            let mut doc = BillDoc::invoice(
                invoice
                    .printed_number
                    .clone()
                    .filter(|p| !p.trim().is_empty())
                    .unwrap_or_else(|| invoice.invoice_number.clone()),
                seller,
                buyer,
            );
            let decimals = twb_core::currency_decimals(&invoice.currency_code);
            let money = |v: Dec4| v.format(decimals).unwrap_or_else(|_| v.to_string());
            doc.raw_number = Some(invoice.invoice_number.clone());
            doc.kind = BillKind::Invoice;
            doc.issue_date = invoice.issue_date.format(&date_format);
            doc.issue_date_iso = Some(invoice.issue_date.to_string());
            doc.due_date = invoice.due_date.map(|d| d.format(&date_format));
            doc.due_date_iso = invoice.due_date.map(|d| d.to_string());
            doc.today_iso = Some(today.to_string());
            doc.today = Some(today.format(&date_format));
            doc.currency = invoice.currency_code.clone();
            doc.status = match invoice.status.as_str() {
                "draft" => Some(BillStatus::Draft),
                "paid" => Some(BillStatus::Paid),
                "overdue" => Some(BillStatus::Overdue),
                "written_off" => Some(BillStatus::WrittenOff),
                _ => None,
            };
            doc.payment_date_iso = invoice.payment_date.map(|d| d.to_string());
            doc.payment_date = invoice.payment_date.map(|d| d.format(&date_format));
            doc.payment_method = invoice.payment_method.clone();
            doc.payment_status = Some(invoice.payment_status.clone());
            doc.payment_reference = invoice.payment_reference.clone();
            doc.payment_notes = invoice.payment_notes.clone();
            doc.created_at = Some(invoice.created_at.to_string());
            doc.updated_at = Some(invoice.updated_at.to_string());
            doc.lines = items
                .into_iter()
                .map(|item| BillLine {
                    description: item.description,
                    quantity: Some(quantity_text(item.quantity)),
                    unit_price: Some(twb_core::rate_text(item.unit_price, decimals)),
                    amount: money(item.total_amount),
                    kind: item.kind,
                    ..BillLine::default()
                })
                .collect();
            doc.subtotal = Some(money(invoice.subtotal));
            // The discount of the bill: the stored amount, else worked out from the percent.
            let discount = if !invoice.discount_amount.is_zero() {
                invoice.discount_amount
            } else if !invoice.discount_percent.is_zero() {
                invoice
                    .subtotal
                    .mul_round(invoice.discount_percent, decimals)?
                    .div_to(Dec4::from_int(100)?, decimals)?
            } else {
                Dec4::ZERO
            };
            if !discount.is_zero() {
                doc.discount = Some(twb_pdf::AmountLine {
                    label: None,
                    amount: money(discount),
                });
            }
            let tax = invoice.tax_amount.add(invoice.tax2_amount)?;
            doc.tax_total = Some(money(tax));
            doc.taxes.push(TaxLine {
                rate: Some(invoice.tax_rate.to_string()),
                amount: money(invoice.tax_amount),
                ..TaxLine::default()
            });
            if let Some(rate2) = invoice.tax2_rate {
                doc.taxes.push(TaxLine {
                    label: Some(doc.labels.second_tax.clone()),
                    rate: Some(rate2.to_string()),
                    amount: money(invoice.tax2_amount),
                    compound: invoice.tax2_compound,
                    ..TaxLine::default()
                });
            }
            doc.total = money(invoice.total_amount);
            if !invoice.late_fee_amount.is_zero() {
                doc.payments.push(twb_pdf::AmountLine {
                    label: Some("Late fee".to_owned()),
                    amount: money(invoice.late_fee_amount),
                });
            }
            let open = invoice
                .total_amount
                .add(invoice.late_fee_amount)?
                .sub(invoice.amount_paid)?;
            doc.outstanding = Some(money(open));
            if !invoice.amount_paid.is_zero() {
                doc.amount_paid = Some(twb_pdf::AmountLine {
                    label: None,
                    amount: money(invoice.amount_paid),
                });
                doc.balance_due = Some(twb_pdf::AmountLine {
                    label: None,
                    amount: money(open),
                });
            }
            doc.notes = invoice.notes.clone().filter(|n| !n.trim().is_empty());
            doc.terms = invoice.terms.clone().filter(|t| !t.trim().is_empty());
            doc.payment_details = account.as_ref().map(PaymentAccount::printed_text);
            doc.logo = logo;
            doc
        }
        None => {
            let issue_iso = today.to_string();
            let due = today.add_days(30);
            let due_iso = due.to_string();
            let mut doc = twb_pdf::sample_bill(
                seller,
                Party {
                    name: "Sample Client Ltd".into(),
                    address: "1 Example Street\nLondon EC1A 1AA".into(),
                    email: Some("accounts@client.example".into()),
                    vat_number: Some("GB987654321".into()),
                    ..Party::default()
                },
                &currency,
                &twb_pdf::SampleDates {
                    issue_iso: &issue_iso,
                    issue_text: &issue_iso,
                    due_iso: &due_iso,
                    due_text: &due_iso,
                    today_iso: &today.to_string(),
                },
            );
            doc.payment_details = payment_details.clone();
            doc.logo = logo;
            doc
        }
    };
    let _ = resolved;

    if let Some(source) = source.filter(|s| !s.trim().is_empty()) {
        let work = twb_core::tokio::task::spawn_blocking(move || {
            twb_pdf::render_html_bill(&doc, &source, &page_size, &date_format, doc.logo.as_ref())
        });
        let pdf =
            match twb_core::tokio::time::timeout(std::time::Duration::from_secs(30), work).await {
                Ok(joined) => joined.map_err(Error::internal)?,
                Err(_) => {
                    return Err(Error::invalid(
                        "The template took too long to print. Make it smaller.",
                    ));
                }
            };
        let pdf = pdf.map_err(|e| match e.template_parts() {
            Some((message, line, hint)) => {
                let mut err = Error::invalid(message.to_owned());
                if let Some(line) = line {
                    err = err.with("line", line as i64);
                }
                if let Some(hint) = hint {
                    err = err.with("hint", hint.to_owned());
                }
                err
            }
            None => Error::internal(format!("preview PDF: {e}")),
        })?;
        return twb_core::files::download(pdf, "preview.pdf");
    }
    doc.issue_date = today.format(&date_format);
    doc.due_date = Some(today.add_days(30).format(&date_format));
    let look = Look::default();
    let pdf = twb_core::tokio::task::spawn_blocking(move || twb_pdf::render_bill(&doc, &look))
        .await
        .map_err(Error::internal)?
        .map_err(|e| Error::internal(format!("preview PDF: {e}")))?;
    twb_core::files::download(pdf, "preview.pdf")
}
