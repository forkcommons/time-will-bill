//! Small shared helpers of the stock area: text, numbers, dates, currency and the office delimiter.

use std::collections::BTreeMap;

use twb_core::rusqlite::OptionalExtension;
use twb_core::serde_json::{Map, Value};
use twb_core::{Date, Dec4, Error, Instant, Reader, Result, Tx};

/// Trimmed text; empty becomes `None`.
pub fn clean(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .map(str::to_owned)
}

/// A JSON value as trimmed text. Numbers become their text.
pub fn text(value: &Value) -> Option<String> {
    match value {
        Value::Null => None,
        Value::String(s) => clean(Some(s)),
        Value::Number(n) => clean(Some(&n.to_string())),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

/// The object of a request body, or an empty one.
pub fn object(value: &Value) -> &Map<String, Value> {
    static EMPTY: std::sync::LazyLock<Map<String, Value>> = std::sync::LazyLock::new(Map::new);
    value.as_object().unwrap_or(&EMPTY)
}

pub fn has(body: &Value, key: &str) -> bool {
    object(body).contains_key(key)
}

pub fn field<'a>(body: &'a Value, key: &str) -> Option<&'a Value> {
    object(body).get(key)
}

/// Trimmed text of a field; `None` when absent, null or empty.
pub fn field_text(body: &Value, key: &str) -> Option<String> {
    field(body, key).and_then(text)
}

/// `Some(None)` when the key is present and empty/null; `None` when the key is absent.
pub fn field_change(body: &Value, key: &str) -> Option<Option<String>> {
    if !has(body, key) {
        return None;
    }
    Some(field_text(body, key))
}

/// A field that may be a number or a string. An empty string and null are `None`.
pub fn parse_dec(value: Option<&Value>, name: &str) -> Result<Option<Dec4>> {
    let Some(value) = value else {
        return Ok(None);
    };
    match value {
        Value::Null => Ok(None),
        Value::String(s) if s.trim().is_empty() => Ok(None),
        Value::String(s) => Dec4::parse(s)
            .map(Some)
            .map_err(|e| Error::field(name, e.message)),
        Value::Number(n) => Dec4::parse(&n.to_string())
            .map(Some)
            .map_err(|e| Error::field(name, e.message)),
        _ => Err(Error::field(name, "Enter a number, like 12.50.")),
    }
}

pub fn field_dec(body: &Value, key: &str) -> Result<Option<Dec4>> {
    parse_dec(field(body, key), key)
}

/// Like [`field_dec`] but a present, non-null, non-empty value is required to parse.
pub fn required_dec(body: &Value, key: &str) -> Result<Option<Dec4>> {
    let value = field(body, key);
    let parsed = parse_dec(value, key)?;
    Ok(parsed)
}

/// An integer that may be a number or a string. Empty and null are `None`.
pub fn parse_i64(value: Option<&Value>, name: &str) -> Result<Option<i64>> {
    let Some(value) = value else {
        return Ok(None);
    };
    match value {
        Value::Null => Ok(None),
        Value::String(s) if s.trim().is_empty() => Ok(None),
        Value::String(s) => s
            .trim()
            .parse::<i64>()
            .map(Some)
            .map_err(|_| Error::field(name, "Enter a whole number.")),
        Value::Number(n) => n
            .as_i64()
            .map(Some)
            .ok_or_else(|| Error::field(name, "Enter a whole number.")),
        _ => Err(Error::field(name, "Enter a whole number.")),
    }
}

pub fn field_i64(body: &Value, key: &str) -> Result<Option<i64>> {
    parse_i64(field(body, key), key)
}

pub fn required_i64(body: &Value, key: &str) -> Result<Option<i64>> {
    field_i64(body, key)
}

/// A boolean or the text "true"/"1"/"yes"/"on".
pub fn parse_bool(value: Option<&Value>) -> Option<bool> {
    match value? {
        Value::Bool(b) => Some(*b),
        Value::Number(n) => n.as_i64().map(|i| i != 0),
        Value::String(s) => match s.trim().to_ascii_lowercase().as_str() {
            "true" | "1" | "yes" | "on" => Some(true),
            "false" | "0" | "no" | "off" | "" => Some(false),
            _ => None,
        },
        _ => None,
    }
}

