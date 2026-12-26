//! Free-placement design rendering (old ReportLab template JSON).

use serde_json::{json, Value};

use crate::context::{bank_details, build_context};
use crate::error::PdfError;
use crate::format::{
    apply_image_opacity, barcode_bars, decode_data_uri, eval_to_value, image_is_readable,
    qr_matrix, render_template, svg_with_opacity, value_to_text,
};
use crate::model::{
    normalize_color, Design, DesignCode, DesignImage, DesignLine, DesignShape, DesignTable,
    DesignTableStyle, DesignText, Element, ImageData, ImageFormat, PaymentQr,
};

const DESIGN_TYP: &str = include_str!("templates/design.typ");

fn map_font(name: &str) -> (Vec<String>, u32, &'static str) {
    let lower = name.to_ascii_lowercase();
    let base =
        if lower.contains("times") || lower.contains("serif") && !lower.contains("sans-serif") {
            "Noto Serif"
        } else if lower.contains("courier") || lower.contains("mono") {
            "Noto Sans Mono"
        } else {
            "Noto Sans"
        };
    let weight = if lower.contains("bold") { 700 } else { 400 };
    let style = if lower.contains("italic") || lower.contains("oblique") {
        "italic"
    } else {
        "normal"
    };
    let family = vec![
        base.to_string(),
        "Noto Sans Arabic".to_string(),
        "Noto Sans Hebrew".to_string(),
        "Noto Sans Symbols 2".to_string(),
    ];
    (family, weight, style)
}

fn split_lines(text: &str) -> Vec<String> {
    text.replace("\r\n", "\n")
        .replace('\r', "\n")
        .split('\n')
        .map(|line| crate::format::soft_wrap_long_words(line, 20))
        .collect()
}

fn align_name(value: &str) -> &'static str {
    match value.trim().to_ascii_lowercase().as_str() {
        "center" => "center",
        "right" => "right",
        "justify" => "justify",
        _ => "left",
    }
}

fn resolve_image<'a>(
    design: &'a Design,
    doc: &'a crate::model::BillDoc,
    source: &str,
) -> Option<ImageData> {
    let s = source.trim();
    if s.is_empty() {
        return None;
    }
    if s.starts_with("data:") {
        return decode_data_uri(s);
    }
    if s == "logo" || s.contains("get_logo_base64") {
        return doc.logo.clone();
    }
    let base = s.rsplit(['/', '\\']).next().unwrap_or(s);
    for asset in &design.assets {
        let asset_base = asset.name.rsplit(['/', '\\']).next().unwrap_or(&asset.name);
        if asset.name == s || asset_base == base || asset.name == base {
            return Some(asset.image.clone());
        }
    }
    for pic in &doc.pictures {
        if !pic.name.is_empty() && (pic.name == s || pic.name == base) {
            return Some(pic.image.clone());
        }
    }
    None
}

fn add_image_file(
    files: &mut Vec<(String, Vec<u8>)>,
    index: usize,
    image: &ImageData,
    opacity: f32,
) -> Option<String> {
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
    let path = format!("img/d{index}.{ext}");
    files.push((path.clone(), bytes));
    Some(path)
}

fn epc_payload_from_bill(doc: &crate::model::BillDoc) -> Option<String> {
    let (name, iban, bic) = bank_details(doc);
    if iban.is_empty() {
        return None;
    }
    let amount = doc.total.replace([' ', '\u{00a0}', '\u{202f}'], "");
    let epc = PaymentQr::Epc {
        name,
        iban,
        bic,
        amount,
        remittance: doc.number.clone(),
    };
    Some(epc.payload())
}

fn text_element(e: &DesignText, ctx: &Value) -> Value {
    let style = e.style.resolved();
    let rendered = render_template(&e.text, ctx);
    let (family, weight, variant) = map_font(&style.font);
    let opacity = e.opacity.unwrap_or(style.opacity).clamp(0.0, 1.0);
    json!({
        "kind": "text",
        "x": e.x, "y": e.y, "w": e.width, "h": e.height, "rot": e.rotation,
        "lines": split_lines(&rendered),
        "font": family,
        "weight": weight,
        "style": variant,
        "size": style.size,
        "color": style.color,
        "align": style.align,
        "valign": style.vertical_align,
        "opacity": opacity,
    })
}

