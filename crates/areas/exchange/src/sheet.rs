//! Reading an uploaded CSV or Excel file into a header row and text rows.

use std::collections::HashMap;
use std::io::{Cursor, Read};

use chrono::{Duration, NaiveDate, NaiveDateTime, NaiveTime};
use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};
use twb_core::{Error, Result};

/// A parsed sheet: the headings of the first row and the remaining non-empty rows.
#[derive(Debug, Clone)]
pub struct Sheet {
    pub headers: Vec<String>,
    pub rows: Vec<Vec<String>>,
}

/// Reads a CSV (UTF-8 or Latin-1) or an XLSX file.
pub fn read_file(name: &str, bytes: &[u8]) -> Result<Sheet> {
    let lower = name.to_ascii_lowercase();
    if lower.ends_with(".csv") || lower.ends_with(".txt") {
        let text = decode_text(bytes);
        let table = parse_csv(&text, sniff_delimiter(&text));
        table_to_sheet(table)
    } else if lower.ends_with(".xlsx") || lower.ends_with(".xlsm") {
        parse_xlsx(bytes)
    } else {
        Err(Error::field("file", "Choose a CSV or Excel (.xlsx) file."))
    }
}

fn decode_text(bytes: &[u8]) -> String {
    let trimmed = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    match std::str::from_utf8(trimmed) {
        Ok(text) => text.to_owned(),
        Err(_) => trimmed.iter().map(|b| char::from(*b)).collect(),
    }
}

fn sniff_delimiter(text: &str) -> char {
    let line = text
        .lines()
        .find(|l| !l.trim().is_empty())
        .unwrap_or("")
        .to_owned();
    let mut best = (',', 0usize);
    for d in [',', ';', '\t', '|'] {
        let n = line.matches(d).count();
        if n > best.1 {
            best = (d, n);
        }
    }
    best.0
}

/// Quoted CSV fields, commas, newlines inside quotes, doubled quotes.
pub fn parse_csv(text: &str, delimiter: char) -> Vec<Vec<String>> {
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut row: Vec<String> = Vec::new();
    let mut field = String::new();
    let mut in_quotes = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if in_quotes {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    field.push('"');
                } else {
                    in_quotes = false;
                }
            } else {
                field.push(c);
            }
        } else if c == '"' {
            in_quotes = true;
        } else if c == delimiter {
            row.push(std::mem::take(&mut field));
        } else if c == '\n' {
            row.push(std::mem::take(&mut field));
            if !(row.len() == 1 && row[0].trim().is_empty()) {
                rows.push(std::mem::take(&mut row));
            } else {
                row.clear();
            }
        } else if c != '\r' {
            field.push(c);
        }
    }
    if !field.is_empty() || !row.is_empty() {
        row.push(field);
        rows.push(row);
    }
    rows
}

fn table_to_sheet(table: Vec<Vec<String>>) -> Result<Sheet> {
    let mut iter = table.into_iter();
    let headers: Vec<String> = iter
        .next()
        .unwrap_or_default()
        .into_iter()
        .map(|h| h.trim().to_owned())
        .collect();
    if headers.iter().all(|h| h.is_empty()) {
        return Err(Error::field("file", "The file has no heading row."));
    }
    let rows = iter
        .map(|mut r| {
            r.resize(headers.len(), String::new());
            r.truncate(headers.len());
            r
        })
        .filter(|r| r.iter().any(|c| !c.trim().is_empty()))
        .collect();
    Ok(Sheet { headers, rows })
}

// ---------------------------------------------------------------------------
// Small XLSX reader: zip + xml of the first sheet.
// ---------------------------------------------------------------------------

fn zip_file(bytes: &[u8], name: &str) -> Option<Vec<u8>> {
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).ok()?;
    let mut file = archive.by_name(name).ok()?;
    let mut out = Vec::new();
    file.read_to_end(&mut out).ok()?;
    Some(out)
}

fn attr(tag: &BytesStart<'_>, key: &[u8]) -> Option<String> {
    tag.attributes().flatten().find_map(|a| {
        if a.key.as_ref() == key {
            a.unescape_value().ok().map(|v| v.into_owned())
        } else {
            None
        }
    })
}

