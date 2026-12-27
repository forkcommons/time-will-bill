//! HTML/CSS/Jinja bill templates (old `app/utils/invoice_pdf_html.py`).
//!
//! Templates are rendered with MiniJinja (no file or network access, bounded fuel, recursion
//! and output size), their CSS is cleaned (only fonts bundled with the program, the bill's
//! logo and small `data:` pictures), and the result is laid out and turned into a PDF by
//! `fulgur` (no system fonts, no file system, no network). Scripts never run.

use std::collections::BTreeMap;
use std::io;

use base64::Engine as _;
use fulgur::{AssetBundle, Engine, Margin, PageSize};
use minijinja::value::{Serde, Value};
use minijinja::{AutoEscape, Environment, UndefinedBehavior};
use serde_json::{json, Map, Value as Json};

use crate::error::PdfError;
use crate::model::{BillDoc, ImageData, ImageFormat, Party};

/// Old `MAX_TEMPLATE_BYTES`.
pub const MAX_TEMPLATE_BYTES: usize = 512 * 1024;
/// Old `MAX_DATA_URI_BYTES` (one embedded picture).
pub const MAX_DATA_URI_BYTES: usize = 1024 * 1024;
/// Largest rendered HTML that goes on to the PDF maker.
pub const MAX_HTML_BYTES: usize = 8 * 1024 * 1024;
/// MiniJinja work budget per render (about 32 MB of small values and bounded time).
pub const MAX_FUEL: u64 = 500_000;
/// Template recursion limit.
pub const MAX_RECURSION: usize = 64;

/// Variables a template can use (old `TEMPLATE_VARIABLES`), with their plain description.
pub const TEMPLATE_VARIABLES: &[(&str, &str)] = &[
    ("invoice.display_number", "Invoice number as the client sees it (the printed number, else the number)"),
    ("invoice.invoice_number", "Invoice number"),
    ("invoice.issue_date", "Issue date (use doc_date)"),
    ("invoice.due_date", "Due date (use doc_date)"),
    ("invoice.status", "Status"),
    ("seller.name", "Our company or legal entity"),
    ("seller.tax_id", "Our tax ID (VAT number, else registration number)"),
    ("seller.vat_number", "Our VAT number"),
    ("seller.registration_number", "Our registration number"),
    ("seller.address", "Our address"),
    ("seller.country", "Our country code"),
    ("seller.email", "Our e-mail"),
    ("seller.phone", "Our phone"),
    ("seller.website", "Our website"),
    ("seller.logo", "Logo address for <img src>, empty if none"),
    ("payment_details", "Where to pay: bank details as printed"),
    ("buyer.name", "Client name (Bill to legal entity, else client)"),
    ("buyer.tax_id", "Client tax number (VAT number, else registration number)"),
    ("buyer.vat_number", "Client VAT number"),
    ("buyer.registration_number", "Client registration number"),
    ("buyer.country", "Client country code"),
    ("buyer.address", "Client address"),
    ("buyer.email", "Client e-mail"),
    ("buyer.bank_info", "Client bank details (client custom field bank_details)"),
    (
        "rows",
        "Invoice lines: row.number, row.description, row.quantity, row.unit_price, row.total, row.kind (time, manual_hours, manual, cost, goods, expense), row.is_hours (the line bills hours)",
    ),
    ("show_hours", "True if any line bills hours (row.is_hours)"),
    ("currency", "Invoice currency"),
    ("subtotal", "Subtotal"),
    ("tax_rate", "First VAT rate, %"),
    ("tax_amount", "Total tax amount"),
    ("tax2_rate", "Second tax rate, % (empty if none)"),
    ("tax2_amount", "Second tax amount"),
    ("tax_lines", "Each tax line: kind, rate, compound, taxable, amount"),
    ("has_second_tax", "True when the invoice has a second tax"),
    ("format_tax_rate(x)", "Tax rate without trailing zeros: 8.875 -> 8.875"),
    ("discount", "Discount amount"),
    ("show_breakdown", "True if there is VAT or a discount"),
    ("total", "Total to pay"),
    ("payment_purpose", "Invoice notes"),
    ("terms", "Invoice terms, else default terms from Settings"),
    ("money(x)", "16666.66 -> 16 666.66"),
    ("qty(x)", "24.50 -> 24.5"),
    ("doc_date(d)", "Date as 30/10/2026; doc_date(d, '%d.%m.%Y') for another format"),
    ("lines(text)", "Text with its line breaks kept"),
    ("paragraphs(text)", "Blank line = new paragraph"),
];

/// (file name, font family in the file, bytes) for the fonts the old program shipped.
const HTML_FONTS: &[(&str, &str, &[u8])] = &[
    (
        "LiberationSans-Regular.ttf",
        "Liberation Sans",
        include_bytes!("../fonts/LiberationSans-Regular.ttf"),
    ),
    (
        "LiberationSans-Bold.ttf",
        "Liberation Sans",
        include_bytes!("../fonts/LiberationSans-Bold.ttf"),
    ),
    (
        "LiberationSans-Italic.ttf",
        "Liberation Sans",
        include_bytes!("../fonts/LiberationSans-Italic.ttf"),
    ),
    (
        "LiberationSans-BoldItalic.ttf",
        "Liberation Sans",
        include_bytes!("../fonts/LiberationSans-BoldItalic.ttf"),
    ),
    (
        "LiberationSerif-Regular.ttf",
        "Liberation Serif",
        include_bytes!("../fonts/LiberationSerif-Regular.ttf"),
    ),
    (
        "LiberationSerif-Bold.ttf",
        "Liberation Serif",
        include_bytes!("../fonts/LiberationSerif-Bold.ttf"),
    ),
    (
        "LiberationSerif-Italic.ttf",
        "Liberation Serif",
        include_bytes!("../fonts/LiberationSerif-Italic.ttf"),
    ),
    (
        "LiberationSerif-BoldItalic.ttf",
        "Liberation Serif",
        include_bytes!("../fonts/LiberationSerif-BoldItalic.ttf"),
    ),
    (
        "LiberationMono-Regular.ttf",
        "Liberation Mono",
        include_bytes!("../fonts/LiberationMono-Regular.ttf"),
    ),
    (
        "LiberationMono-Bold.ttf",
        "Liberation Mono",
        include_bytes!("../fonts/LiberationMono-Bold.ttf"),
    ),
    (
        "LiberationMono-Italic.ttf",
        "Liberation Mono",
        include_bytes!("../fonts/LiberationMono-Italic.ttf"),
    ),
    (
        "LiberationMono-BoldItalic.ttf",
        "Liberation Mono",
        include_bytes!("../fonts/LiberationMono-BoldItalic.ttf"),
    ),
    (
        "Montserrat-Light.ttf",
        "Montserrat Light",
        include_bytes!("../fonts/Montserrat-Light.ttf"),
    ),
    (
        "Montserrat-Regular.ttf",
        "Montserrat",
        include_bytes!("../fonts/Montserrat-Regular.ttf"),
    ),
    (
        "Montserrat-SemiBold.ttf",
        "Montserrat SemiBold",
        include_bytes!("../fonts/Montserrat-SemiBold.ttf"),
    ),
    (
        "Montserrat-Bold.ttf",
        "Montserrat",
        include_bytes!("../fonts/Montserrat-Bold.ttf"),
    ),
];

const ASSET_BASE: &str = "https://tt-assets.invalid/";

/// The built-in HTML templates of the old program, by name.
pub fn builtin_names() -> Vec<&'static str> {
    vec!["simple"]
}

pub fn builtin_html(name: &str) -> Option<&'static str> {
    match name.trim() {
        "simple" => Some(include_str!("templates/html/simple.html")),
        _ => None,
    }
}

/// The font files a template may use (`fonts/<name>`).
pub fn available_fonts() -> Vec<&'static str> {
    let mut names: Vec<&'static str> = HTML_FONTS.iter().map(|(n, _, _)| *n).collect();
    names.sort_unstable();
    names
}

/// Bytes of one bundled template font (served to the editor's browser preview).
pub fn html_font_bytes(name: &str) -> Option<&'static [u8]> {
    let base = name.rsplit(['/', '\\']).next().unwrap_or(name);
    HTML_FONTS
        .iter()
        .find(|(file, _, _)| file.eq_ignore_ascii_case(base))
        .map(|(_, _, bytes)| *bytes)
}

fn html_font_family(file: &str) -> Option<&'static str> {
    let base = file.rsplit(['/', '\\']).next().unwrap_or(file);
    HTML_FONTS
        .iter()
        .find(|(name, _, _)| name.eq_ignore_ascii_case(base))
        .map(|(_, family, _)| *family)
}

// ---------------------------------------------------------------------------
// Value helpers (old `_to_decimal`, `format_amount`, `format_quantity`, ...)
// ---------------------------------------------------------------------------

fn value_text(value: &Value) -> String {
    if value.is_undefined() || value.is_none() {
        return String::new();
    }
    if let Some(s) = value.as_str() {
        return s.to_owned();
    }
    value.to_string()
}

