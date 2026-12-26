//! The printable purchase order PDF (old `app/utils/purchase_order_pdf.py`).

use twb_core::{Error, Reader, Result, currency_decimals};
use twb_pdf::{PageSize, ReportDoc, ReportKeyValues, ReportSection, ReportTable, ReportText};

use crate::purchase::PurchaseOrder;

/// An office setting when another area declared it; empty otherwise.
fn office_text(r: &Reader, key: &str) -> String {
    if !r.registry().settings.contains_key(key) {
        return String::new();
    }
    r.setting::<String>(key).unwrap_or_default()
}

fn line(label: &str, value: &str) -> Option<(String, String)> {
    let value = value.trim();
    if value.is_empty() {
        None
    } else {
        Some((label.to_owned(), value.to_owned()))
    }
}

fn title_case(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + &chars.as_str().to_lowercase(),
        None => String::new(),
    }
}

pub fn purchase_order_pdf(r: &Reader, order: &PurchaseOrder) -> Result<Vec<u8>> {
    let currency = order.currency_code.as_str();
    let decimals = currency_decimals(currency);
    let money = |value: twb_core::Dec4| -> Result<String> {
        Ok(format!("{} {}", value.format(decimals)?, currency))
    };
    let company = {
        let name = office_text(r, "company_name");
        if name.trim().is_empty() {
            "Time Will Bill".to_owned()
        } else {
            name
        }
    };

    let mut sections = Vec::new();

    let supplier = crate::suppliers::find(r, order.supplier_id)?;
    let mut supplier_rows = Vec::new();
    if let Some(s) = &supplier {
        for (label, value) in [
            ("Name", s.name.clone()),
            ("Contact", s.contact_person.clone().unwrap_or_default()),
            ("Email", s.email.clone().unwrap_or_default()),
            ("Phone", s.phone.clone().unwrap_or_default()),
            ("Address", s.address.clone().unwrap_or_default()),
            ("Website", s.website.clone().unwrap_or_default()),
        ] {
            if let Some(row) = line(label, &value) {
                supplier_rows.push(row);
            }
        }
    } else {
        supplier_rows.push(("Name".to_owned(), "—".to_owned()));
    }
    sections.push(ReportSection::KeyValues(ReportKeyValues {
        title: Some("Supplier".to_owned()),
        rows: supplier_rows,
        note: None,
    }));

    let mut from_rows = Vec::new();
    for (label, key) in [
        ("Name", "company_name"),
        ("Address", "company_address"),
        ("City", "company_city"),
        ("Country", "company_country"),
        ("Email", "company_email"),
        ("Phone", "company_phone"),
    ] {
        if let Some(row) = line(label, &office_text(r, key)) {
            from_rows.push(row);
        }
    }
    if !from_rows.is_empty() {
        sections.push(ReportSection::KeyValues(ReportKeyValues {
            title: Some("From".to_owned()),
            rows: from_rows,
            note: None,
        }));
    }

    let mut table = ReportTable::simple(
        &["#", "Description", "Qty", "Unit cost", "Line total"],
        order
            .items
            .iter()
            .enumerate()
            .map(|(index, item)| {
                Ok(vec![
                    (index + 1).to_string(),
                    item.description.clone(),
                    item.quantity_ordered.format(decimals)?,
                    item.unit_cost.format(decimals)?,
                    item.line_total.format(decimals)?,
                ])
            })
            .collect::<Result<Vec<_>>>()?,
    );
    table.empty_text = Some("No items in this purchase order.".to_owned());
    sections.push(ReportSection::Table(table));

    sections.push(ReportSection::KeyValues(ReportKeyValues {
        title: Some("Totals".to_owned()),
        rows: vec![
            ("Subtotal".to_owned(), money(order.subtotal)?),
            ("Tax".to_owned(), money(order.tax_amount)?),
            ("Shipping".to_owned(), money(order.shipping_cost)?),
            ("Total".to_owned(), money(order.total_amount)?),
        ],
        note: None,
    }));

    if let Some(notes) = order
        .notes
        .as_deref()
        .map(str::trim)
        .filter(|n| !n.is_empty())
    {
        sections.push(ReportSection::Text(ReportText {
            title: Some("Notes".to_owned()),
            text: notes.to_owned(),
        }));
    }

    let mut meta_left = vec![format!("Order date: {}", order.order_date)];
    if let Some(expected) = order.expected_delivery_date {
        meta_left.push(format!("Expected delivery: {expected}"));
    }
    meta_left.push(format!("Status: {}", title_case(&order.status)));
    let doc = ReportDoc {
        title: format!("Purchase Order {}", order.po_number),
        heading: Some(company),
        meta_left,
        meta_right: vec![format!("Currency: {currency}")],
        sections,
        page_size: PageSize::A4,
        accent: Some("#1e3a5f".to_owned()),
        ..ReportDoc::default()
    };
    twb_pdf::render_report(&doc).map_err(|e| Error::internal(format!("purchase order PDF: {e}")))
}
