//! The default free-placement design and the checks on a design before it is saved.

use serde_json::{Map, Value, json};
use twb_core::{Error, Result};

use crate::store::{page_dimensions_mm, page_dimensions_points};

pub const ELEMENT_TYPES: [&str; 9] = [
    "text",
    "image",
    "rectangle",
    "circle",
    "line",
    "table",
    "spacer",
    "qr_code",
    "barcode",
];
pub const TEXT_ALIGNS: [&str; 4] = ["left", "center", "right", "justify"];

#[allow(clippy::too_many_arguments)]
fn text(
    x: f64,
    y: f64,
    text: &str,
    width: f64,
    font: &str,
    size: f64,
    color: &str,
    align: &str,
) -> Value {
    json!({
        "type": "text",
        "x": x,
        "y": y,
        "text": text,
        "width": width,
        "style": {"font": font, "size": size, "color": color, "align": align}
    })
}

/// A default clean and simple design (old `get_default_template`, first_layout=False).
pub fn default_template(page_size: &str) -> Value {
    let (page_width_pt, page_height_pt) = page_dimensions_points(page_size);
    let margin_mm = 20.0;
    let margin_pt = margin_mm / 25.4 * 72.0;
    let usable_width = page_width_pt - margin_pt * 2.0;

    let header_y = margin_pt;
    let client_y = header_y + 145.0;
    let table_y = client_y + 110.0;
    let totals_y = table_y + 120.0;
    let footer_y = totals_y + 60.0;

    let mut elements: Vec<Value> = Vec::new();
    elements.push(text(
        margin_pt,
        header_y + 10.0,
        "INVOICE",
        300.0,
        "Helvetica-Bold",
        28.0,
        "#000000",
        "left",
    ));
    elements.push(text(
        margin_pt,
        header_y + 50.0,
        "{{ settings.company_name if settings.company_name else 'Your Company Name' }}",
        300.0,
        "Helvetica-Bold",
        12.0,
        "#000000",
        "left",
    ));
    elements.push(text(
        margin_pt,
        header_y + 70.0,
        "{{ settings.company_address if settings.company_address else '' }}",
        300.0,
        "Helvetica",
        10.0,
        "#000000",
        "left",
    ));

    let details_x = page_width_pt - margin_pt - 200.0;
    let detail_items = [
        (
            "Invoice #:",
            "{{ invoice.display_number }}",
            header_y + 30.0,
        ),
        (
            "Date:",
            "{{ format_date(invoice.issue_date) if invoice.issue_date else 'N/A' }}",
            header_y + 50.0,
        ),
        (
            "Due Date:",
            "{{ format_date(invoice.due_date) if invoice.due_date else 'N/A' }}",
            header_y + 70.0,
        ),
    ];
    for (label, value, y) in detail_items {
        elements.push(text(
            details_x,
            y,
            label,
            80.0,
            "Helvetica-Bold",
            9.0,
            "#000000",
            "right",
        ));
        elements.push(text(
            details_x + 90.0,
            y,
            value,
            110.0,
            "Helvetica",
            9.0,
            "#000000",
            "left",
        ));
    }

    elements.push(text(
        margin_pt,
        client_y,
        "Bill To:",
        300.0,
        "Helvetica-Bold",
        10.0,
        "#000000",
        "left",
    ));
    elements.push(text(
        margin_pt,
        client_y + 20.0,
        "{{ invoice.client_name if invoice.client_name else 'Client Name' }}",
        300.0,
        "Helvetica",
        10.0,
        "#000000",
        "left",
    ));
    elements.push(text(
        margin_pt,
        client_y + 40.0,
        "{{ invoice.client_address if invoice.client_address else '' }}",
        300.0,
        "Helvetica",
        10.0,
        "#000000",
        "left",
    ));

    elements.push(json!({
        "type": "table",
        "x": margin_pt,
        "y": table_y,
        "width": usable_width,
        "columns": [
            {"header": "Description", "width": 250, "field": "description", "align": "left"},
            {"header": "Qty", "width": 70, "field": "quantity", "align": "center"},
            {"header": "Unit Price", "width": 110, "field": "unit_price", "align": "right"},
            {"header": "Total", "width": 110, "field": "total_amount", "align": "right"}
        ],
        "data": "{{ invoice.all_line_items }}",
        "row_template": {
            "description": "{{ item.description }}",
            "quantity": "{{ item.quantity }}",
            "unit_price": "{{ format_money(item.unit_price) }}",
            "total_amount": "{{ format_money(item.total_amount) }}"
        },
        "style": {
            "headerBackground": "#f8f9fa",
            "headerTextColor": "#000000",
            "rowBackground": "#ffffff",
            "rowTextColor": "#000000"
        }
    }));

    let totals_x = page_width_pt - margin_pt - 200.0;
    let total_items = [
        (
            "Subtotal:",
            "{{ format_money(invoice.subtotal) if invoice.subtotal else '0.00' }}",
            totals_y,
        ),
        (
            "Tax:",
            "{{ format_money(invoice.tax_amount) if invoice.tax_amount else '0.00' }}",
            totals_y + 20.0,
        ),
        (
            "Total:",
            "{{ format_money(invoice.total_amount) if invoice.total_amount else '0.00' }}",
            totals_y + 45.0,
        ),
    ];
    for (label, value, y) in total_items {
        let is_total = label.contains("Total:");
        let font = if is_total {
            "Helvetica-Bold"
        } else {
            "Helvetica"
        };
        let size = if is_total { 11.0 } else { 10.0 };
        elements.push(text(
            totals_x, y, label, 100.0, font, size, "#000000", "right",
        ));
        elements.push(text(
            totals_x + 110.0,
            y,
            value,
            90.0,
            font,
            size,
            "#000000",
            "right",
        ));
    }

    if footer_y + 40.0 < page_height_pt - margin_pt {
        elements.push(text(
            margin_pt,
            footer_y,
            "{{ invoice.notes if invoice.notes else 'Thank you for your business!' }}",
            usable_width,
            "Helvetica",
            9.0,
            "#666666",
            "left",
        ));
    }

    json!({
        "page": {
            "size": page_size,
            "margin": {"top": 20, "right": 20, "bottom": 20, "left": 20}
        },
        "elements": elements,
        "styles": {
            "default": {"font": "Helvetica", "size": 10, "color": "#000000"},
            "heading": {"font": "Helvetica-Bold", "size": 18, "color": "#000000"},
            "normal": {"font": "Helvetica", "size": 10, "color": "#000000"}
        }
    })
}