fn value_f64(value: &Value) -> f64 {
    if value.is_undefined() || value.is_none() {
        return 0.0;
    }
    if let Some(n) = value.as_i64() {
        return n as f64;
    }
    if value.is_number() {
        if let Ok(n) = value.to_string().parse::<f64>() {
            return n;
        }
    }
    if let Some(s) = value.as_str() {
        return parse_number(s);
    }
    0.0
}

fn parse_number(text: &str) -> f64 {
    let trimmed = text.trim().replace(['\u{00a0}', '\u{202f}', ' '], "");
    if trimmed.is_empty() {
        return 0.0;
    }
    let normalized = if trimmed.contains('.') {
        trimmed.replace(',', "")
    } else {
        trimmed.replace(',', ".")
    };
    normalized
        .parse::<f64>()
        .ok()
        .filter(|n| n.is_finite())
        .unwrap_or(0.0)
}

/// `16666.66 -> "16 666.66"` with the thousands separator and decimals given.
fn format_amount(value: f64, thousands: &str, decimals: usize) -> String {
    let decimals = decimals.min(4);
    let value = if value.is_finite() { value } else { 0.0 };
    let text = format!("{:.*}", decimals, value.abs());
    let (whole, fraction) = text.split_once('.').unwrap_or((&text, ""));
    let mut grouped = String::new();
    for (i, ch) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i) % 3 == 0 {
            grouped.push_str(thousands);
        }
        grouped.push(ch);
    }
    let negative = value < 0.0 && (value.abs() > 0.0);
    if decimals == 0 {
        format!("{}{grouped}", if negative { "-" } else { "" })
    } else {
        format!("{}{grouped}.{fraction}", if negative { "-" } else { "" })
    }
}

/// `96 -> "96"`, `24.50 -> "24.5"`.
fn format_quantity(value: f64) -> String {
    if !value.is_finite() {
        return "0".into();
    }
    let mut text = format!("{:.4}", value);
    if text.contains('.') {
        while text.ends_with('0') {
            text.pop();
        }
        if text.ends_with('.') {
            text.pop();
        }
    }
    if text == "-0" {
        "0".into()
    } else {
        text
    }
}

fn format_rate_text(value: &Value) -> String {
    if value.is_undefined() || value.is_none() {
        return String::new();
    }
    if let Some(s) = value.as_str() {
        let trimmed = s.trim();
        if trimmed.is_empty() {
            return String::new();
        }
        if let Ok(n) = parse_exact(trimmed) {
            return trim_rate(n);
        }
        return trimmed.to_owned();
    }
    trim_rate(value_f64(value))
}

fn parse_exact(text: &str) -> Result<f64, ()> {
    text.parse::<f64>().map_err(|_| ())
}

fn trim_rate(value: f64) -> String {
    let mut text = format!("{:.4}", value);
    if text.contains('.') {
        while text.ends_with('0') {
            text.pop();
        }
        if text.ends_with('.') {
            text.pop();
        }
    }
    if text.is_empty() || text == "-0" {
        "0".into()
    } else {
        text
    }
}

fn escape_html(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

/// Old `text_lines`: escape text and keep its line breaks.
fn text_lines(text: &str) -> String {
    if text.is_empty() {
        return String::new();
    }
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    let trimmed = normalized.trim_matches('\n');
    trimmed
        .split('\n')
        .map(escape_html)
        .collect::<Vec<_>>()
        .join("<br>")
}

/// Old `text_paragraphs`: blank line = new paragraph, single line break = `<br>`.
fn text_paragraphs(text: &str) -> String {
    if text.is_empty() {
        return String::new();
    }
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    let trimmed = normalized.trim();
    let mut blocks: Vec<String> = Vec::new();
    let mut current: Vec<&str> = Vec::new();
    for line in trimmed.split('\n') {
        if line.trim().is_empty() {
            if !current.is_empty() {
                blocks.push(current.join("\n"));
                current.clear();
            }
        } else {
            current.push(line);
        }
    }
    if !current.is_empty() {
        blocks.push(current.join("\n"));
    }
    blocks
        .into_iter()
        .filter(|b| !b.trim().is_empty())
        .map(|b| format!("<p>{}</p>", text_lines(&b)))
        .collect::<Vec<_>>()
        .join("")
}

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

fn parse_iso_date(text: &str) -> Option<(i32, u32, u32)> {
    let t = text.trim();
    let chars: Vec<char> = t.chars().collect();
    if chars.len() < 10 {
        return None;
    }
    if chars[4] != '-' || chars[7] != '-' {
        return None;
    }
    let part = |a: usize, b: usize| -> String { chars[a..b].iter().collect() };
    let year: i32 = part(0, 4).parse().ok()?;
    let month: u32 = part(5, 7).parse().ok()?;
    let day: u32 = part(8, 10).parse().ok()?;
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    Some((year, month, day))
}

fn strftime_date((year, month, day): (i32, u32, u32), fmt: &str) -> String {
    let mut out = String::with_capacity(fmt.len() + 8);
    let chars: Vec<char> = fmt.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '%' && i + 1 < chars.len() {
            match chars[i + 1] {
                'Y' => out.push_str(&format!("{year:04}")),
                'y' => out.push_str(&format!("{:02}", year.rem_euclid(100))),
                'm' => out.push_str(&format!("{month:02}")),
                'd' => out.push_str(&format!("{day:02}")),
                'e' => out.push_str(&format!("{day:2}")),
                'b' => out.push_str(&MONTHS[(month - 1) as usize][..3]),
                'B' => out.push_str(MONTHS[(month - 1) as usize]),
                '%' => out.push('%'),
                other => {
                    out.push('%');
                    out.push(other);
                }
            }
            i += 2;
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    out
}

/// Old `format_doc_date`: a date (as `YYYY-MM-DD`) in the bill date style, or a string as it is.
fn format_doc_date(value: &Value, fmt: Option<&str>, default_fmt: &str) -> String {
    if value.is_undefined() || value.is_none() {
        return String::new();
    }
    if let Some(s) = value.as_str() {
        if s.trim().is_empty() {
            return String::new();
        }
        return match parse_iso_date(s) {
            Some(date) => strftime_date(date, fmt.filter(|f| !f.is_empty()).unwrap_or(default_fmt)),
            None => s.to_owned(),
        };
    }
    value.to_string()
}

// ---------------------------------------------------------------------------
// Sandbox and context
// ---------------------------------------------------------------------------

fn check_safe(source: &str) -> Result<(), PdfError> {
    let bytes = source.as_bytes();
    let mut i = 0;
    let mut line = 1usize;
    while i + 1 < bytes.len() {
        if bytes[i] == b'\n' {
            line += 1;
            i += 1;
            continue;
        }
        let open = if bytes[i] == b'{' && (bytes[i + 1] == b'{' || bytes[i + 1] == b'%') {
            Some(if bytes[i + 1] == b'{' { b'}' } else { b'%' })
        } else {
            None
        };
        if let Some(close) = open {
            let start_line = line;
            let mut j = i + 2;
            let mut end = None;
            while j + 1 < bytes.len() {
                if bytes[j] == b'\n' {
                    line += 1;
                }
                if bytes[j] == close && bytes[j + 1] == b'}' {
                    end = Some(j);
                    break;
                }
                j += 1;
            }
            let Some(end) = end else { break };
            let code = &source[i + 2..end];
            // Jinja's sandbox blocks attributes that start with `_` (Python internals).
            let code_bytes = code.as_bytes();
            let mut k = 0;
            while k < code_bytes.len() {
                if code_bytes[k] == b'_' && k + 1 < code_bytes.len() && code_bytes[k + 1] == b'_' {
                    return Err(PdfError::Template {
                        message: "Not allowed in a template: unsafe attribute access".into(),
                        line: Some(start_line),
                        hint: None,
                    });
                }
                if code_bytes[k] == b'.' {
                    let mut n = k + 1;
                    while n < code_bytes.len() && code_bytes[n].is_ascii_whitespace() {
                        n += 1;
                    }
                    if n < code_bytes.len() && code_bytes[n] == b'_' {
                        return Err(PdfError::Template {
                            message: "Not allowed in a template: unsafe attribute access".into(),
                            line: Some(start_line),
                            hint: None,
                        });
                    }
                }
                k += 1;
            }
            i = end + 2;
            continue;
        }
        i += 1;
    }
    Ok(())
}

fn normalize_name(name: &str) -> String {
    name.trim().trim_matches(['"', '\'']).to_ascii_lowercase()
}

fn alias_target(name: &str) -> Option<&'static str> {
    match normalize_name(name).as_str() {
        "vat" => Some("tax_id"),
        "vat_id" => Some("tax_id"),
        "tax" => Some("tax_id"),
        "tax_number" => Some("tax_id"),
        "iban" => Some("payment_details"),
        "bank" => Some("payment_details"),
        "bank_details" => Some("payment_details"),
        "number" => Some("display_number"),
        "date" => Some("issue_date"),
        "items" => Some("rows"),
        "lines" => Some("rows"),
        "amount" => Some("total"),
        _ => None,
    }
}

fn levenshtein(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    let mut cur = vec![0usize; b.len() + 1];
    for (i, ca) in a.iter().enumerate() {
        cur[0] = i + 1;
        for (j, cb) in b.iter().enumerate() {
            let cost = if ca == cb { 0 } else { 1 };
            cur[j + 1] = (prev[j + 1] + 1).min(cur[j] + 1).min(prev[j] + cost);
        }
        std::mem::swap(&mut prev, &mut cur);
    }
    prev[b.len()]
}

fn similarity(a: &str, b: &str) -> f64 {
    let max = a.chars().count().max(b.chars().count());
    if max == 0 {
        return 1.0;
    }
    1.0 - (levenshtein(a, b) as f64 / max as f64)
}

fn closest_variable(name: &str) -> Option<String> {
    let names: Vec<&str> = TEMPLATE_VARIABLES
        .iter()
        .map(|(code, _)| code.split('(').next().unwrap_or(code))
        .collect();
    let (head, tail) = match name.rsplit_once('.') {
        Some((h, t)) => (h, t),
        None => ("", name),
    };
    if let Some(alias) = alias_target(tail) {
        let candidate = if head.is_empty() {
            alias.to_owned()
        } else {
            format!("{head}.{alias}")
        };
        if names.contains(&candidate.as_str()) {
            return Some(candidate);
        }
        if names.contains(&alias) {
            return Some(alias.to_owned());
        }
    }
    let mut best: Option<(f64, &str)> = None;
    for candidate in &names {
        let score = similarity(name, candidate);
        if score >= 0.6 && best.is_none_or(|(s, _)| score > s) {
            best = Some((score, candidate));
        }
    }
    if let Some((_, found)) = best {
        return Some(found.to_owned());
    }
    if !head.is_empty() {
        let same_head: Vec<&&str> = names
            .iter()
            .filter(|n| n.starts_with(&format!("{head}.")))
            .collect();
        let pool: Vec<&str> = if same_head.is_empty() {
            names.clone()
        } else {
            same_head.into_iter().copied().collect()
        };
        let mut best: Option<(f64, &str)> = None;
        for candidate in pool {
            let score = similarity(&format!("{head}.{tail}"), candidate);
            if score >= 0.4 && best.is_none_or(|(s, _)| score > s) {
                best = Some((score, candidate));
            }
        }
        if let Some((_, found)) = best {
            return Some(found.to_owned());
        }
    }
    None
}

fn json_lookup<'a>(context: &'a Json, path: &[&str]) -> Option<&'a Json> {
    let mut cur = context;
    for part in path {
        cur = cur.as_object()?.get(*part)?;
    }
    Some(cur)
}

