//! Bill, quote and credit note rendering.

use serde_json::{json, Value};

use crate::error::PdfError;
use crate::format::{
    apply_image_opacity, image_is_readable, parse_rich, qr_matrix, soft_wrap_long_words,
    svg_with_opacity,
};
use crate::model::{BillDoc, BillStatus, FontChoice, ImageData, ImageFormat, Look, LookPreset};

const BILL_TYP: &str = include_str!("templates/bill.typ");

pub(crate) fn look_tokens(look: &Look) -> Value {
    let accent = look.resolved_accent();
    let font = match look.resolved_font() {
        FontChoice::Sans => "sans",
        FontChoice::Serif => "serif",
    };
    match look.preset {
        LookPreset::Classic => json!({
            "style": "classic", "accent": accent, "ink": "#1f2937", "muted": "#5b6770", "line": "#c9d4e0",
            "panel": "#f4f7fb", "header_bg": "#eef3f8", "header_fg": "#1b3a5c",
            "title_size": 25.0, "title_upper": true, "title_color": accent, "title_tracking": 0.05,
            "header_panel": false, "rounded": false, "table_rule": 1.2, "row_rule": 0.45,
            "totals_style": "rules", "payment_style": "plain",
            "label_upper": true, "label_size": 7.5, "font": font, "serif": look.resolved_font() == FontChoice::Serif,
        }),
        LookPreset::Modern => json!({
            "style": "modern", "accent": accent, "ink": "#111827", "muted": "#6b7280", "line": "#e5e7eb",
            "panel": "#f8fafc", "header_bg": "#eef3fa", "header_fg": "#1b4d89",
            "title_size": 24.0, "title_upper": false, "title_color": accent, "title_tracking": 0.01,
            "header_panel": false, "rounded": true, "table_rule": 1.0, "row_rule": 0.5,
            "totals_style": "box", "payment_style": "box",
            "label_upper": true, "label_size": 7.5, "font": font, "serif": look.resolved_font() == FontChoice::Serif,
        }),
        LookPreset::Minimal => json!({
            "style": "minimal", "accent": accent, "ink": "#111827", "muted": "#6b7280", "line": "#d1d5db",
            "panel": "#ffffff", "header_bg": null, "header_fg": "#6b7280",
            "title_size": 16.0, "title_upper": true, "title_color": "#111827", "title_tracking": 0.14,
            "header_panel": false, "rounded": false, "table_rule": 0.7, "row_rule": 0.35,
            "totals_style": "plain", "payment_style": "plain",
            "label_upper": true, "label_size": 7.0, "font": font, "serif": look.resolved_font() == FontChoice::Serif,
        }),
        LookPreset::Warm => json!({
            "style": "warm", "accent": accent, "ink": "#2b2118", "muted": "#7a6a5a", "line": "#eadfd3",
            "panel": "#fbf6f0", "header_bg": "#f4e9dc", "header_fg": "#7a3518",
            "title_size": 24.0, "title_upper": false, "title_color": accent, "title_tracking": 0.01,
            "header_panel": true, "rounded": true, "table_rule": 1.0, "row_rule": 0.4,
            "totals_style": "box", "payment_style": "box",
            "label_upper": true, "label_size": 7.5, "font": font, "serif": look.resolved_font() == FontChoice::Serif,
        }),
    }
}

fn add_image(
    files: &mut Vec<(String, Vec<u8>)>,
    name: &str,
    image: &ImageData,
    opacity: f32,
) -> Option<String> {
    if !image_is_readable(image) {
        return None;
    }
    let bytes = match image.format {
        ImageFormat::Svg => svg_with_opacity(&image.bytes, opacity)?,
        _ => apply_image_opacity(image, opacity)?,
    };
    let ext = match image.format {
        ImageFormat::Svg => "svg",
        ImageFormat::Png => "png",
        ImageFormat::Jpg if opacity < 0.999 => "png",
        ImageFormat::Jpg => "jpg",
    };
    let path = format!("img/{name}.{ext}");
    files.push((path.clone(), bytes));
    Some(path)
}

fn party_json(party: &crate::model::Party) -> Value {
    json!({
        "name": party.name,
        "address": party.address,
        "tax_id": party.tax_id,
        "vat_number": party.vat_number,
        "registration_number": party.registration_number,
        "email": party.email,
        "phone": party.phone,
        "website": party.website,
        "country": party.country,
        "bank_details": party.bank_details,
    })
}

