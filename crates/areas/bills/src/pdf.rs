//! The PDF of a bill. Only the built-in layout: HTML templates belong to the design area.

use twb_core::rusqlite::OptionalExtension;
use twb_core::{App, Dec4, Reader, Result};
use twb_entities::store::{BuyerSnapshot, SellerSnapshot};
use twb_pdf::{
    AmountLine, BillDoc, BillLine, BillStatus, ImageData, Look, Party, PlacedImage, ProjectInfo,
    Receipt, TaxLine,
};

use crate::math::{self, Status};
use crate::store::{self, Invoice};

/// Everything the PDF needs that the database knows.
pub struct Collected {
    pub doc: BillDoc,
    /// The picture to draw as logo.
    pub logo: Option<String>,
    /// Files to put behind the bill, `(name, stored path)`.
    pub attachments: Vec<(String, Option<String>)>,
    pub page_footer: bool,
    /// Decorative pictures placed on the pages.
    pub pictures: Vec<crate::images::Image>,
}

fn some(text: String) -> Option<String> {
    Some(text).filter(|t| !t.trim().is_empty())
}

fn seller(r: &Reader, inv: &Invoice) -> Result<(Party, Option<String>)> {
    if let Some(s) = inv
        .seller_snapshot
        .as_deref()
        .and_then(|t| twb_core::serde_json::from_str::<SellerSnapshot>(t).ok())
    {
        let party = Party {
            name: s.legal_name,
            address: s.address,
            vat_number: some(s.vat_number),
            registration_number: some(s.registration_number),
            email: some(s.email),
            phone: some(s.phone),
            website: some(s.website),
            country: some(s.country),
            ..Party::default()
        };
        return Ok((party, some(s.logo_filename)));
    }
    let text = |key: &str| r.setting::<String>(key);
    let party = Party {
        name: text("company_name")?,
        address: text("company_address")?,
        tax_id: some(text("company_tax_id")?),
        email: some(text("company_email")?),
        phone: some(text("company_phone")?),
        website: some(text("company_website")?),
        bank_details: some(text("company_bank_info")?),
        ..Party::default()
    };
    Ok((party, some(text("company_logo_filename")?)))
}