fn code_segments(line: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut rest = line;
    while let Some(pos) = rest.find("{{").or_else(|| rest.find("{%")) {
        let (open_len, close) = if rest[pos..].starts_with("{{") {
            (2usize, "}}")
        } else {
            (2usize, "%}")
        };
        let after = &rest[pos + open_len..];
        let Some(end) = after.find(close) else { break };
        out.push(&after[..end]);
        rest = &after[end + close.len()..];
    }
    out
}

const TEMPLATE_WORDS: &[&str] = &[
    "if",
    "else",
    "elif",
    "endif",
    "for",
    "in",
    "endfor",
    "set",
    "endset",
    "block",
    "endblock",
    "macro",
    "endmacro",
    "call",
    "endcall",
    "with",
    "endwith",
    "filter",
    "endfilter",
    "and",
    "or",
    "not",
    "is",
    "true",
    "false",
    "none",
    "True",
    "False",
    "None",
    "loop",
    "self",
    "range",
    "dict",
    "namespace",
    "super",
    "recursive",
    "import",
    "from",
    "as",
    "include",
    "extends",
    "do",
    "money",
    "qty",
    "format_tax_rate",
    "doc_date",
    "lines",
    "paragraphs",
    "safe",
    "escape",
    "length",
    "upper",
    "lower",
    "trim",
    "join",
    "default",
    "replace",
    "first",
    "last",
    "string",
    "int",
    "float",
    "round",
    "title",
    "reverse",
    "sort",
    "select",
    "reject",
    "map",
    "unique",
    "min",
    "max",
    "sum",
    "abs",
    "tojson",
];

/// Find the first dotted name in the expressions on this line that the context does not have.
fn declared_names(source: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = source;
    while let Some(pos) = rest.find("{%") {
        let after = &rest[pos + 2..];
        let Some(end) = after.find("%}") else { break };
        let inner = after[..end].trim();
        for keyword in ["for ", "set "] {
            if let Some(tail) = inner.strip_prefix(keyword) {
                let name = tail
                    .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
                    .next()
                    .unwrap_or("");
                if !name.is_empty() {
                    out.push(name.to_owned());
                }
            }
        }
        rest = &after[end + 2..];
    }
    out
}

fn undefined_in_line(line: &str, context: &Json, declared: &[String]) -> Option<String> {
    for segment in code_segments(line) {
        let chars: Vec<char> = segment.chars().collect();
        let mut i = 0;
        let mut in_string: Option<char> = None;
        while i < chars.len() {
            let c = chars[i];
            if let Some(q) = in_string {
                if c == q {
                    in_string = None;
                }
                i += 1;
                continue;
            }
            if c == '"' || c == '\'' {
                in_string = Some(c);
                i += 1;
                continue;
            }
            if c.is_ascii_alphabetic() || c == '_' {
                let start = i;
                while i < chars.len() && (chars[i].is_ascii_alphanumeric() || chars[i] == '_') {
                    i += 1;
                }
                let mut path: Vec<String> = vec![chars[start..i].iter().collect()];
                loop {
                    let mut j = i;
                    while j < chars.len() && chars[j].is_whitespace() {
                        j += 1;
                    }
                    if j < chars.len() && chars[j] == '.' {
                        let mut k = j + 1;
                        while k < chars.len() && chars[k].is_whitespace() {
                            k += 1;
                        }
                        if k < chars.len() && (chars[k].is_ascii_alphabetic() || chars[k] == '_') {
                            let s = k;
                            while k < chars.len()
                                && (chars[k].is_ascii_alphanumeric() || chars[k] == '_')
                            {
                                k += 1;
                            }
                            path.push(chars[s..k].iter().collect());
                            i = k;
                            continue;
                        }
                    }
                    break;
                }
                let first = path[0].as_str();
                if TEMPLATE_WORDS.contains(&first) || declared.iter().any(|d| d == first) {
                    continue;
                }
                let mut after = i;
                while after < chars.len() && chars[after].is_whitespace() {
                    after += 1;
                }
                let is_call = after < chars.len() && chars[after] == '(';
                if is_call && path.len() == 1 {
                    // Unknown function: report its name too.
                    if !TEMPLATE_WORDS.contains(&first) {
                        return Some(first.to_owned());
                    }
                    continue;
                }
                let parts: Vec<&str> = path.iter().map(String::as_str).collect();
                if json_lookup(context, &parts).is_none() {
                    // Report the deepest path that exists plus the missing part.
                    let mut missing = Vec::new();
                    for part in &parts {
                        missing.push(*part);
                        if json_lookup(context, &missing).is_none() {
                            break;
                        }
                    }
                    return Some(missing.join("."));
                }
                continue;
            }
            i += 1;
        }
    }
    None
}

fn map_error(err: &minijinja::Error, source: &str, context: &Json) -> PdfError {
    let line = err.line();
    match err.kind() {
        minijinja::ErrorKind::SyntaxError => {
            let message = err
                .detail()
                .map(str::to_owned)
                .unwrap_or_else(|| err.to_string());
            PdfError::Template {
                message: format!("Template syntax error: {message}"),
                line,
                hint: None,
            }
        }
        minijinja::ErrorKind::UndefinedError => {
            let declared = declared_names(source);
            let name = line
                .and_then(|n| source.lines().nth(n.saturating_sub(1)))
                .and_then(|text| undefined_in_line(text, context, &declared))
                .or_else(|| {
                    line.and_then(|n| source.lines().nth(n.saturating_sub(2)))
                        .and_then(|text| undefined_in_line(text, context, &declared))
                });
            let message = match &name {
                Some(n) => format!("{n} is not a template variable"),
                None => "The template uses a variable that does not exist".into(),
            };
            let hint = name.as_deref().and_then(closest_variable);
            PdfError::Template {
                message,
                line,
                hint,
            }
        }
        minijinja::ErrorKind::OutOfFuel => PdfError::Template {
            message: "The template took too much work to print. Make its loops smaller.".into(),
            line,
            hint: None,
        },
        _ => PdfError::Template {
            message: format!("Template error: {err}"),
            line,
            hint: None,
        },
    }
}

struct CappedWriter {
    out: Vec<u8>,
    max: usize,
    exceeded: bool,
}