pub fn field_bool(body: &Value, key: &str) -> Option<bool> {
    parse_bool(field(body, key))
}

/// A truthy query flag: "true", "1", "yes", "on".
pub fn query_flag(map: &BTreeMap<String, String>, key: &str) -> Option<bool> {
    map.get(key).map(|v| {
        matches!(
            v.trim().to_ascii_lowercase().as_str(),
            "true" | "1" | "yes" | "on"
        )
    })
}

/// The currency of the office, or EUR.
pub fn office_currency(r: &Reader) -> Result<String> {
    let code: String = r.setting("currency")?;
    let code = code.trim().to_ascii_uppercase();
    Ok(if code.is_empty() {
        "EUR".to_owned()
    } else {
        code
    })
}

/// A currency code in capital letters; the office currency when empty.
pub fn currency_or_office(r: &Reader, value: Option<String>) -> Result<String> {
    match value {
        Some(code) if !code.trim().is_empty() => Ok(code.trim().to_ascii_uppercase()),
        _ => office_currency(r),
    }
}

/// A currency code in capital letters; EUR when empty.
pub fn currency_or_eur(value: Option<String>) -> String {
    match value {
        Some(code) if !code.trim().is_empty() => code.trim().to_ascii_uppercase(),
        _ => "EUR".to_owned(),
    }
}

/// Check a currency code with three letters. Empty becomes the fallback.
pub fn currency_code(value: Option<String>, fallback: &str, field: &str) -> Result<String> {
    let code = match value {
        Some(code) if !code.trim().is_empty() => code.trim().to_ascii_uppercase(),
        _ => fallback.to_owned(),
    };
    if code.len() == 3 && code.bytes().all(|b| b.is_ascii_uppercase()) {
        Ok(code)
    } else {
        Err(Error::field(
            field,
            "A currency has three letters, like EUR.",
        ))
    }
}

/// The CSV delimiter of the office (setting `export_delimiter`).
pub fn export_delimiter(r: &Reader) -> char {
    let found: Option<String> = r
        .query_row(
            "SELECT export_delimiter FROM settings ORDER BY id LIMIT 1",
            [],
            |x| x.get(0),
        )
        .optional()
        .ok()
        .flatten();
    found.and_then(|d| d.chars().next()).unwrap_or(',')
}

/// `YYYY-MM-DD` to a day; a wrong text is an error of that field.
pub fn date_field(text: &str, field: &str) -> Result<Date> {
    Date::parse(text.trim()).map_err(|_| Error::field(field, "Enter a date, like 2026-03-04."))
}

/// Start and end of a date range. A day alone starts at 00:00:00Z and ends at 23:59:59Z.
/// A wrong text is ignored, as the old program did.
pub fn range(start: Option<&str>, end: Option<&str>) -> (Option<Instant>, Option<Instant>) {
    let start_at = start.and_then(|text| {
        let text = text.trim();
        if text.is_empty() {
            return None;
        }
        if text.len() == 10 {
            Date::parse(text).ok().map(|d| {
                Instant::parse(&format!("{d}T00:00:00Z")).unwrap_or_else(|_| Instant::from_unix(0))
            })
        } else {
            Instant::parse(text).ok()
        }
    });
    let end_at = end.and_then(|text| {
        let text = text.trim();
        if text.is_empty() {
            return None;
        }
        if text.len() == 10 {
            Date::parse(text).ok().map(|d| {
                Instant::parse(&format!("{d}T23:59:59Z")).unwrap_or_else(|_| Instant::from_unix(0))
            })
        } else {
            Instant::parse(text).ok()
        }
    });
    (start_at, end_at)
}

/// The office day of today.
pub fn today(r: &Reader) -> Result<Date> {
    r.today()
}

/// A number rounded to the cents of a currency.
pub fn money(value: Dec4, currency: &str) -> Result<Dec4> {
    value.round_currency(currency)
}

/// The value without its sign.
pub fn abs(value: Dec4) -> Result<Dec4> {
    if value.is_negative() {
        value.neg()
    } else {
        Ok(value)
    }
}

/// Log a created row and announce it.
pub fn announce(tx: &Tx, event: &str, id: i64) -> Result<()> {
    tx.event(event, serde_json::json!({ "id": id }))
}