pub fn default_template_json(page_size: &str) -> Result<String> {
    serde_json::to_string(&default_template(page_size)).map_err(Error::internal)
}

/// Checks a design value (old `validate_template_json`).
pub fn validate_template_json(value: &Value) -> Result<()> {
    let invalid = |message: &str| Error::field("template_json", message);
    let Some(obj) = value.as_object() else {
        return Err(invalid("Template must be a JSON object"));
    };
    let Some(page) = obj.get("page") else {
        return Err(invalid("Template must contain 'page' configuration"));
    };
    let Some(page) = page.as_object() else {
        return Err(invalid("Page configuration must be an object"));
    };
    let Some(size) = page.get("size").and_then(Value::as_str) else {
        return Err(invalid("Page must specify 'size'"));
    };
    if !crate::store::is_page_size(size) {
        return Err(invalid(&format!("Invalid page size: {size}")));
    }
    let Some(elements) = obj.get("elements") else {
        return Err(invalid("Template must contain 'elements' array"));
    };
    let Some(elements) = elements.as_array() else {
        return Err(invalid("Elements must be an array"));
    };
    for (idx, element) in elements.iter().enumerate() {
        let Some(element) = element.as_object() else {
            return Err(invalid(&format!("Element {idx} must be an object")));
        };
        let Some(kind) = element.get("type").and_then(Value::as_str) else {
            return Err(invalid(&format!("Element {idx} must specify 'type'")));
        };
        if !ELEMENT_TYPES.contains(&kind) {
            return Err(invalid(&format!("Element {idx} has invalid type: {kind}")));
        }
        match kind {
            "text" if !element.get("text").is_some_and(Value::is_string) => {
                return Err(invalid(&format!("Text element {idx} must specify 'text'")));
            }
            "image" if !element.get("source").is_some_and(Value::is_string) => {
                return Err(invalid(&format!(
                    "Image element {idx} must specify 'source'"
                )));
            }
            "table" if !element.get("columns").is_some_and(Value::is_array) => {
                return Err(invalid(&format!(
                    "Table element {idx} must specify 'columns'"
                )));
            }
            _ => {}
        }
    }
    Ok(())
}

/// Parses a design, fixes its page size and dimensions, and checks it.
/// Old admin save added `page.size`, `page.width` and `page.height` in millimetres.
pub fn normalize_template_json(page_size: &str, text: &str) -> Result<String> {
    let mut value: Value = serde_json::from_str(text).map_err(|_| {
        Error::field(
            "template_json",
            "Invalid template JSON format. Please try again.",
        )
    })?;
    let Some(obj) = value.as_object_mut() else {
        return Err(Error::field(
            "template_json",
            "Template must be a JSON object",
        ));
    };
    let (w, h) = page_dimensions_mm(page_size);
    let page: &mut Map<String, Value> = match obj.get_mut("page") {
        Some(Value::Object(page)) => page,
        Some(_) => {
            return Err(Error::field(
                "template_json",
                "Page configuration must be an object",
            ));
        }
        None => {
            obj.insert("page".to_owned(), json!({}));
            obj.get_mut("page")
                .and_then(Value::as_object_mut)
                .ok_or_else(|| {
                    Error::field("template_json", "Page configuration must be an object")
                })?
        }
    };
    page.insert("size".to_owned(), json!(page_size));
    page.insert("width".to_owned(), json!(w));
    page.insert("height".to_owned(), json!(h));
    if !page.get("margin").is_some_and(Value::is_object) {
        page.insert(
            "margin".to_owned(),
            json!({"top": 20, "right": 20, "bottom": 20, "left": 20}),
        );
    }
    validate_template_json(&value)?;
    serde_json::to_string(&value).map_err(Error::internal)
}