fn buyer(inv: &Invoice) -> Party {
    if let Some(s) = inv
        .buyer_snapshot
        .as_deref()
        .and_then(|t| twb_core::serde_json::from_str::<BuyerSnapshot>(t).ok())
    {
        return Party {
            name: s.legal_name,
            address: s.address,
            vat_number: some(s.vat_number),
            registration_number: some(s.registration_number),
            country: some(s.country),
            email: some(s.email),
            ..Party::default()
        };
    }
    Party {
        name: inv.client_name.clone(),
        address: inv.client_address.clone().unwrap_or_default(),
        email: inv.client_email.clone(),
        ..Party::default()
    }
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

fn date_text(r: &Reader, d: twb_core::Date) -> Result<String> {
    let format: String = r.setting("date_format")?;
    Ok(d.format(crate::lines::date_pattern(&format)))
}

fn attachments(r: &Reader, inv: &Invoice) -> Result<Vec<(String, Option<String>)>> {
    let mut out = Vec::new();
    for (wanted, sql) in [
        (
            inv.attach_receipts,
            "SELECT title, receipt_path FROM expenses WHERE invoice_id = ?1 ORDER BY expense_date, id",
        ),
        (
            inv.attach_bills,
            "SELECT description, receipt_path FROM project_costs WHERE invoice_id = ?1
             ORDER BY cost_date, id",
        ),
    ] {
        if !wanted {
            continue;
        }
        let mut q = r.prepare(sql)?;
        for row in q.query_map([inv.id], |x| Ok((x.get(0)?, x.get(1)?)))? {
            out.push(row?);
        }
    }
    Ok(out)
}

/// `as_sent`: what the client gets when a draft is sent now: no draft stamp, and the client's
/// details of today, which sending is about to freeze on the bill.
pub fn collect(r: &Reader, id: i64, as_sent: bool) -> Result<Collected> {
    let mut inv = store::get(r, id)?;
    let as_sent = as_sent && inv.is_draft();
    if as_sent {
        (inv.client_name, inv.client_email, inv.client_address) = r.query_row(
            "SELECT name, email, address FROM clients WHERE id = ?1",
            [inv.client_id],
            |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?)),
        )?;
    }
    let d = inv.decimals();
    let money = |v: Dec4| v.format(d).unwrap_or_else(|_| v.to_string());
    let rate = |v: Dec4| twb_core::rate_text(v, d);
    let (from, logo) = seller(r, &inv)?;
    let mut doc = BillDoc::invoice(inv.display_number(), from, buyer(&inv));
    let date_format: String = r.setting("date_format")?;
    let pattern = crate::lines::date_pattern(&date_format);
    doc.issue_date = date_text(r, inv.issue_date)?;
    doc.due_date = Some(date_text(r, inv.due_date)?);
    doc.currency = inv.currency_code.clone();
    doc.raw_number = Some(inv.invoice_number.clone());
    doc.issue_date_iso = Some(inv.issue_date.to_string());
    doc.due_date_iso = Some(inv.due_date.to_string());
    doc.payment_date_iso = inv.payment_date.map(|day| day.to_string());
    doc.payment_date = inv
        .payment_date
        .map(|day| day.format(pattern))
        .filter(|t| !t.is_empty());
    doc.payment_method = inv.payment_method.clone().filter(|s| !s.trim().is_empty());
    doc.payment_status = Some(inv.payment_status.clone());
    doc.payment_reference = inv
        .payment_reference
        .clone()
        .filter(|s| !s.trim().is_empty());
    doc.payment_notes = inv.payment_notes.clone().filter(|s| !s.trim().is_empty());
    let office_zone = r.office_zone()?;
    doc.created_at = Some(inv.created_at.date_in(office_zone).format(pattern));
    doc.updated_at = Some(inv.updated_at.date_in(office_zone).format(pattern));
    let today = r.today()?;
    doc.today_iso = Some(today.to_string());
    doc.today = Some(today.format(pattern));
    doc.status = match inv.status() {
        Status::Draft if !as_sent => Some(BillStatus::Draft),
        Status::Sent => Some(BillStatus::Sent),
        Status::Paid => Some(BillStatus::Paid),
        Status::Overdue => Some(BillStatus::Overdue),
        Status::Cancelled => Some(BillStatus::Cancelled),
        Status::WrittenOff => Some(BillStatus::WrittenOff),
        _ => None,
    };
    if let Some(project) = inv.project_id {
        doc.project_id = Some(project);
        doc.project = r
            .query_row(
                "SELECT name, code, description, billing_ref FROM projects WHERE id = ?1",
                [project],
                |x| {
                    Ok(ProjectInfo {
                        name: x.get(0)?,
                        code: x.get(1)?,
                        description: x.get(2)?,
                        billing_ref: x.get(3)?,
                    })
                },
            )
            .optional()?;
    }
    let items = store::items(r, id)?;
    doc.lines = items
        .iter()
        .map(|i| BillLine {
            description: i.description.clone(),
            quantity: Some(quantity_text(i.quantity)),
            unit_price: Some(rate(i.unit_price)),
            amount: money(i.total_amount),
            kind: i.kind.clone(),
            ..BillLine::default()
        })
        .collect();
    for other in crate::calc::others(r, &inv)? {
        doc.lines.push(BillLine {
            description: other.description,
            quantity: Some(quantity_text(other.quantity)),
            unit_price: Some(rate(other.unit_price)),
            amount: money(other.amount),
            kind: other.kind.into(),
            ..BillLine::default()
        });
    }
    doc.subtotal = Some(money(inv.subtotal));
    let totals = crate::calc::totals(r, &inv)?;
    if !totals.discount.is_zero() {
        doc.discount = Some(AmountLine {
            label: None,
            amount: money(totals.discount),
        });
    }
    let tax = inv.tax_amount.add(inv.tax2_amount)?;
    doc.tax_total = Some(money(tax));
    for row in twb_taxes::math::printed_rows(&totals.tax_lines, inv.tax_rate)? {
        if row.amount.is_zero() && row.rate.is_zero() {
            continue;
        }
        let second = row.kind == twb_taxes::math::Kind::Second;
        let mut taxable = Dec4::ZERO;
        for line in &totals.tax_lines {
            if line.kind == row.kind && line.rate == row.rate {
                taxable = taxable.add(line.taxable)?;
            }
        }
        doc.taxes.push(TaxLine {
            label: second.then(|| doc.labels.second_tax.clone()),
            rate: Some(twb_taxes::words::rate_text(row.rate)),
            amount: money(row.amount),
            taxable: Some(money(taxable)),
            compound: row.compound,
            kind: Some(if second { "second" } else { "first" }.to_owned()),
        });
    }
    doc.total = money(inv.total_amount);
    if !inv.late_fee_amount.is_zero() {
        doc.payments.push(AmountLine {
            label: Some("Late fee".into()),
            amount: money(inv.late_fee_amount),
        });
    }
    let raw_open = crate::calc::open_amount(r, &inv)?;
    let open = math::owed(inv.status(), raw_open, inv.amount_paid);
    let overpaid = math::overpaid(inv.status(), raw_open, inv.amount_paid);
    doc.outstanding = Some(money(open));
    if !overpaid.is_zero() {
        doc.payments.push(AmountLine {
            label: Some("Paid more than the bill:".into()),
            amount: money(overpaid),
        });
    }
    if !inv.amount_paid.is_zero() {
        doc.amount_paid = Some(AmountLine {
            label: None,
            amount: money(inv.amount_paid),
        });
        doc.balance_due = Some(AmountLine {
            label: None,
            amount: money(open),
        });
    }
    doc.payment_details = inv.payment_details_text.clone();
    doc.notes = inv.notes.clone();
    doc.terms = inv.terms.clone();
    Ok(Collected {
        doc,
        logo,
        attachments: attachments(r, &inv)?,
        page_footer: r.setting("pdf_credit_line")?,
        pictures: crate::images::list(r, id)?,
    })
}