impl io::Write for CappedWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if self.out.len().saturating_add(buf.len()) > self.max {
            self.exceeded = true;
            return Err(io::Error::new(io::ErrorKind::WriteZero, "output too large"));
        }
        self.out.extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn money_separator(currency: &str) -> &'static str {
    if matches!(
        currency.to_ascii_uppercase().as_str(),
        "USD" | "CAD" | "AUD" | "NZD"
    ) {
        ","
    } else {
        "\u{00a0}"
    }
}

fn tax_word(currency: &str) -> &'static str {
    if matches!(
        currency.to_ascii_uppercase().as_str(),
        "USD" | "CAD" | "AUD" | "NZD"
    ) {
        "Tax"
    } else {
        "VAT"
    }
}

fn build_environment(date_format: &str, currency: &str) -> Environment<'static> {
    let mut env = Environment::new();
    env.set_auto_escape_callback(|_| AutoEscape::Html);
    env.set_fuel(Some(MAX_FUEL));
    env.set_recursion_limit(MAX_RECURSION);
    let separator = money_separator(currency).to_owned();
    let sep = separator.clone();
    env.add_function(
        "money",
        move |value: Value, thousands: Option<Value>, decimals: Option<Value>| -> Value {
            let number = value_f64(&value);
            let sep = thousands
                .as_ref()
                .filter(|v| !v.is_undefined() && !v.is_none())
                .map(value_text)
                .filter(|t| !t.is_empty())
                .unwrap_or_else(|| sep.clone());
            let dec = decimals
                .as_ref()
                .map(value_f64)
                .map(|f| f.clamp(0.0, 4.0) as usize)
                .unwrap_or(2);
            Value::from(format_amount(number, &sep, dec))
        },
    );
    env.add_function("qty", |value: Value| -> Value {
        Value::from(format_quantity(value_f64(&value)))
    });
    env.add_function("format_tax_rate", |value: Value| -> Value {
        Value::from(format_rate_text(&value))
    });
    let date_format = date_format.to_owned();
    let df = date_format.clone();
    env.add_function(
        "doc_date",
        move |value: Value, fmt: Option<Value>| -> Value {
            let extra = fmt.as_ref().map(value_text).filter(|s| !s.is_empty());
            Value::from(format_doc_date(&value, extra.as_deref(), &df))
        },
    );
    env.add_function("lines", |value: Value| -> Value {
        Value::from_safe_string(text_lines(&value_text(&value)))
    });
    env.add_function("paragraphs", |value: Value| -> Value {
        Value::from_safe_string(text_paragraphs(&value_text(&value)))
    });
    // Filters of the old Jinja environment that also work on these values.
    env.add_filter("format_tax_rate", |value: Value| -> Value {
        Value::from(format_rate_text(&value))
    });
    env
}

fn render_with_context(
    source: &str,
    context: &Json,
    strict: bool,
    date_format: &str,
    currency: &str,
) -> Result<String, PdfError> {
    if source.len() > MAX_TEMPLATE_BYTES {
        return Err(PdfError::Template {
            message: format!("Template is larger than {} KB", MAX_TEMPLATE_BYTES / 1024),
            line: None,
            hint: None,
        });
    }
    if source.trim().is_empty() {
        return Err(PdfError::Template {
            message: "Template is empty".into(),
            line: None,
            hint: None,
        });
    }
    check_safe(source)?;
    let mut env = build_environment(date_format, currency);
    env.set_undefined_behavior(if strict {
        UndefinedBehavior::Strict
    } else {
        UndefinedBehavior::Lenient
    });
    let template = env
        .template_from_str(source)
        .map_err(|e| map_error(&e, source, context))?;
    let ctx = Value::from(Serde(context));
    let mut writer = CappedWriter {
        out: Vec::with_capacity(source.len() + 1024),
        max: MAX_HTML_BYTES,
        exceeded: false,
    };
    let result = template.render_captured_to(ctx, &mut writer);
    if let Err(err) = result {
        if writer.exceeded {
            return Err(PdfError::Template {
                message: format!(
                    "The printed HTML is larger than {} KB",
                    MAX_HTML_BYTES / 1024
                ),
                line: err.line(),
                hint: None,
            });
        }
        return Err(map_error(&err, source, context));
    }
    let html = String::from_utf8(writer.out).map_err(|_| PdfError::Template {
        message: "The template printed text that is not UTF-8".into(),
        line: None,
        hint: None,
    })?;
    // Jinja2 does not escape slashes in text; MiniJinja does. Put them back.
    Ok(html.replace("&#x2f;", "/"))
}

/// Render a template in the old sandbox with a context of your own (tests and previews).
pub fn render_html_source(
    source: &str,
    context: &Json,
    strict: bool,
    date_format: &str,
    currency: &str,
) -> Result<String, PdfError> {
    render_with_context(source, context, strict, date_format, currency)
}

fn num(text: Option<&str>) -> f64 {
    text.map(parse_number).unwrap_or(0.0)
}

fn party_seller(seller: &Party, has_logo: bool) -> Json {
    let vat = seller
        .vat_number
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| seller.tax_id.as_deref().filter(|s| !s.trim().is_empty()))
        .or_else(|| {
            seller
                .registration_number
                .as_deref()
                .filter(|s| !s.trim().is_empty())
        })
        .unwrap_or("")
        .trim()
        .to_owned();
    let registration = seller
        .registration_number
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| seller.tax_id.as_deref().filter(|s| !s.trim().is_empty()))
        .unwrap_or("")
        .trim()
        .to_owned();
    let tax_id = seller
        .tax_id
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .map(|s| s.trim().to_owned())
        .or_else(|| (!vat.is_empty()).then(|| vat.clone()))
        .or_else(|| (!registration.is_empty()).then(|| registration.clone()))
        .unwrap_or_default();
    json!({
        "name": seller.name,
        "tax_id": tax_id,
        "vat_number": vat,
        "registration_number": registration,
        "address": seller.address,
        "country": seller.country.clone().unwrap_or_default(),
        "email": seller.email.clone().unwrap_or_default(),
        "phone": seller.phone.clone().unwrap_or_default(),
        "website": seller.website.clone().unwrap_or_default(),
        "logo": if has_logo { "logo" } else { "" },
    })
}

fn party_buyer(buyer: &Party) -> Json {
    let vat = buyer
        .vat_number
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("")
        .to_owned();
    let registration = buyer
        .registration_number
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("")
        .to_owned();
    let tax_id = buyer
        .tax_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .or_else(|| (!vat.is_empty()).then(|| vat.clone()))
        .or_else(|| (!registration.is_empty()).then(|| registration.clone()))
        .unwrap_or_default();
    let bank_info = buyer
        .bank_details
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("")
        .to_owned();
    json!({
        "name": buyer.name,
        "tax_id": tax_id,
        "vat_number": vat,
        "registration_number": registration,
        "country": buyer.country.clone().unwrap_or_default(),
        "address": buyer.address,
        "email": buyer.email.clone().unwrap_or_default(),
        "bank_info": bank_info,
        "contact_person": buyer.contact_person.clone().unwrap_or_default(),
        "phone": buyer.phone.clone().unwrap_or_default(),
    })
}