fn element_text(xml: &str, tag_name: &str) -> String {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(false);
    let mut inside = false;
    let mut out = String::new();
    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) if local(e.name().as_ref()) == tag_name => inside = true,
            Ok(Event::End(e)) if local(e.name().as_ref()) == tag_name => inside = false,
            Ok(Event::Text(e)) if inside => {
                if let Ok(t) = e.decode() {
                    out.push_str(&t);
                }
            }
            Ok(Event::GeneralRef(e)) if inside => {
                if let Ok(t) = e.decode() {
                    out.push_str(&t);
                }
            }
            Ok(Event::CData(e)) if inside => {
                if let Ok(t) = e.decode() {
                    out.push_str(&t);
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    out
}

fn local(name: &[u8]) -> &str {
    let text = std::str::from_utf8(name).unwrap_or("");
    text.rsplit_once(':').map(|(_, l)| l).unwrap_or(text)
}

fn text_events(xml: &str, mut on_text: impl FnMut(&str)) {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(false);
    loop {
        match reader.read_event() {
            Ok(Event::Text(e)) => {
                if let Ok(t) = e.decode() {
                    on_text(&t);
                }
            }
            Ok(Event::GeneralRef(e)) => {
                if let Ok(t) = e.decode() {
                    on_text(&t);
                }
            }
            Ok(Event::CData(e)) => {
                if let Ok(t) = e.decode() {
                    on_text(&t);
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
}

fn path_from_rels(xml: &str, wanted_id: &str) -> Option<String> {
    let mut reader = Reader::from_str(xml);
    loop {
        match reader.read_event() {
            Ok(Event::Empty(e)) | Ok(Event::Start(e)) => {
                if local(e.name().as_ref()) == "Relationship"
                    && attr(&e, b"Id").as_deref() == Some(wanted_id)
                {
                    return attr(&e, b"Target");
                }
            }
            Ok(Event::Eof) | Err(_) => return None,
            _ => {}
        }
    }
}

fn first_sheet_path(bytes: &[u8]) -> String {
    let workbook = zip_file(bytes, "xl/workbook.xml")
        .map(|b| String::from_utf8_lossy(&b).into_owned())
        .unwrap_or_default();
    let mut reader = Reader::from_str(&workbook);
    let mut rel_id: Option<String> = None;
    loop {
        match reader.read_event() {
            Ok(Event::Empty(e)) | Ok(Event::Start(e)) => {
                if local(e.name().as_ref()) == "sheet"
                    && let Some(id) = attr(&e, b"r:id")
                {
                    rel_id = Some(id);
                    break;
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    if let Some(id) = rel_id
        && let Some(rels) = zip_file(bytes, "xl/_rels/workbook.xml.rels")
    {
        let rels_text = String::from_utf8_lossy(&rels);
        if let Some(target) = path_from_rels(&rels_text, &id) {
            let clean = target.trim_start_matches('/').to_owned();
            return if clean.starts_with("xl/") {
                clean
            } else {
                format!("xl/{clean}")
            };
        }
    }
    "xl/worksheets/sheet1.xml".to_owned()
}

fn shared_strings(bytes: &[u8]) -> Vec<String> {
    let Some(raw) = zip_file(bytes, "xl/sharedStrings.xml") else {
        return Vec::new();
    };
    let xml = String::from_utf8_lossy(&raw).into_owned();
    let mut reader = Reader::from_str(&xml);
    let mut out = Vec::new();
    let mut in_si = false;
    let mut current = String::new();
    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) if local(e.name().as_ref()) == "si" => {
                in_si = true;
                current.clear();
            }
            Ok(Event::End(e)) if local(e.name().as_ref()) == "si" => {
                in_si = false;
                out.push(std::mem::take(&mut current));
            }
            Ok(Event::Text(e)) if in_si => {
                if let Ok(t) = e.decode() {
                    current.push_str(&t);
                }
            }
            Ok(Event::GeneralRef(e)) if in_si => {
                if let Ok(t) = e.decode() {
                    current.push_str(&t);
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    out
}

/// The cell styles that are dates, by index of `cellXfs`.
fn date_styles(bytes: &[u8]) -> Vec<bool> {
    let Some(raw) = zip_file(bytes, "xl/styles.xml") else {
        return Vec::new();
    };
    let xml = String::from_utf8_lossy(&raw).into_owned();
    let mut custom: HashMap<i64, String> = HashMap::new();
    let mut reader = Reader::from_str(&xml);
    loop {
        match reader.read_event() {
            Ok(Event::Empty(e)) | Ok(Event::Start(e)) => {
                if local(e.name().as_ref()) == "numFmt"
                    && let (Some(id), Some(code)) = (attr(&e, b"numFmtId"), attr(&e, b"formatCode"))
                    && let Ok(n) = id.parse::<i64>()
                {
                    custom.insert(n, code);
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    let is_date = |id: i64| -> bool {
        if matches!(id, 14..=22 | 27..=36 | 45..=47 | 50..=58) {
            return true;
        }
        custom.get(&id).is_some_and(|c| {
            let lower = c.to_ascii_lowercase();
            lower.contains('y')
                || lower.contains('d')
                || (lower.contains('m') && lower.contains(':'))
        })
    };
    let mut out = Vec::new();
    let mut in_xfs = false;
    let mut reader = Reader::from_str(&xml);
    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) if local(e.name().as_ref()) == "cellXfs" => in_xfs = true,
            Ok(Event::End(e)) if local(e.name().as_ref()) == "cellXfs" => in_xfs = false,
            Ok(Event::Empty(e)) | Ok(Event::Start(e))
                if in_xfs && local(e.name().as_ref()) == "xf" =>
            {
                let id = attr(&e, b"numFmtId")
                    .and_then(|s| s.parse::<i64>().ok())
                    .unwrap_or(0);
                out.push(is_date(id));
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    out
}

fn column_index(reference: &str) -> Option<usize> {
    let mut n = 0usize;
    let mut seen = false;
    for c in reference.chars() {
        if c.is_ascii_alphabetic() {
            n = n * 26 + (c.to_ascii_uppercase() as usize - 'A' as usize + 1);
            seen = true;
        } else {
            break;
        }
    }
    seen.then_some(n - 1)
}

fn serial_to_text(serial: f64) -> String {
    if !serial.is_finite() || serial < 0.0 || serial > 2_958_465.0 {
        return format!("{serial}");
    }
    let days = serial.floor() as i64;
    let fraction = serial - serial.floor();
    let seconds = (fraction * 86400.0).round() as i64;
    let epoch = NaiveDate::from_ymd_opt(1899, 12, 30).unwrap_or_default();
    let date = epoch + Duration::days(days);
    if seconds == 0 {
        date.format("%Y-%m-%d").to_string()
    } else if seconds >= 86400 {
        let date = date + Duration::days(seconds / 86400);
        let secs = seconds % 86400;
        let time =
            NaiveTime::from_num_seconds_from_midnight_opt(secs as u32, 0).unwrap_or_default();
        NaiveDateTime::new(date, time)
            .format("%Y-%m-%d %H:%M:%S")
            .to_string()
    } else {
        let time =
            NaiveTime::from_num_seconds_from_midnight_opt(seconds as u32, 0).unwrap_or_default();
        NaiveDateTime::new(date, time)
            .format("%Y-%m-%d %H:%M:%S")
            .to_string()
    }
}

fn parse_xlsx(bytes: &[u8]) -> Result<Sheet> {
    if !(bytes.starts_with(b"PK\x03\x04") || bytes.starts_with(b"PK\x05\x06")) {
        return Err(Error::field("file", "The Excel file cannot be read."));
    }
    let sheet_path = first_sheet_path(bytes);
    let raw = zip_file(bytes, &sheet_path)
        .ok_or_else(|| Error::field("file", "The Excel file has no worksheet."))?;
    let xml = String::from_utf8_lossy(&raw).into_owned();
    let shared = shared_strings(bytes);
    let dates = date_styles(bytes);
    let mut reader = Reader::from_str(&xml);
    reader.config_mut().trim_text(false);

    let mut table: Vec<Vec<String>> = Vec::new();
    let mut row: Vec<String> = Vec::new();
    let mut in_row = false;
    let mut row_number = 0usize;
    let mut next_col = 0usize;
    let mut cell_ref: Option<String> = None;
    let mut cell_type: Option<String> = None;
    let mut cell_style: Option<usize> = None;
    let mut cell_text = String::new();
    let mut in_value = false;
    let mut in_inline = false;

    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) => {
                let tag = local(e.name().as_ref()).to_owned();
                match tag.as_str() {
                    "row" => {
                        in_row = true;
                        row.clear();
                        next_col = 0;
                        row_number += 1;
                        if let Some(r) = attr(&e, b"r") {
                            // Rows may skip; keep their real position for faults.
                            if let Ok(n) = r.trim().parse::<usize>() {
                                row_number = n;
                            }
                        }
                    }
                    "c" => {
                        cell_ref = attr(&e, b"r");
                        cell_type = attr(&e, b"t");
                        cell_style = attr(&e, b"s").and_then(|s| s.parse::<usize>().ok());
                        cell_text.clear();
                        if let Some(index) = cell_ref.as_deref().and_then(column_index) {
                            next_col = index;
                        }
                    }
                    "v" => in_value = true,
                    "is" => in_inline = true,
                    _ => {}
                }
            }
            Ok(Event::Empty(e)) => {
                if local(e.name().as_ref()) == "c" && in_row {
                    // An empty cell still occupies its column.
                    let index = attr(&e, b"r")
                        .as_deref()
                        .and_then(column_index)
                        .unwrap_or(next_col);
                    if index >= row.len() {
                        row.resize(index + 1, String::new());
                    }
                    next_col = index + 1;
                }
            }
            Ok(Event::Text(e)) => {
                if in_row
                    && (in_value || in_inline)
                    && let Ok(t) = e.decode()
                {
                    cell_text.push_str(&t);
                }
            }
            Ok(Event::GeneralRef(e)) => {
                if in_row
                    && (in_value || in_inline)
                    && let Ok(t) = e.decode()
                {
                    cell_text.push_str(&t);
                }
            }
            Ok(Event::End(e)) => {
                let tag = local(e.name().as_ref()).to_owned();
                match tag.as_str() {
                    "v" => in_value = false,
                    "is" => in_inline = false,
                    "c" => {
                        let index = cell_ref
                            .as_deref()
                            .and_then(column_index)
                            .unwrap_or(next_col);
                        if index >= row.len() {
                            row.resize(index + 1, String::new());
                        }
                        let t = cell_type.as_deref().unwrap_or("n");
                        let value = match t {
                            "s" => cell_text
                                .trim()
                                .parse::<usize>()
                                .ok()
                                .and_then(|i| shared.get(i).cloned())
                                .unwrap_or_default(),
                            "b" => {
                                if cell_text.trim() == "1" {
                                    "TRUE".to_owned()
                                } else {
                                    "FALSE".to_owned()
                                }
                            }
                            "inlineStr" | "str" | "d" => cell_text.clone(),
                            _ => {
                                let styled_date = cell_style
                                    .and_then(|i| dates.get(i).copied())
                                    .unwrap_or(false);
                                if styled_date {
                                    cell_text
                                        .trim()
                                        .parse::<f64>()
                                        .map(serial_to_text)
                                        .unwrap_or_else(|_| cell_text.clone())
                                } else {
                                    cell_text.clone()
                                }
                            }
                        };
                        row[index] = value;
                        next_col = index + 1;
                        cell_ref = None;
                        cell_type = None;
                        cell_style = None;
                        cell_text.clear();
                    }
                    "row" => {
                        in_row = false;
                        if row.iter().any(|c| !c.trim().is_empty()) {
                            table.push(std::mem::take(&mut row));
                        } else {
                            row.clear();
                        }
                    }
                    _ => {}
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    // The first non-empty row is the heading row; gaps before the first sheet row are skipped.
    let mut iter = table.into_iter();
    let headers: Vec<String> = iter
        .next()
        .unwrap_or_default()
        .into_iter()
        .map(|h| h.trim().to_owned())
        .collect();
    if headers.iter().all(|h| h.is_empty()) {
        return Err(Error::field("file", "The file has no heading row."));
    }
    let rows = iter
        .map(|mut r| {
            r.resize(headers.len(), String::new());
            r.truncate(headers.len());
            r
        })
        .filter(|r| r.iter().any(|c| !c.trim().is_empty()))
        .collect();
    let _ = row_number;
    Ok(Sheet { headers, rows })
}

/// Remove an unused helper warning in tests.
#[allow(dead_code)]
fn _keep(_: &str) -> String {
    element_text("", "")
}

#[allow(dead_code)]
fn _keep_text(xml: &str) {
    text_events(xml, |_| {});
}