fn image(name: &str, bytes: Vec<u8>) -> Option<ImageData> {
    let lower = name.to_ascii_lowercase();
    if lower.ends_with(".png") {
        Some(ImageData::png(bytes))
    } else if lower.ends_with(".jpg") || lower.ends_with(".jpeg") {
        Some(ImageData::jpg(bytes))
    } else {
        None
    }
}

pub fn look(page_footer: bool) -> Look {
    let mut look = Look::default();
    if page_footer {
        look.footer_text = Some("Created with Time Will Bill".into());
    }
    look
}

/// A finished PDF and what could not be put into it.
pub struct Rendered {
    pub bytes: Vec<u8>,
    pub number: String,
    pub not_attached: Vec<String>,
}

/// The PDF of a bill, with its receipts and supplier bills behind it when it is set so.
pub async fn render(app: &App, id: i64, as_sent: bool) -> Result<Rendered> {
    render_on(app, id, as_sent, "a4").await
}

fn canonical_size(size: &str) -> &'static str {
    match size.trim().to_ascii_lowercase().as_str() {
        "a5" => "A5",
        "a3" => "A3",
        "letter" => "Letter",
        "legal" => "Legal",
        "tabloid" => "Tabloid",
        _ => "A4",
    }
}

/// `size`: the paper (`a4`, `a5`, `a3`, `letter`, `legal`, `tabloid`; anything else is A4).
pub async fn render_on(app: &App, id: i64, as_sent: bool, size: &str) -> Result<Rendered> {
    // The chosen design prints the bill through the design area's hook when it is in the program.
    if let Some(hook) = app.registry().bill_print().cloned() {
        let out = (hook.render)(app.clone(), id, canonical_size(size).to_owned(), as_sent).await?;
        return Ok(Rendered {
            bytes: out.bytes,
            number: out.number,
            not_attached: out.not_attached,
        });
    }
    let size = twb_pdf::PageSize::from_name(size);
    let mut found = app.read(move |r| collect(r, id, as_sent)).await?;
    if let Some(name) = found.logo.take() {
        let mut bytes = app.files().read(&name).await;
        if bytes.is_err() {
            bytes = app.files().read(&format!("logos/{name}")).await;
        }
        found.doc.logo = bytes.ok().and_then(|b| image(&name, b));
    }
    let mut receipts = Vec::new();
    let mut not_attached = Vec::new();
    for (label, path) in &found.attachments {
        let bytes = match path {
            Some(path) => app.files().read(path).await.ok().map(|b| (path, b)),
            None => None,
        };
        let receipt = bytes.and_then(|(path, b)| {
            if path.to_ascii_lowercase().ends_with(".pdf") {
                Some(Receipt::Pdf(b))
            } else {
                image(path, b).map(Receipt::Image)
            }
        });
        match receipt {
            Some(r) => receipts.push((label.clone(), r)),
            None => not_attached.push(label.clone()),
        }
    }
    for pic in &found.pictures {
        let lower = pic.file_path.to_ascii_lowercase();
        let Some(image) = app.files().read(&pic.file_path).await.ok().and_then(|b| {
            if lower.ends_with(".png") {
                Some(ImageData::png(b))
            } else if lower.ends_with(".jpg") || lower.ends_with(".jpeg") {
                Some(ImageData::jpg(b))
            } else if lower.ends_with(".svg") {
                Some(ImageData::svg(b))
            } else {
                None
            }
        }) else {
            continue;
        };
        let mm = |v: Dec4| (v.raw() as f64 / 10_000.0) as f32;
        let opacity = (pic.opacity.raw() as f64 / 10_000.0).clamp(0.0, 1.0) as f32;
        found.doc.pictures.push(PlacedImage {
            name: pic.original_filename.clone(),
            image,
            x_mm: mm(pic.position_x),
            y_mm: mm(pic.position_y),
            width_mm: pic.width.map(mm),
            height_mm: pic.height.map(mm),
            opacity,
            on_every_page: false,
        });
    }
    let footer = found.page_footer;
    let doc = found.doc;
    let number = doc.number.clone();
    let mut paper = look(footer);
    paper.page_size = size;
    let mut bytes = twb_pdf::render_bill(&doc, &paper)
        .map_err(|e| twb_core::Error::internal(format!("PDF: {e}")))?;
    for (label, receipt) in receipts {
        // One at a time: a broken file is named and the others still go in.
        match twb_pdf::append_receipts(&bytes, &[receipt]) {
            Ok(joined) => bytes = joined,
            Err(_) => not_attached.push(label),
        }
    }
    Ok(Rendered {
        bytes,
        number,
        not_attached,
    })
}