/// The old HTML template context (`build_context`) for a bill.
pub fn html_context(doc: &BillDoc, page_size: &str, has_logo: bool) -> Json {
    let rows: Vec<Json> = doc
        .lines
        .iter()
        .enumerate()
        .map(|(i, line)| {
            let kind = if line.kind.is_empty() {
                "manual"
            } else {
                line.kind.as_str()
            };
            json!({
                "number": i + 1,
                "description": line.description,
                "quantity": num(line.quantity.as_deref()),
                "unit_price": num(line.unit_price.as_deref()),
                "total": num(Some(&line.amount)),
                "total_amount": num(Some(&line.amount)),
                "amount": num(Some(&line.amount)),
                "kind": kind,
                "is_hours": line.is_hours(),
                "id": Json::Null,
                "position": i,
                "title": line.title.clone().unwrap_or_default(),
                "expense_date": line.date.clone().unwrap_or_default(),
                "category": line.category.clone().unwrap_or_default(),
                "date": line.date.clone().unwrap_or_default(),
            })
        })
        .collect();
    let items: Vec<Json> = doc
        .lines
        .iter()
        .enumerate()
        .filter(|(_, l)| !matches!(l.kind.as_str(), "goods" | "expense"))
        .map(|(i, _)| rows[i].clone())
        .collect();
    let extra_goods: Vec<Json> = doc
        .lines
        .iter()
        .enumerate()
        .filter(|(_, l)| l.kind == "goods")
        .map(|(i, _)| rows[i].clone())
        .collect();
    let expenses: Vec<Json> = doc
        .lines
        .iter()
        .enumerate()
        .filter(|(_, l)| l.kind == "expense")
        .map(|(i, _)| rows[i].clone())
        .collect();

    let subtotal = num(doc.subtotal.as_deref());
    let tax_lines: Vec<Json> = doc
        .taxes
        .iter()
        .enumerate()
        .map(|(i, t)| {
            let second = crate::context::tax_is_second(t, i);
            json!({
                "kind": if second { "second" } else { "first" },
                "rate": num(t.rate.as_deref()),
                "compound": t.compound,
                "taxable": t.taxable.as_deref().map(parse_number).unwrap_or(subtotal),
                "amount": num(Some(&t.amount)),
            })
        })
        .collect();
    let tax_rows = tax_lines.clone();
    let second_tax = doc
        .taxes
        .iter()
        .enumerate()
        .find(|(i, t)| crate::context::tax_is_second(t, *i))
        .map(|(_, t)| t);
    let tax_rate = doc
        .taxes
        .iter()
        .enumerate()
        .find(|(i, t)| !crate::context::tax_is_second(t, *i))
        .or_else(|| doc.taxes.first().map(|t| (0, t)))
        .and_then(|(_, t)| t.rate.as_deref())
        .map(parse_number)
        .unwrap_or(0.0);
    let tax2_rate = second_tax
        .and_then(|t| t.rate.as_deref())
        .map(parse_number);
    let tax2_amount = second_tax
        .map(|t| num(Some(&t.amount)))
        .unwrap_or(0.0);
    let tax_amount = doc
        .tax_total
        .as_deref()
        .map(parse_number)
        .unwrap_or_else(|| doc.taxes.iter().map(|t| num(Some(&t.amount))).sum::<f64>());
    let has_second_tax = second_tax.is_some();
    let discount = doc
        .discount
        .as_ref()
        .map(|d| num(Some(&d.amount)))
        .unwrap_or(0.0);
    let show_breakdown = tax_amount != 0.0 || discount != 0.0 || has_second_tax;
    let show_hours = doc.lines.iter().any(|l| l.is_hours());
    let total = num(Some(&doc.total));
    let currency = doc.currency.clone();
    let payment_details = doc.payment_details.clone().unwrap_or_default();
    let terms = doc.terms.clone().unwrap_or_default();
    let payment_purpose = doc.notes.clone().unwrap_or_default();
    let amount_paid = doc
        .amount_paid
        .as_ref()
        .map(|p| num(Some(&p.amount)))
        .unwrap_or(0.0);
    let outstanding = doc
        .outstanding
        .as_deref()
        .map(parse_number)
        .unwrap_or(total);

    let project = doc.project.as_ref().map(|p| {
        json!({
            "id": doc.project_id,
            "name": p.name,
            "code": p.code.clone().unwrap_or_default(),
            "description": p.description.clone().unwrap_or_default(),
            "billing_ref": p.billing_ref.clone().unwrap_or_default(),
        })
    });
    let empty_project = json!({
        "id": Json::Null, "name": "", "code": "", "description": "", "billing_ref": "",
    });
    let seller = party_seller(&doc.seller, has_logo);
    let buyer = party_buyer(&doc.buyer);
    let buyer_snapshot = json!({
        "legal_name": doc.buyer.name,
        "address": doc.buyer.address,
        "email": doc.buyer.email.clone().unwrap_or_default(),
        "vat_number": doc.buyer.vat_number.clone().unwrap_or_default(),
        "registration_number": doc.buyer.registration_number.clone().unwrap_or_default(),
        "country": doc.buyer.country.clone().unwrap_or_default(),
        "bank_details": doc.buyer.bank_details.clone().unwrap_or_default(),
    });
    let issue_date = doc
        .issue_date_iso
        .clone()
        .unwrap_or_else(|| doc.issue_date.clone());
    let status = match doc.status {
        Some(crate::model::BillStatus::Draft) => "draft",
        Some(crate::model::BillStatus::Sent) => "sent",
        Some(crate::model::BillStatus::Paid) => "paid",
        Some(crate::model::BillStatus::Overdue) => "overdue",
        Some(crate::model::BillStatus::Cancelled) => "cancelled",
        Some(crate::model::BillStatus::WrittenOff) => "written off",
        None => match doc.kind {
            crate::model::BillKind::Quote => "draft",
            _ => "issued",
        },
    };
    let invoice = json!({
        "id": Json::Null,
        "display_number": doc.number,
        "invoice_number": doc.raw_number.clone().unwrap_or_else(|| doc.number.clone()),
        "issue_date": issue_date,
        "due_date": doc.due_date_iso.clone(),
        "status": status,
        "client_id": Json::Null,
        "client_name": doc.buyer.name,
        "client_email": doc.buyer.email.clone().unwrap_or_default(),
        "client_address": doc.buyer.address,
        "client": {
            "name": doc.buyer.name,
            "email": doc.buyer.email.clone().unwrap_or_default(),
            "phone": doc.buyer.phone.clone().unwrap_or_default(),
            "contact_person": doc.buyer.contact_person.clone().unwrap_or_default(),
            "address": doc.buyer.address,
            "vat_id": doc.buyer.vat_number.clone().unwrap_or_default(),
            "tax_id": doc.buyer.tax_id.clone().unwrap_or_default(),
            "custom_fields": { "bank_details": doc.buyer.bank_details.clone().unwrap_or_default() },
        },
        "buyer_snapshot": buyer_snapshot,
        "subtotal": subtotal,
        "tax_rate": tax_rate,
        "tax2_rate": tax2_rate,
        "tax2_compound": second_tax.is_some_and(|t| t.compound),
        "tax_amount": tax_amount,
        "tax2_amount": tax2_amount,
        "total_amount": total,
        "discount_amount": discount,
        "discount_value": discount,
        "discount_percent": Json::Null,
        "notes": doc.notes.clone(),
        "terms": doc.terms.clone(),
        "payment_purpose": doc.notes.clone().unwrap_or_default(),
        "terms_text": doc.terms.clone().unwrap_or_default(),
        "currency_code": currency,
        "payment_details_text": doc.payment_details.clone(),
        "payment_date": doc.payment_date_iso.clone(),
        "payment_method": doc.payment_method.clone(),
        "payment_status": doc.payment_status.clone().unwrap_or_else(|| "unpaid".into()),
        "payment_reference": doc.payment_reference.clone(),
        "payment_notes": doc.payment_notes.clone(),
        "amount_paid": amount_paid,
        "outstanding_amount": outstanding,
        "created_at": doc.created_at.clone(),
        "updated_at": doc.updated_at.clone(),
        "items": items,
        "extra_goods": extra_goods,
        "expenses": expenses,
        "all_line_items": rows.clone(),
        "rows": rows.clone(),
        "project": project.unwrap_or(empty_project),
        "tax_lines": tax_lines,
        "tax_rows": tax_rows,
        "has_second_tax": has_second_tax,
        "show_breakdown": show_breakdown,
        "show_hours": show_hours,
        "vat_category": "S",
        "reference": doc.reference.clone(),
        "reason": doc.reason.clone(),
        "kind": match doc.kind {
            crate::model::BillKind::Invoice => "invoice",
            crate::model::BillKind::Quote => "quote",
            crate::model::BillKind::CreditNote => "credit_note",
        },
    });
    let settings = json!({
        "company_name": doc.seller.name,
        "company_address": doc.seller.address,
        "company_email": doc.seller.email.clone().unwrap_or_default(),
        "company_phone": doc.seller.phone.clone().unwrap_or_default(),
        "company_website": doc.seller.website.clone().unwrap_or_default(),
        "company_tax_id": doc.seller.tax_id.clone().or_else(|| doc.seller.vat_number.clone()).unwrap_or_default(),
        "currency": doc.currency,
        "invoice_terms": doc.terms.clone().unwrap_or_default(),
        "company_bank_info": doc.payment_details.clone().unwrap_or_default(),
        "logo": if has_logo { "logo" } else { "" },
    });
    let mut root = Map::new();
    root.insert("invoice".into(), invoice);
    root.insert("seller".into(), seller);
    root.insert("buyer".into(), buyer);
    root.insert(
        "payment_details".into(),
        Json::String(payment_details.trim().to_owned()),
    );
    root.insert("rows".into(), Json::Array(rows));
    root.insert("show_hours".into(), Json::Bool(show_hours));
    root.insert("currency".into(), Json::String(doc.currency.clone()));
    root.insert(
        "tax_word".into(),
        Json::String(tax_word(&doc.currency).into()),
    );
    root.insert("page_size".into(), Json::String(page_size.to_owned()));
    root.insert("subtotal".into(), Json::from(subtotal));
    root.insert("tax_rate".into(), Json::from(tax_rate));
    root.insert("tax_amount".into(), Json::from(tax_amount));
    root.insert(
        "tax2_rate".into(),
        tax2_rate.map(Json::from).unwrap_or(Json::Null),
    );
    root.insert("tax2_amount".into(), Json::from(tax2_amount));
    root.insert("tax_lines".into(), Json::Array(root_tax_lines(doc)));
    root.insert("tax_rows".into(), Json::Array(root_tax_lines(doc)));
    root.insert("has_second_tax".into(), Json::Bool(has_second_tax));
    root.insert("discount".into(), Json::from(discount));
    root.insert("show_breakdown".into(), Json::Bool(show_breakdown));
    root.insert("total".into(), Json::from(total));
    root.insert("payment_purpose".into(), Json::String(payment_purpose));
    root.insert("terms".into(), Json::String(terms));
    root.insert("settings".into(), settings);
    root.insert(
        "now".into(),
        doc.today_iso
            .clone()
            .map(Json::String)
            .unwrap_or(Json::Null),
    );
    Json::Object(root)
}

