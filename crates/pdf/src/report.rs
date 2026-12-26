//! Report PDFs: title, meta, filters, tables with sums, bar chart, key/value forms,
//! text blocks and signature blocks.

use serde_json::{json, Value};

use crate::error::PdfError;
use crate::format::parse_rich;
use crate::model::{
    normalize_color, Align, FilterItem, Margins, ReportDoc, ReportRowKind, ReportSection,
};

const REPORT_TYP: &str = include_str!("templates/report.typ");

fn split_lines(text: &str) -> Vec<String> {
    text.replace("\r\n", "\n")
        .replace('\r', "\n")
        .split('\n')
        .map(|line| crate::format::soft_wrap_long_words(line, 24))
        .collect()
}

fn align_str(a: Align, rtl: bool) -> &'static str {
    match (a, rtl) {
        (Align::Left, false) | (Align::Right, true) => "left",
        (Align::Right, false) | (Align::Left, true) => "right",
        (Align::Center, _) => "center",
    }
}

fn filters_text(filters: &[FilterItem]) -> Option<String> {
    let parts: Vec<String> = filters
        .iter()
        .filter_map(|f| match f {
            FilterItem::Pair { label, value } => {
                if value.trim().is_empty() {
                    None
                } else {
                    Some(format!("{label}: {value}"))
                }
            }
            FilterItem::Text(t) => {
                if t.trim().is_empty() {
                    None
                } else {
                    Some(t.clone())
                }
            }
        })
        .collect();
    if parts.is_empty() {
        None
    } else {
        Some(format!("Filters: {}", parts.join(" | ")))
    }
}

fn table_json(table: &crate::model::ReportTable, content_width_pt: f32, rtl: bool) -> Value {
    let ncols = table.columns.len().max(1);
    let weights: Vec<f32> = table
        .columns
        .iter()
        .map(|c| c.weight.unwrap_or(1.0).max(0.01))
        .collect();
    let sum: f32 = weights.iter().sum::<f32>().max(0.01);
    let widths: Vec<f32> = weights.iter().map(|w| w / sum * content_width_pt).collect();
    let alignments: Vec<&str> = table
        .columns
        .iter()
        .map(|c| align_str(c.align, rtl))
        .collect();
    let headers: Vec<Vec<String>> = table
        .columns
        .iter()
        .map(|c| split_lines(&c.header))
        .collect();

    let mut row_styles: Vec<&str> = vec!["header"];
    let mut cells: Vec<Value> = Vec::new();
    let mut normal_count = 0usize;
    if table.columns.is_empty() {
        cells.push(json!({ "colspan": 1, "lines": split_lines(&table.title.clone().unwrap_or_default()), "empty": true }));
    }
    for row in &table.rows {
        match row.kind {
            ReportRowKind::Group => {
                row_styles.push("group");
                let text = row.cells.first().cloned().unwrap_or_default();
                cells.push(json!({ "colspan": ncols, "lines": split_lines(&text) }));
            }
            ReportRowKind::Normal | ReportRowKind::Total => {
                if row.kind == ReportRowKind::Total {
                    row_styles.push("subtotal");
                } else {
                    row_styles.push(if normal_count % 2 == 1 {
                        "alt"
                    } else {
                        "normal"
                    });
                    normal_count += 1;
                }
                let row_cells: Vec<Vec<String>> = (0..table.columns.len())
                    .map(|i| split_lines(row.cells.get(i).map(String::as_str).unwrap_or("")))
                    .collect();
                for cell in row_cells {
                    cells.push(json!({ "colspan": 1, "lines": cell }));
                }
            }
        }
    }
    if table.rows.is_empty() {
        if let Some(empty) = &table.empty_text {
            row_styles.push("empty");
            cells.push(json!({ "colspan": ncols, "lines": split_lines(empty), "empty": true }));
        }
    }
    let mut totals: Option<Vec<Vec<String>>> = None;
    if !table.totals.is_empty() {
        row_styles.push("totals");
        let total_cells: Vec<Vec<String>> = (0..table.columns.len())
            .map(|i| split_lines(table.totals.get(i).map(String::as_str).unwrap_or("")))
            .collect();
        totals = Some(total_cells);
    }

    json!({
        "kind": "table",
        "title": table.title,
        "widths": widths,
        "headers": headers,
        "aligns": alignments,
        "cells": cells,
        "row_styles": row_styles,
        "totals": totals,
        "ncols": ncols,
        "note": table.note,
        "highlight_totals": table.highlight_totals.unwrap_or(true),
    })
}