fn image_element(
    e: &DesignImage,
    index: usize,
    design: &Design,
    doc: &crate::model::BillDoc,
    ctx: &Value,
    files: &mut Vec<(String, Vec<u8>)>,
) -> Option<Value> {
    let source = render_template(&e.source, ctx);
    let image = resolve_image(design, doc, &source)?;
    if !image_is_readable(&image) {
        return None;
    }
    let opacity = e.opacity.unwrap_or(1.0).clamp(0.0, 1.0);
    let path = add_image_file(files, index, &image, opacity)?;
    Some(json!({
        "kind": "image",
        "x": e.x, "y": e.y, "w": e.width, "h": e.height, "rot": e.rotation,
        "path": path,
        "fit": if e.decorative { "stretch" } else { "contain" },
    }))
}

fn shape_colors(
    style: &crate::model::DesignShapeStyle,
    fill: &Option<String>,
    stroke: &Option<String>,
    sw: &Option<f32>,
) -> (Option<String>, Option<String>, f32) {
    let fill_raw = style.fill.clone().or_else(|| fill.clone());
    let fill_color = fill_raw.as_deref().and_then(normalize_color);
    let stroke_raw = style.stroke.clone().or_else(|| stroke.clone());
    let stroke_color = match stroke_raw.as_deref() {
        None => Some("#000000".to_string()),
        Some(s) => normalize_color(s),
    };
    let width = style.stroke_width.or(*sw).unwrap_or(1.0).max(0.0);
    (fill_color, stroke_color, width)
}

fn rect_element(e: &DesignShape) -> Value {
    let (fill, stroke, sw) = shape_colors(&e.style, &e.fill, &e.stroke, &e.stroke_width);
    let opacity = e.opacity.or(e.style.opacity).unwrap_or(1.0).clamp(0.0, 1.0);
    json!({
        "kind": "rect",
        "x": e.x, "y": e.y, "w": e.width, "h": e.height, "rot": e.rotation,
        "fill": fill, "stroke": stroke, "sw": sw, "opacity": opacity,
    })
}

fn circle_element(e: &DesignShape) -> Value {
    let (fill, stroke, sw) = shape_colors(&e.style, &e.fill, &e.stroke, &e.stroke_width);
    let opacity = e.opacity.or(e.style.opacity).unwrap_or(1.0).clamp(0.0, 1.0);
    let diameter = if e.width > 0.0 { e.width } else { 100.0 };
    json!({
        "kind": "circle",
        "x": e.x, "y": e.y, "w": diameter, "rot": e.rotation,
        "fill": fill, "stroke": stroke, "sw": sw, "opacity": opacity,
    })
}

fn line_element(e: &DesignLine) -> Value {
    let (_, stroke, sw) = shape_colors(&e.style, &None, &e.stroke, &e.stroke_width);
    let opacity = e.opacity.or(e.style.opacity).unwrap_or(1.0).clamp(0.0, 1.0);
    json!({
        "kind": "line",
        "x": e.x, "y": e.y, "w": e.width, "h": 0.0, "rot": e.rotation,
        "stroke": stroke.unwrap_or_else(|| "#000000".into()), "sw": sw, "opacity": opacity,
    })
}

fn code_payload(e: &DesignCode, ctx: &Value, doc: &crate::model::BillDoc) -> String {
    if e.is_epc() {
        if let Some(payload) = epc_payload_from_bill(doc) {
            return payload;
        }
    }
    for key in [&e.value, &e.text, &e.data_field] {
        if let Some(raw) = key.as_deref() {
            if !raw.trim().is_empty() {
                return render_template(raw, ctx).trim().to_string();
            }
        }
    }
    String::new()
}

fn qr_element(e: &DesignCode, ctx: &Value, doc: &crate::model::BillDoc) -> Option<Value> {
    let payload = code_payload(e, ctx, doc);
    let matrix = qr_matrix(&payload)?;
    let w = if e.width > 0.0 { e.width } else { 80.0 };
    let h = if e.height > 0.0 { e.height } else { w };
    let opacity = e.opacity.unwrap_or(1.0).clamp(0.0, 1.0);
    Some(json!({
        "kind": "qr",
        "x": e.x, "y": e.y, "w": w, "h": h, "rot": e.rotation,
        "matrix": matrix, "opacity": opacity,
    }))
}