fn party_lines(party: &crate::model::Party) -> Vec<String> {
    let mut lines = Vec::new();
    for addr_line in party.address.lines() {
        if !addr_line.trim().is_empty() {
            lines.push(soft_wrap_long_words(addr_line.trim(), 18));
        }
    }
    if let Some(tax) = party.tax_id.as_deref().filter(|s| !s.trim().is_empty()) {
        lines.push(format!("Tax ID: {}", tax.trim()));
    }
    if let Some(vat) = party.vat_number.as_deref().filter(|s| !s.trim().is_empty()) {
        if party.tax_id.as_deref() != Some(vat) {
            lines.push(format!("VAT: {}", vat.trim()));
        }
    }
    if let Some(reg) = party
        .registration_number
        .as_deref()
        .filter(|s| !s.trim().is_empty())
    {
        if party.tax_id.as_deref() != Some(reg) && party.vat_number.as_deref() != Some(reg) {
            lines.push(format!("Registration: {}", reg.trim()));
        }
    }
    if let Some(email) = party.email.as_deref().filter(|s| !s.trim().is_empty()) {
        lines.push(soft_wrap_long_words(email.trim(), 18));
    }
    if let Some(phone) = party.phone.as_deref().filter(|s| !s.trim().is_empty()) {
        lines.push(phone.trim().to_string());
    }
    if let Some(website) = party.website.as_deref().filter(|s| !s.trim().is_empty()) {
        lines.push(website.trim().to_string());
    }
    lines
}