fn root_tax_lines(doc: &BillDoc) -> Vec<Json> {
    let subtotal = num(doc.subtotal.as_deref());
    doc.taxes
        .iter()
        .enumerate()
        .map(|(i, t)| {
            let second = crate::context::tax_is_second(t, i);
            json!({
                "kind": if second { "second" } else { "first" },
                "rate": num(t.rate.as_deref()),
                "compound": t.compound,
                "taxable": t.taxable.as_deref().map(parse_number).unwrap_or(subtotal),
                "amount": num(Some(&t.amount)),
            })
        })
        .collect()
}

// ---------------------------------------------------------------------------
// CSS cleaning: @font-face from the program only, font names mapped to bundled fonts
// ---------------------------------------------------------------------------

fn standard_family(name: &str) -> Option<&'static str> {
    match normalize_name(name).as_str() {
        "helvetica" | "arial" | "helvetica neue" | "verdana" | "tahoma" | "segoe ui"
        | "calibri" | "roboto" | "open sans" | "sans-serif" | "system-ui" | "-apple-system"
        | "sans" => Some("Liberation Sans"),
        "noto sans" => Some("Noto Sans"),
        "times new roman" | "times" | "georgia" | "serif" | "serif " => Some("Liberation Serif"),
        "noto serif" => Some("Noto Serif"),
        "courier new" | "courier" | "consolas" | "monospace" | "mono" => Some("Liberation Mono"),
        "noto sans mono" => Some("Noto Sans Mono"),
        "liberation sans" => Some("Liberation Sans"),
        "liberation serif" => Some("Liberation Serif"),
        "liberation mono" => Some("Liberation Mono"),
        _ => None,
    }
}

fn mapped_family(name: &str, aliases: &BTreeMap<String, String>) -> Option<String> {
    let key = normalize_name(name);
    if let Some(target) = aliases.get(&key) {
        return Some(target.clone());
    }
    standard_family(name).map(str::to_owned)
}

fn find_ci(haystack: &str, needle: &str, from: usize) -> Option<usize> {
    let lower = haystack.to_ascii_lowercase();
    let needle = needle.to_ascii_lowercase();
    lower[from..].find(&needle).map(|i| i + from)
}

fn unquote(text: &str) -> &str {
    let t = text.trim();
    if t.len() >= 2
        && ((t.starts_with('"') && t.ends_with('"')) || (t.starts_with('\'') && t.ends_with('\'')))
    {
        &t[1..t.len() - 1]
    } else {
        t
    }
}

fn first_url(value: &str) -> Option<String> {
    let lower = value.to_ascii_lowercase();
    let start = lower.find("url(")? + 4;
    let rest = &value[start..];
    let end = rest.find(')')?;
    let inner = rest[..end].trim();
    Some(unquote(inner).to_owned())
}

/// Remove `@font-face` rules and remember which family alias used which bundled font.
fn extract_font_faces(css: &str, aliases: &mut BTreeMap<String, String>) -> String {
    let mut out = String::with_capacity(css.len());
    let mut i = 0;
    while let Some(pos) = find_ci(css, "@font-face", i) {
        out.push_str(&css[i..pos]);
        let after = pos + "@font-face".len();
        let Some(open_rel) = css[after..].find('{') else {
            return out;
        };
        let open = after + open_rel;
        let bytes = css.as_bytes();
        let mut depth = 0usize;
        let mut end = None;
        for (k, &b) in bytes.iter().enumerate().skip(open) {
            if b == b'{' {
                depth += 1;
            } else if b == b'}' {
                depth -= 1;
                if depth == 0 {
                    end = Some(k);
                    break;
                }
            }
        }
        let Some(end) = end else { return out };
        let body = &css[open + 1..end];
        let mut family: Option<String> = None;
        let mut src: Option<String> = None;
        for decl in body.split(';') {
            let Some((prop, value)) = decl.split_once(':') else {
                continue;
            };
            match prop.trim().to_ascii_lowercase().as_str() {
                "font-family" => family = Some(unquote(value).trim().to_owned()),
                "src" if src.is_none() => {
                    // First url() in the src list that names a bundled font.
                    let mut rest = value;
                    while let Some(found) = first_url(rest) {
                        let base = found.rsplit(['/', '\\']).next().unwrap_or(&found);
                        if html_font_family(base).is_some() {
                            src = Some(found);
                            break;
                        }
                        let lower = rest.to_ascii_lowercase();
                        let Some(pos) = lower.find("url(") else { break };
                        let after = pos + 4;
                        let Some(close) = rest[after..].find(')') else {
                            break;
                        };
                        rest = &rest[after + close + 1..];
                    }
                }
                _ => {}
            }
        }
        if let (Some(family), Some(src)) = (family, src) {
            if let Some(real) = html_font_family(&src) {
                if !family.is_empty() {
                    aliases.insert(family.to_ascii_lowercase(), real.to_owned());
                }
            }
        }
        i = end + 1;
    }
    out.push_str(&css[i..]);
    out
}

fn replace_quoted_family(text: &str, aliases: &BTreeMap<String, String>) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < chars.len() {
        let q = chars[i];
        if q == '"' || q == '\'' {
            let mut j = i + 1;
            while j < chars.len() && chars[j] != q {
                j += 1;
            }
            if j < chars.len() {
                let inner: String = chars[i + 1..j].iter().collect();
                if let Some(target) = mapped_family(&inner, aliases) {
                    out.push('"');
                    out.push_str(&target);
                    out.push('"');
                } else {
                    out.push(q);
                    out.push_str(&inner);
                    out.push(q);
                }
                i = j + 1;
                continue;
            }
        }
        out.push(q);
        i += 1;
    }
    out
}

fn replace_outside_quotes(text: &str, find: &str, replacement: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let find_chars: Vec<char> = find.to_ascii_lowercase().chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    let mut in_quote: Option<char> = None;
    while i < chars.len() {
        let c = chars[i];
        if let Some(q) = in_quote {
            out.push(c);
            if c == q {
                in_quote = None;
            }
            i += 1;
            continue;
        }
        if c == '"' || c == '\'' {
            in_quote = Some(c);
            out.push(c);
            i += 1;
            continue;
        }
        if i + find_chars.len() <= chars.len() {
            let slice: Vec<char> = chars[i..i + find_chars.len()]
                .iter()
                .map(|ch| ch.to_ascii_lowercase())
                .collect();
            let before_ok = i == 0
                || !chars[i - 1].is_ascii_alphanumeric()
                    && chars[i - 1] != '-'
                    && chars[i - 1] != '_';
            let after_idx = i + find_chars.len();
            let after_ok = after_idx >= chars.len()
                || !chars[after_idx].is_ascii_alphanumeric()
                    && chars[after_idx] != '-'
                    && chars[after_idx] != '_';
            if slice == find_chars && before_ok && after_ok {
                out.push_str(replacement);
                i += find_chars.len();
                continue;
            }
        }
        out.push(c);
        i += 1;
    }
    out
}

fn rewrite_family_value(
    value: &str,
    aliases: &BTreeMap<String, String>,
    is_family: bool,
) -> String {
    if is_family {
        let parts: Vec<String> = value
            .split(',')
            .map(|part| {
                let trimmed = part.trim();
                if trimmed.is_empty() {
                    return String::new();
                }
                if let Some(target) = mapped_family(trimmed, aliases) {
                    format!("\"{target}\"")
                } else {
                    trimmed.to_owned()
                }
            })
            .filter(|s| !s.is_empty())
            .collect();
        return parts.join(", ");
    }
    // Font shorthand: quoted names were already mapped; map unquoted names and generics.
    let mut out = value.to_owned();
    let mut names: Vec<(String, String)> = aliases
        .iter()
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    for (a, b) in [
        ("times new roman", "Liberation Serif"),
        ("helvetica neue", "Liberation Sans"),
        ("segoe ui", "Liberation Sans"),
        ("courier new", "Liberation Mono"),
        ("sans-serif", "Liberation Sans"),
        ("system-ui", "Liberation Sans"),
        ("-apple-system", "Liberation Sans"),
        ("monospace", "Liberation Mono"),
        ("helvetica", "Liberation Sans"),
        ("arial", "Liberation Sans"),
        ("verdana", "Liberation Sans"),
        ("tahoma", "Liberation Sans"),
        ("calibri", "Liberation Sans"),
        ("roboto", "Liberation Sans"),
        ("open sans", "Liberation Sans"),
        ("times", "Liberation Serif"),
        ("georgia", "Liberation Serif"),
        ("serif", "Liberation Serif"),
        ("courier", "Liberation Mono"),
        ("consolas", "Liberation Mono"),
        ("sans", "Liberation Sans"),
        ("mono", "Liberation Mono"),
    ] {
        names.push((a.to_owned(), b.to_owned()));
    }
    // Longer names first, so "Times New Roman" wins over "Times".
    names.sort_by_key(|(a, _)| std::cmp::Reverse(a.len()));
    for (find, target) in names {
        out = replace_outside_quotes(&out, &find, &format!("\"{target}\""));
    }
    out
}