fn barcode_element(e: &DesignCode, ctx: &Value, doc: &crate::model::BillDoc) -> Option<Value> {
    let payload = code_payload(e, ctx, doc);
    let bars = barcode_bars(&payload)?;
    let w = if e.width > 0.0 { e.width } else { 200.0 };
    let h = if e.height > 0.0 { e.height } else { 50.0 };
    let opacity = e.opacity.unwrap_or(1.0).clamp(0.0, 1.0);
    Some(json!({
        "kind": "barcode",
        "x": e.x, "y": e.y, "w": w, "h": h, "rot": e.rotation,
        "bars": bars, "opacity": opacity,
    }))
}

fn scaled_col_widths(table: &DesignTable, page_w: f32, margin_right_pt: f32) -> (Vec<f32>, f32) {
    let mut raw: Vec<f32> = table
        .columns
        .iter()
        .map(|c| if c.width > 0.0 { c.width } else { 100.0 })
        .collect();
    if raw.is_empty() {
        return (Vec::new(), 0.0);
    }
    let mut sum: f32 = raw.iter().sum();
    if sum <= 0.0 {
        raw = vec![100.0; table.columns.len()];
        sum = raw.iter().sum();
    }
    let remaining = (page_w - table.x - margin_right_pt).max(10.0);
    let tw = if table.width > 0.0 {
        table.width
    } else {
        remaining
    };
    let max_width = tw.min(remaining).max(10.0);
    let target = max_width;
    if (sum - target).abs() > 0.01 {
        let scale = target / sum;
        raw = raw.iter().map(|w| w * scale).collect();
    }
    raw = raw.into_iter().map(|w| w.max(10.0)).collect();
    let sum2: f32 = raw.iter().sum();
    if sum2 > target + 0.01 {
        let scale2 = target / sum2;
        raw = raw.iter().map(|w| w * scale2).collect();
    }
    let total: f32 = raw.iter().sum();
    (raw, total)
}

fn table_element(e: &DesignTable, ctx: &mut Value, page_w: f32, margin_right_pt: f32) -> Value {
    let style: DesignTableStyle = e.style.resolved();
    let border_w = match style.border_width {
        Some(w) if w > 0.0 => w,
        _ => 0.5,
    };

    let headers: Vec<Vec<String>> = e
        .columns
        .iter()
        .map(|c| split_lines(&render_template(&c.header, ctx)))
        .collect();

    let data_value = if e.data.trim().is_empty() {
        Value::Array(Vec::new())
    } else {
        eval_to_value(&e.data, ctx).unwrap_or(Value::Null)
    };
    let items: Vec<Value> = match data_value {
        Value::Array(items) => items,
        Value::Object(_) => vec![data_value],
        _ => Vec::new(),
    };

    let mut rows: Vec<Vec<Vec<String>>> = Vec::new();
    for item in &items {
        if let Value::Object(map) = ctx {
            map.insert("item".to_string(), item.clone());
            map.insert("expense".to_string(), item.clone());
        }
        let mut row = Vec::with_capacity(e.columns.len());
        for col in &e.columns {
            let field = col.field.as_str();
            let text = match e.row_template.get(field) {
                Some(tpl) if !tpl.trim().is_empty() => render_template(tpl, ctx),
                _ => item.get(field).map(value_to_text).unwrap_or_default(),
            };
            row.push(split_lines(&text));
        }
        rows.push(row);
    }
    if let Value::Object(map) = ctx {
        map.remove("item");
        map.remove("expense");
    }
    if !e.data.trim().is_empty() && items.is_empty() && !e.columns.is_empty() {
        let mut row = vec![split_lines("No data")];
        for _ in 1..e.columns.len() {
            row.push(split_lines(""));
        }
        rows.push(row);
    }

    let (widths, total_width) = scaled_col_widths(e, page_w, margin_right_pt);
    let fracs: Vec<f32> = if total_width > 0.0 {
        widths.iter().map(|w| w / total_width).collect()
    } else {
        Vec::new()
    };
    let col_align: Vec<&str> = e.columns.iter().map(|c| align_name(&c.align)).collect();
    let col_justify: Vec<bool> = col_align.iter().map(|a| *a == "justify").collect();

    let header_font = map_font(style.header_font.as_deref().unwrap_or("Helvetica-Bold"));
    let row_font = map_font(style.row_font.as_deref().unwrap_or("Helvetica"));
    let header_size = style.header_font_size.unwrap_or(12.0).clamp(4.0, 200.0);
    let row_size = style.row_font_size.unwrap_or(10.0).clamp(4.0, 200.0);
    let opacity = e.opacity.or(style.opacity).unwrap_or(1.0).clamp(0.0, 1.0);

    json!({
        "kind": "table",
        "x": e.x, "y": e.y, "w": total_width, "rot": e.rotation,
        "fracs": fracs,
        "headers": headers,
        "rows": rows,
        "col_align": col_align,
        "col_justify": col_justify,
        "style": {
            "header_bg": style.header_background,
            "header_text": style.header_text_color,
            "row_bg": style.row_background,
            "row_text": style.row_text_color,
            "border": style.border_color,
            "border_w": border_w,
            "alt_bg": style.alt_row_background,
            "header_font": { "font": header_font.0, "weight": header_font.1, "style": header_font.2, "size": header_size },
            "row_font": { "font": row_font.0, "weight": row_font.1, "style": row_font.2, "size": row_size },
        },
        "opacity": opacity,
    })
}

