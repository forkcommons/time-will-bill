//! Request bodies of the bills doors: JSON, or a form post with files (as the old pages sent them).

use twb_core::axum::body::to_bytes;
use twb_core::axum::extract::{FromRequest, Request};
use twb_core::serde_json::{Map, Value, json};
use twb_core::web::UploadedFile;
use twb_core::{Error, Result, Upload};

pub struct Body {
    pub value: Value,
    pub files: Vec<UploadedFile>,
}

/// A JSON object, a form post (with or without files), or one JSON field named `data`.
pub async fn read(req: Request) -> Result<Body> {
    let is_form = req
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.to_ascii_lowercase().starts_with("multipart/form-data"));
    if is_form {
        let upload = <Upload as FromRequest<()>>::from_request(req, &()).await?;
        let mut map = Map::new();
        if let Some(data) = upload.fields.get("data") {
            let parsed: Value = serde_json::from_str(data)
                .map_err(|_| Error::invalid("The form could not be read."))?;
            if let Some(object) = parsed.as_object() {
                for (key, value) in object {
                    map.insert(key.clone(), value.clone());
                }
            }
        } else {
            for (key, value) in &upload.fields {
                map.insert(key.clone(), Value::String(value.clone()));
            }
        }
        return Ok(Body {
            value: Value::Object(map),
            files: upload.files,
        });
    }
    let bytes = to_bytes(req.into_body(), 20 * 1024 * 1024)
        .await
        .map_err(|_| Error::invalid("The body could not be read."))?;
    if bytes.is_empty() {
        return Ok(Body {
            value: json!({}),
            files: Vec::new(),
        });
    }
    let value: Value =
        serde_json::from_slice(&bytes).map_err(|_| Error::invalid("The body must be JSON."))?;
    if !value.is_object() {
        return Err(Error::invalid("The body must be a JSON object."));
    }
    Ok(Body {
        value,
        files: Vec::new(),
    })
}

/// Reads a JSON object with an optional file: for doors that are JSON or a form with one file.
pub async fn optional_json(req: Request) -> Result<Body> {
    read(req).await
}

pub fn find_file<'a>(files: &'a [UploadedFile], field: &str) -> Option<&'a UploadedFile> {
    files
        .iter()
        .find(|f| f.field == field && !f.name.trim().is_empty() && !f.bytes.is_empty())
}

/// A text field of the object, trimmed; empty text is `None`.
pub fn text(value: &Value, key: &str) -> Option<String> {
    match value.get(key) {
        Some(Value::String(s)) => Some(s.trim().to_owned()).filter(|s| !s.is_empty()),
        Some(Value::Number(n)) => Some(n.to_string()),
        _ => None,
    }
}

pub fn raw_text(value: &Value, key: &str) -> Option<String> {
    match value.get(key) {
        Some(Value::String(s)) => Some(s.clone()),
        Some(Value::Number(n)) => Some(n.to_string()),
        _ => None,
    }
}

/// An id field; empty text or null is `None`. A text that is not a number is refused at its field.
pub fn id(value: &Value, key: &str) -> Result<Option<i64>> {
    match value.get(key) {
        None | Some(Value::Null) | Some(Value::Bool(_)) => Ok(None),
        Some(Value::Number(n)) => n
            .as_i64()
            .map(Some)
            .ok_or_else(|| Error::field(key, "Unknown choice.")),
        Some(Value::String(s)) => {
            let s = s.trim();
            if s.is_empty() {
                Ok(None)
            } else {
                s.parse::<i64>()
                    .map(Some)
                    .map_err(|_| Error::field(key, "Unknown choice."))
            }
        }
        Some(_) => Err(Error::field(key, "Unknown choice.")),
    }
}

/// A switch or checkbox of a form: `1`, `true`, `on`, `yes` are yes.
pub fn flag(value: &Value, key: &str) -> bool {
    match value.get(key) {
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_i64() == Some(1),
        Some(Value::String(s)) => matches!(
            s.trim().to_ascii_lowercase().as_str(),
            "1" | "true" | "on" | "yes" | "y"
        ),
        _ => false,
    }
}

/// A money amount from text or a number: a number above 0, to the cent of the currency.
pub fn amount(value: &Value, key: &str) -> Result<twb_core::Dec4> {
    let raw = raw_text(value, key)
        .map(|t| t.trim().to_owned())
        .filter(|t| !t.is_empty())
        .ok_or_else(|| Error::field(key, "This field is required."))?;
    let parsed = twb_core::Dec4::parse(&raw).map_err(|_| Error::field(key, "Invalid amount"))?;
    if parsed <= twb_core::Dec4::ZERO {
        return Err(Error::field(key, "Amount must be positive"));
    }
    parsed.round_to(2)
}

/// A date field; required unless `optional`.
pub fn date(value: &Value, key: &str, optional: bool) -> Result<Option<twb_core::Date>> {
    match text(value, key) {
        None if optional => Ok(None),
        None => Err(Error::field(key, "This field is required.")),
        Some(t) => twb_core::Date::parse(&t)
            .map(Some)
            .map_err(|_| Error::field(key, "Invalid date format")),
    }
}