fn section_json(section: &ReportSection, content_width_pt: f32, rtl: bool) -> Value {
    match section {
        ReportSection::Table(t) => table_json(t, content_width_pt, rtl),
        ReportSection::BarChart(chart) => {
            let max_value = chart
                .bars
                .iter()
                .map(|b| b.value)
                .fold(f64::NEG_INFINITY, f64::max);
            let max_percent = chart.max_percent.filter(|m| *m > 0.0);
            let bars: Vec<Value> = chart
                .bars
                .iter()
                .map(|b| {
                    let pct = match max_percent {
                        Some(max) => (b.value / max as f64 * 100.0).clamp(0.0, 100.0),
                        None => {
                            if max_value > 0.0 {
                                (b.value / max_value * 100.0).clamp(0.0, 100.0)
                            } else {
                                0.0
                            }
                        }
                    };
                    json!({
                        "label": crate::format::soft_wrap_long_words(&b.label, 28),
                        "value_text": b.value_text,
                        "pct": pct,
                    })
                })
                .collect();
            json!({
                "kind": "chart",
                "title": chart.title,
                "bars": bars,
                "empty_text": chart.empty_text,
            })
        }
        ReportSection::KeyValues(kv) => json!({
            "kind": "keyvalues",
            "title": kv.title,
            "rows": kv.rows.iter().map(|(k, v)| json!({
                "label": split_lines(k),
                "value": split_lines(v),
            })).collect::<Vec<_>>(),
            "note": kv.note,
        }),
        ReportSection::Text(t) => json!({
            "kind": "text",
            "title": t.title,
            "rich": parse_rich(&t.text),
        }),
        ReportSection::Signature(sig) => json!({
            "kind": "signature",
            "title": sig.title,
            "columns": sig.columns.iter().map(|c| json!({
                "title": c.title,
                "lines": c.lines.iter().map(|l| split_lines(l)).collect::<Vec<_>>(),
            })).collect::<Vec<_>>(),
        }),
    }
}

pub(crate) fn report_document(
    doc: &ReportDoc,
) -> Result<(String, Vec<(String, Vec<u8>)>), PdfError> {
    let margins: Margins = doc.margins_mm.unwrap_or(Margins::all(15.0));
    let (mut page_w, mut page_h) = doc.page_size.points();
    if doc.landscape {
        std::mem::swap(&mut page_w, &mut page_h);
    }
    let content_width = (page_w - (margins.left + margins.right) * 72.0 / 25.4).max(50.0);
    let accent = doc
        .accent
        .as_deref()
        .and_then(|c| normalize_color(c))
        .unwrap_or_else(|| "#1e3a5f".to_string());
    let sections: Vec<Value> = doc
        .sections
        .iter()
        .map(|s| section_json(s, content_width, doc.rtl))
        .collect();
    let footer_text = if doc.footer_text.is_some() {
        doc.footer_text.clone()
    } else if doc.watermark {
        Some("Generated with Time Will Bill".to_string())
    } else {
        None
    };
    let value = json!({
        "title": doc.title,
        "subtitle": doc.subtitle,
        "heading": doc.heading,
        "meta_left": doc.meta_left,
        "meta_right": doc.meta_right,
        "filters": filters_text(&doc.filters),
        "sections": sections,
        "page_w": page_w,
        "page_h": page_h,
        "margins": { "top": margins.top, "right": margins.right, "bottom": margins.bottom, "left": margins.left },
        "page_numbers": doc.page_numbers,
        "rtl": doc.rtl,
        "footer_text": footer_text,
        "accent": accent,
    });
    let files = vec![(
        "data.json".to_string(),
        serde_json::to_vec(&value).map_err(|e| PdfError::Invalid(e.to_string()))?,
    )];
    Ok((REPORT_TYP.to_string(), files))
}

pub(crate) fn render_report_pdf(doc: &ReportDoc) -> Result<Vec<u8>, PdfError> {
    let (source, files) = report_document(doc)?;
    crate::engine::compile_pdf(source, files, false)
}

pub(crate) fn report_pages_png(
    doc: &ReportDoc,
    pixel_per_pt: f32,
) -> Result<Vec<Vec<u8>>, PdfError> {
    let (source, files) = report_document(doc)?;
    crate::engine::compile_png_pages(source, files, pixel_per_pt)
}