fn rewrite_font_declarations(text: &str, aliases: &BTreeMap<String, String>) -> String {
    let text = replace_quoted_family(text, aliases);
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len() + 32);
    let mut i = 0;
    while i < bytes.len() {
        // Find a declaration whose property is font or font-family (or font-size etc. ignored).
        if (bytes[i] == b'f' || bytes[i] == b'F')
            && (i == 0
                || !(bytes[i - 1].is_ascii_alphanumeric()
                    || bytes[i - 1] == b'-'
                    || bytes[i - 1] == b'_'
                    || bytes[i - 1] == b'.'
                    || bytes[i - 1] == b'#'))
        {
            let rest = &text[i..];
            let lower = rest.to_ascii_lowercase();
            let prop_len = if lower.starts_with("font-family")
                && lower
                    .as_bytes()
                    .get(11)
                    .is_some_and(|b| !b.is_ascii_alphanumeric() && *b != b'-')
            {
                Some(11)
            } else if lower.starts_with("font")
                && lower
                    .as_bytes()
                    .get(4)
                    .is_some_and(|b| b.is_ascii_whitespace() || *b == b':')
            {
                Some(4)
            } else {
                None
            };
            if let Some(plen) = prop_len {
                let mut k = i + plen;
                while k < bytes.len() && bytes[k].is_ascii_whitespace() {
                    k += 1;
                }
                if k < bytes.len() && bytes[k] == b':' {
                    let is_family = plen == 11;
                    let value_start = k + 1;
                    let mut value_end = value_start;
                    let mut quote: Option<u8> = None;
                    let mut paren = 0usize;
                    while value_end < bytes.len() {
                        let b = bytes[value_end];
                        if let Some(q) = quote {
                            if b == q {
                                quote = None;
                            }
                        } else if b == b'"' || b == b'\'' {
                            quote = Some(b);
                        } else if b == b'(' {
                            paren += 1;
                        } else if b == b')' {
                            paren = paren.saturating_sub(1);
                        } else if paren == 0 && (b == b';' || b == b'}' || b == b'\n') {
                            break;
                        }
                        value_end += 1;
                    }
                    let value = &text[value_start..value_end];
                    let trimmed = value.trim();
                    let leading = &value[..value.find(trimmed).unwrap_or(0)];
                    let trailing = &value[value.find(trimmed).unwrap_or(0) + trimmed.len()..];
                    let rewritten = rewrite_family_value(trimmed, aliases, is_family);
                    out.push_str(&text[i..value_start]);
                    out.push_str(leading);
                    out.push_str(&rewritten);
                    out.push_str(trailing);
                    i = value_end;
                    continue;
                }
            }
        }
        // Copy one UTF-8 char.
        let ch = text[i..].chars().next().unwrap_or(' ');
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

/// `@page { size: Tabloid; }` is the same sheet as CSS `Ledger` (fulgur's name).
fn fix_page_size_names(css: &str) -> String {
    let mut out = String::with_capacity(css.len());
    let lower = css.to_ascii_lowercase();
    let mut i = 0;
    while let Some(rel) = lower[i..].find("size") {
        let start = i + rel;
        let before_ok = start == 0
            || !(css.as_bytes()[start - 1].is_ascii_alphanumeric()
                || css.as_bytes()[start - 1] == b'-'
                || css.as_bytes()[start - 1] == b'_');
        if before_ok {
            let mut k = start + 4;
            let bytes = css.as_bytes();
            while k < bytes.len() && bytes[k].is_ascii_whitespace() {
                k += 1;
            }
            if k < bytes.len() && bytes[k] == b':' {
                out.push_str(&css[i..k + 1]);
                let value_start = k + 1;
                let mut ws = value_start;
                while ws < bytes.len() && bytes[ws].is_ascii_whitespace() {
                    ws += 1;
                }
                out.push_str(&css[value_start..ws]);
                let word_end = ws
                    + lower[ws..]
                        .find(|c: char| !c.is_ascii_alphanumeric() && c != '-')
                        .unwrap_or(lower.len() - ws);
                let word = &css[ws..word_end];
                if word.eq_ignore_ascii_case("tabloid") {
                    out.push_str("Ledger");
                } else {
                    out.push_str(word);
                }
                i = word_end;
                continue;
            }
        }
        out.push_str(&css[i..start + 4]);
        i = start + 4;
    }
    out.push_str(&css[i..]);
    out
}

fn process_css(css: &str, aliases: &mut BTreeMap<String, String>) -> String {
    let without_faces = extract_font_faces(css, aliases);
    rewrite_font_declarations(&without_faces, aliases)
}

/// Rewrite inline `style="..."` attributes and `<font face="...">` in HTML.
fn process_inline_styles(html: &str, aliases: &BTreeMap<String, String>) -> String {
    let lower = html.to_ascii_lowercase();
    let bytes = html.as_bytes();
    let mut out = String::with_capacity(html.len());
    let mut i = 0;
    while i < bytes.len() {
        // style="..." or style='...'
        if lower[i..].starts_with("style")
            && (i == 0
                || !(bytes[i - 1].is_ascii_alphanumeric()
                    || bytes[i - 1] == b'-'
                    || bytes[i - 1] == b'_'))
        {
            let mut k = i + 5;
            while k < bytes.len() && bytes[k].is_ascii_whitespace() {
                k += 1;
            }
            if k < bytes.len() && bytes[k] == b'=' {
                k += 1;
                while k < bytes.len() && bytes[k].is_ascii_whitespace() {
                    k += 1;
                }
                if k < bytes.len() && (bytes[k] == b'"' || bytes[k] == b'\'') {
                    let q = bytes[k];
                    let start = k + 1;
                    if let Some(rel) = bytes[start..].iter().position(|&b| b == q) {
                        let end = start + rel;
                        let value = &html[start..end];
                        let rewritten = rewrite_font_declarations(value, aliases);
                        out.push_str(&html[i..start]);
                        out.push_str(&rewritten);
                        i = end;
                        continue;
                    }
                }
            }
        }
        // <font ... face="Alias">
        if lower[i..].starts_with("face")
            && (i == 0
                || !(bytes[i - 1].is_ascii_alphanumeric()
                    || bytes[i - 1] == b'-'
                    || bytes[i - 1] == b'_'))
        {
            let mut k = i + 4;
            while k < bytes.len() && bytes[k].is_ascii_whitespace() {
                k += 1;
            }
            if k < bytes.len() && bytes[k] == b'=' {
                k += 1;
                while k < bytes.len() && bytes[k].is_ascii_whitespace() {
                    k += 1;
                }
                if k < bytes.len() && (bytes[k] == b'"' || bytes[k] == b'\'') {
                    let q = bytes[k];
                    let start = k + 1;
                    if let Some(rel) = bytes[start..].iter().position(|&b| b == q) {
                        let end = start + rel;
                        let value = &html[start..end];
                        if let Some(target) = mapped_family(value, aliases) {
                            out.push_str(&html[i..start]);
                            out.push_str(&target);
                            i = end;
                            continue;
                        }
                    }
                }
            }
        }
        let ch = html[i..].chars().next().unwrap_or(' ');
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

/// Process `<style>` blocks and inline styles; returns the HTML with `@font-face` removed.
fn process_document_css(html: &str, aliases: &mut BTreeMap<String, String>) -> String {
    let mut out = String::with_capacity(html.len());
    let mut i = 0;
    let lower = html.to_ascii_lowercase();
    while let Some(rel) = lower[i..].find("<style") {
        let start = i + rel;
        let Some(open_rel) = lower[start..].find('>') else {
            break;
        };
        let content_start = start + open_rel + 1;
        let Some(close_rel) = lower[content_start..].find("</style>") else {
            break;
        };
        let content_end = content_start + close_rel;
        out.push_str(&html[i..content_start]);
        let css = &html[content_start..content_end];
        out.push_str(&fix_page_size_names(&process_css(css, aliases)));
        out.push_str("</style>");
        i = content_end + "</style>".len();
    }
    out.push_str(&html[i.min(html.len())..]);
    process_inline_styles(&out, aliases)
}

fn decode_data_uri(uri: &str) -> Result<(Vec<u8>, String), PdfError> {
    if uri.len() > MAX_DATA_URI_BYTES * 4 / 3 + 64 {
        return Err(PdfError::Template {
            message: "data: URI too large".into(),
            line: None,
            hint: None,
        });
    }
    let (meta, data) = uri
        .strip_prefix("data:")
        .and_then(|rest| rest.split_once(','))
        .ok_or_else(|| PdfError::Template {
            message: "Invalid data: URI in the template".into(),
            line: None,
            hint: None,
        })?;
    let meta_lower = meta.to_ascii_lowercase();
    let mime = meta_lower.split(';').next().unwrap_or("");
    if !meta_lower.contains(";base64") {
        return Err(PdfError::Template {
            message: "Only base64 data: URIs are allowed in the template".into(),
            line: None,
            hint: None,
        });
    }
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(data.trim())
        .map_err(|_| PdfError::Template {
            message: "Invalid data: URI in the template".into(),
            line: None,
            hint: None,
        })?;
    if bytes.len() > MAX_DATA_URI_BYTES {
        return Err(PdfError::Template {
            message: "data: URI too large".into(),
            line: None,
            hint: None,
        });
    }
    let kind = match mime {
        "image/png" => "png",
        "image/jpeg" | "image/jpg" => "jpg",
        "image/gif" => "gif",
        "image/svg+xml" => "svg",
        _ => {
            return Err(PdfError::Template {
                message: "Only PNG, JPEG, GIF and SVG pictures are allowed in the template".into(),
                line: None,
                hint: None,
            })
        }
    };
    Ok((bytes, kind.to_owned()))
}

fn svg_to_png(bytes: &[u8]) -> Option<Vec<u8>> {
    let source = "#set page(width: 400pt, height: auto, margin: 0pt)\n#image(bytes(\"logo.svg\"), width: 100%)\n".to_string();
    let files = vec![("logo.svg".to_string(), bytes.to_vec())];
    let pages = crate::engine::compile_png_pages(source, files, 2.0).ok()?;
    pages.into_iter().next()
}

fn add_picture(
    bundle: &mut AssetBundle,
    name: &str,
    bytes: &[u8],
    kind: &str,
) -> Result<(), PdfError> {
    match kind {
        "svg" => {
            if let Some(png) = svg_to_png(bytes) {
                bundle.add_image(name.to_owned(), png);
            }
        }
        _ => bundle.add_image(name.to_owned(), bytes.to_vec()),
    }
    Ok(())
}

/// Replace small `data:` pictures with names of the asset bundle.
fn extract_data_images(html: &str, bundle: &mut AssetBundle) -> Result<String, PdfError> {
    let mut out = String::with_capacity(html.len());
    let bytes = html.as_bytes();
    let mut i = 0;
    let mut count = 0usize;
    while i < bytes.len() {
        if html[i..].starts_with("data:") {
            let mut end = i + 5;
            while end < bytes.len() {
                let b = bytes[end];
                if b == b'"'
                    || b == b'\''
                    || b == b')'
                    || b == b'<'
                    || b == b'>'
                    || b.is_ascii_whitespace()
                {
                    break;
                }
                end += 1;
            }
            let uri = &html[i..end];
            if uri.starts_with("data:image/") {
                let (data, kind) = decode_data_uri(uri)?;
                count += 1;
                let name = format!("dataimg{count}");
                add_picture(bundle, &name, &data, &kind)?;
                out.push_str(&name);
                i = end;
                continue;
            }
        }
        let ch = html[i..].chars().next().unwrap_or(' ');
        out.push(ch);
        i += ch.len_utf8();
    }
    Ok(out)
}

fn css_page_size(page_size: &str) -> &'static str {
    match page_size.trim().to_ascii_lowercase().as_str() {
        "a5" => "A5",
        "a3" => "A3",
        "letter" => "Letter",
        "legal" => "Legal",
        "tabloid" => "Ledger",
        _ => "A4",
    }
}

fn fulgur_page_size(page_size: &str) -> PageSize {
    match page_size.trim().to_ascii_lowercase().as_str() {
        "a5" => PageSize::A5,
        "a3" => PageSize::A3,
        "letter" => PageSize::LETTER,
        "legal" => PageSize::LEGAL,
        "tabloid" => PageSize::LEDGER,
        _ => PageSize::A4,
    }
}

/// Remove URLs that can only come from the program's asset base; everything else is dropped.
fn strip_asset_base(html: &str) -> String {
    html.replace(ASSET_BASE, "")
}

fn inject_default_page(html: &str, page_size: &str) -> String {
    let tag = format!(
        "<style>@page {{ size: {}; margin: 20mm; }}</style>",
        css_page_size(page_size)
    );
    let lower = html.to_ascii_lowercase();
    if let Some(pos) = lower.find("<head") {
        if let Some(open) = lower[pos..].find('>') {
            let at = pos + open + 1;
            let mut out = String::with_capacity(html.len() + tag.len());
            out.push_str(&html[..at]);
            out.push_str(&tag);
            out.push_str(&html[at..]);
            return out;
        }
    }
    format!("{tag}{html}")
}

fn build_bundle(logo: Option<&ImageData>) -> Result<AssetBundle, PdfError> {
    let mut bundle = AssetBundle::new();
    for (_, _, bytes) in HTML_FONTS {
        bundle
            .add_font_bytes(bytes.to_vec())
            .map_err(|e| PdfError::Template {
                message: format!("A bundled font could not be used: {e}"),
                line: None,
                hint: None,
            })?;
    }
    for (_, bytes) in crate::engine::FONT_FILES {
        let _ = bundle.add_font_bytes(bytes.to_vec());
    }
    if let Some(logo) = logo {
        if !logo.bytes.is_empty() {
            match logo.format {
                ImageFormat::Svg => {
                    if let Some(png) = svg_to_png(&logo.bytes) {
                        bundle.add_image("logo".to_owned(), png);
                    }
                }
                _ => bundle.add_image("logo".to_owned(), logo.bytes.clone()),
            }
        }
    }
    Ok(bundle)
}

fn render_html_to_pdf(
    doc: &BillDoc,
    template: &str,
    page_size: &str,
    date_format: &str,
    logo: Option<&ImageData>,
    strict: bool,
) -> Result<(String, Vec<u8>), PdfError> {
    let page_size = if ["A4", "A5", "A3", "Letter", "Legal", "Tabloid"]
        .iter()
        .any(|s| s.eq_ignore_ascii_case(page_size.trim()))
    {
        ["A4", "A5", "A3", "Letter", "Legal", "Tabloid"]
            .iter()
            .find(|s| s.eq_ignore_ascii_case(page_size.trim()))
            .unwrap()
            .to_string()
    } else {
        "A4".to_owned()
    };
    let context = html_context(doc, &page_size, logo.is_some());
    let rendered = render_with_context(template, &context, strict, date_format, &doc.currency)?;
    let mut bundle = build_bundle(logo)?;
    let stripped = strip_asset_base(&rendered);
    let mut aliases: BTreeMap<String, String> = BTreeMap::new();
    let with_css = process_document_css(&stripped, &mut aliases);
    let with_images = extract_data_images(&with_css, &mut bundle)?;
    let with_page = inject_default_page(&with_images, &page_size);
    let engine = Engine::builder()
        .page_size(fulgur_page_size(&page_size))
        .margin(Margin::uniform_mm(20.0))
        .system_fonts(false)
        .assets(bundle)
        .build();
    let pdf = engine.render(&with_page).map_err(|e| PdfError::Template {
        message: format!("PDF could not be built: {e}"),
        line: None,
        hint: None,
    })?;
    Ok((with_page, pdf))
}

/// Prints a bill from an HTML/CSS/Jinja template (lenient: unknown values print empty).
pub fn render_html_bill(
    doc: &BillDoc,
    template: &str,
    page_size: &str,
    date_format: &str,
    logo: Option<&ImageData>,
) -> Result<Vec<u8>, PdfError> {
    render_html_to_pdf(doc, template, page_size, date_format, logo, false).map(|(_, pdf)| pdf)
}

/// Prints a bill from an HTML template in strict mode (the old preview PDF).
pub fn render_html_bill_checked(
    doc: &BillDoc,
    template: &str,
    page_size: &str,
    date_format: &str,
    logo: Option<&ImageData>,
) -> Result<Vec<u8>, PdfError> {
    render_html_to_pdf(doc, template, page_size, date_format, logo, true).map(|(_, pdf)| pdf)
}

/// Validates a template as the old program did: strict variables and the PDF must build.
/// Returns the rendered (and cleaned) HTML.
pub fn validate_html_template(
    doc: &BillDoc,
    template: &str,
    page_size: &str,
    date_format: &str,
    logo: Option<&ImageData>,
) -> Result<String, PdfError> {
    render_html_to_pdf(doc, template, page_size, date_format, logo, true).map(|(html, _)| html)
}

/// The rendered HTML in strict mode, for the editor's preview (no PDF built).
pub fn render_html_preview(
    doc: &BillDoc,
    template: &str,
    page_size: &str,
    date_format: &str,
    logo: Option<&ImageData>,
) -> Result<String, PdfError> {
    let context = html_context(doc, page_size, logo.is_some());
    render_with_context(template, &context, true, date_format, &doc.currency)
}