/// Build the Typst source and virtual files for a design.
pub(crate) fn design_document(
    design: &Design,
    doc: &crate::model::BillDoc,
) -> Result<(String, Vec<(String, Vec<u8>)>), PdfError> {
    let mut files: Vec<(String, Vec<u8>)> = Vec::new();
    let mut ctx = build_context(doc);
    let page_size = crate::model::PageSize::from_name(&design.page.size);
    let (page_w, page_h) = page_size.points();
    let margin_right_pt = design.page.margin.right * 72.0 / 25.4;

    let mut elements: Vec<Value> = Vec::new();
    for (index, element) in design.elements.iter().enumerate() {
        match element {
            Element::Text(e) => {
                if e.hidden {
                    continue;
                }
                elements.push(text_element(e, &ctx));
            }
            Element::Image(e) => {
                if e.hidden {
                    continue;
                }
                if let Some(v) = image_element(e, index, design, doc, &ctx, &mut files) {
                    elements.push(v);
                }
            }
            Element::Rectangle(e) => {
                if e.hidden {
                    continue;
                }
                elements.push(rect_element(e));
            }
            Element::Circle(e) => {
                if e.hidden {
                    continue;
                }
                elements.push(circle_element(e));
            }
            Element::Line(e) => {
                if e.hidden {
                    continue;
                }
                elements.push(line_element(e));
            }
            Element::Spacer(e) => {
                let _ = e;
            }
            Element::QrCode(e) => {
                if e.hidden {
                    continue;
                }
                if let Some(v) = qr_element(e, &ctx, doc) {
                    elements.push(v);
                }
            }
            Element::Barcode(e) => {
                if e.hidden {
                    continue;
                }
                if let Some(v) = barcode_element(e, &ctx, doc) {
                    elements.push(v);
                }
            }
            Element::Table(e) => {
                if e.hidden {
                    continue;
                }
                elements.push(table_element(e, &mut ctx, page_w, margin_right_pt));
            }
        }
    }

    let data = json!({
        "page": {
            "w": page_w,
            "h": page_h,
            "margin": {
                "top": design.page.margin.top,
                "right": design.page.margin.right,
                "bottom": design.page.margin.bottom,
                "left": design.page.margin.left,
            },
        },
        "elements": elements,
    });
    files.push((
        "data.json".to_string(),
        serde_json::to_vec(&data).map_err(|e| PdfError::Invalid(e.to_string()))?,
    ));
    Ok((DESIGN_TYP.to_string(), files))
}

pub(crate) fn render_design_pdf(
    design: &Design,
    doc: &crate::model::BillDoc,
) -> Result<Vec<u8>, PdfError> {
    let (source, files) = design_document(design, doc)?;
    crate::engine::compile_pdf(source, files, false)
}

pub(crate) fn design_pages_png(
    design: &Design,
    doc: &crate::model::BillDoc,
    pixel_per_pt: f32,
) -> Result<Vec<Vec<u8>>, PdfError> {
    let (source, files) = design_document(design, doc)?;
    crate::engine::compile_png_pages(source, files, pixel_per_pt)
}