/// Build the Typst source and virtual files for a bill.
pub(crate) fn bill_document(
    doc: &BillDoc,
    look: &Look,
) -> Result<crate::engine::BuiltDoc, PdfError> {
    let mut files: Vec<(String, Vec<u8>)> = Vec::new();
    let margins = look.resolved_margins();
    let (page_w, page_h) = look.page_size.points();

    // Logo
    let mut logo_path: Option<String> = None;
    if look.show_logo {
        if let Some(logo) = &doc.logo {
            if !logo.bytes.is_empty() {
                logo_path = add_image(&mut files, "logo", logo, 1.0);
            }
        }
    }

    // Extra pictures
    let mut pictures = Vec::new();
    for (i, pic) in doc.pictures.iter().enumerate() {
        if pic.image.bytes.is_empty() {
            continue;
        }
        if let Some(path) = add_image(&mut files, &format!("pic{i}"), &pic.image, pic.opacity) {
            let dx = pic.x_mm - margins.left;
            let dy = pic.y_mm - margins.top;
            pictures.push(json!({
                "path": path,
                "x_mm": pic.x_mm,
                "y_mm": pic.y_mm,
                "dx_mm": dx,
                "dy_mm": dy,
                "width_mm": pic.width_mm,
                "height_mm": pic.height_mm,
                "every": pic.on_every_page,
            }));
        }
    }

    // Payment QR
    let qr = if look.show_qr {
        doc.payment_qr
            .as_ref()
            .and_then(|q| qr_matrix(&q.payload()))
    } else {
        None
    };
    let qr_json = match qr {
        Some(m) => serde_json::to_value(m).map_err(|e| PdfError::Invalid(e.to_string()))?,
        None => Value::Null,
    };

    // Lines (rich descriptions)
    let lines: Vec<Value> = doc
        .lines
        .iter()
        .map(|line| {
            json!({
                "description": parse_rich(&line.description),
                "note": line.note.as_ref().map(|n| parse_rich(n)),
                "quantity": line.quantity,
                "unit_price": line.unit_price,
                "amount": line.amount,
                "kind": line.kind,
            })
        })
        .collect();

    let taxes: Vec<Value> = doc
        .taxes
        .iter()
        .map(|t| {
            let base = t.label.clone().unwrap_or_else(|| doc.labels.tax.clone());
            let mut label = base;
            if let Some(rate) = t.rate.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                label = format!("{label} {rate}%");
            }
            if t.compound {
                label.push_str(" (compound)");
            }
            if let Some(taxable) = t
                .taxable
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                label = format!("{label} on {taxable}");
            }
            json!({ "label": label, "amount": t.amount })
        })
        .collect();

    let payments: Vec<Value> = doc
        .payments
        .iter()
        .map(|p| {
            json!({
                "label": p.label.clone().unwrap_or_else(|| doc.labels.paid.clone()),
                "amount": p.amount,
            })
        })
        .collect();

    let amount_paid = doc.amount_paid.as_ref().map(|p| {
        json!({
            "label": p.label.clone().unwrap_or_else(|| doc.labels.paid.clone()),
            "amount": p.amount,
        })
    });
    let balance_due = doc.balance_due.as_ref().map(|p| {
        json!({
            "label": p.label.clone().unwrap_or_else(|| doc.labels.balance_due.clone()),
            "amount": p.amount,
        })
    });
    let discount = doc.discount.as_ref().map(|d| {
        json!({
            "label": d.label.clone().unwrap_or_else(|| doc.labels.discount.clone()),
            "amount": d.amount,
        })
    });

    let stamp = doc.stamp_text().map(|text| {
        let (kind, color) = match doc.status {
            Some(BillStatus::Draft) => ("draft", "#6b7280"),
            Some(BillStatus::Sent) => ("sent", "#17a2b8"),
            Some(BillStatus::Paid) => ("paid", "#15803d"),
            Some(BillStatus::Overdue) => ("overdue", "#b91c1c"),
            Some(BillStatus::Cancelled) => ("cancelled", "#343a40"),
            Some(BillStatus::WrittenOff) => ("written_off", "#7f1d1d"),
            None => ("draft", "#6b7280"),
        };
        json!({ "kind": kind, "color": color, "text": text })
    });

    let quantity_label = doc
        .quantity_label
        .clone()
        .unwrap_or_else(|| doc.labels.quantity.clone());

    let value = json!({
        "look": {
            "theme": look_tokens(look),
            "rtl": doc.rtl,
            "width_pt": page_w,
            "height_pt": page_h,
            "margins": {
                "top": margins.top, "right": margins.right,
                "bottom": margins.bottom, "left": margins.left,
            },
            "page_numbers": look.page_numbers,
            "footer_text": look.footer_text,
            "show_qr": look.show_qr,
        },
        "doc": {
            "title": soft_wrap_long_words(&doc.title(), 24),
            "rtl": doc.rtl,
            "number_label": doc.number_label(),
            "number": soft_wrap_long_words(&doc.number, 18),
            "issue_label": doc.labels.issue_date,
            "issue_date": doc.issue_date,
            "due_label": doc.due_label(),
            "due_date": doc.due_date,
            "reference_label": doc.labels.original_invoice,
            "reference": doc.reference,
            "reason_label": doc.labels.reason,
            "reason": doc.reason.as_ref().map(|r| parse_rich(r)),
            "buyer_label": doc.buyer_label(),
            "seller": party_json(&doc.seller),
            "seller_lines": party_lines(&doc.seller),
            "buyer": party_json(&doc.buyer),
            "buyer_lines": party_lines(&doc.buyer),
            "logo": logo_path,
            "pictures": pictures,
            "project": doc.project.as_ref().map(|p| json!({
                "label": doc.labels.project,
                "name": soft_wrap_long_words(&p.name, 18),
                "code": p.code,
                "description": p.description,
                "billing_ref": p.billing_ref,
            })),
            "show_quantity": doc.show_quantity,
            "show_unit_price": doc.show_unit_price,
            "columns": {
                "description": doc.labels.description,
                "quantity": quantity_label,
                "unit_price": doc.labels.unit_price,
                "amount": doc.labels.amount,
            },
            "lines": lines,
            "no_items": doc.labels.no_items,
            "subtotal_label": doc.labels.subtotal,
            "subtotal": doc.subtotal,
            "discount": discount,
            "taxes": taxes,
            "total_label": doc.total_label(),
            "total": doc.total,
            "currency": doc.currency,
            "payments": payments,
            "amount_paid": amount_paid,
            "balance_due": balance_due,
            "payment_label": doc.labels.payment_details,
            "payment_details": doc.payment_details.as_ref().map(|p| parse_rich(p)),
            "qr": qr_json,
            "notes_label": doc.labels.notes,
            "notes": doc.notes.as_ref().map(|n| parse_rich(n)),
            "terms_label": doc.labels.terms,
            "terms": doc.terms.as_ref().map(|t| parse_rich(t)),
            "signature": doc.signature.as_ref().map(|s| json!({
                "label": if s.label.trim().is_empty() { doc.labels.signature.clone() } else { s.label.clone() },
                "name": s.name,
                "date": s.date,
                "date_label": doc.labels.date,
                "line_width_mm": s.line_width_mm,
            })),
            "stamp": stamp,
            "page_label": doc.labels.page,
            "of_label": doc.labels.of,
            "tax_label": doc.labels.tax,
            "second_tax_label": doc.labels.second_tax,
        }
    });

    let data = serde_json::to_vec(&value).map_err(|e| PdfError::Invalid(e.to_string()))?;
    files.push(("data.json".to_string(), data));
    Ok((BILL_TYP.to_string(), files))
}

pub(crate) fn render_bill_pdf(doc: &BillDoc, look: &Look) -> Result<Vec<u8>, PdfError> {
    let (source, files) = bill_document(doc, look)?;
    crate::engine::compile_pdf(source, files, look.pdfa3)
}

pub(crate) fn bill_pages_png(
    doc: &BillDoc,
    look: &Look,
    pixel_per_pt: f32,
) -> Result<Vec<Vec<u8>>, PdfError> {
    let (source, files) = bill_document(doc, look)?;
    crate::engine::compile_png_pages(source, files, pixel_per_pt)
}
