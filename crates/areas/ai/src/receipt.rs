//! Reading a receipt with the chosen AI service: a picture or its text goes to the provider, the
//! answer is parsed into a guess and shown to the person. Nothing is saved here.
//! The old program read receipts with Tesseract in `app/utils/ocr.py`; that path stays in the
//! expenses area, and this is the AI route the brief asks for.

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde::Serialize;
use serde_json::{Value, json};
use ts_rs::TS;
use twb_core::{Ctx, Date, Dec4, Error, Result, User};

use crate::llm;

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
pub struct ReceiptItem {
    pub description: String,
    pub amount: Dec4,
}

/// The fields read from a receipt (`ReceiptData` of the old OCR code).
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
pub struct ReceiptData {
    pub vendor: Option<String>,
    pub date: Option<Date>,
    pub total: Option<Dec4>,
    pub tax: Option<Dec4>,
    pub subtotal: Option<Dec4>,
    pub items: Vec<ReceiptItem>,
    pub currency: String,
    pub raw_text: String,
}

/// What the expense form is offered from the guess.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
pub struct ReceiptSuggestions {
    pub vendor: Option<String>,
    pub title: Option<String>,
    pub amount: Option<Dec4>,
    pub tax_amount: Option<Dec4>,
    pub expense_date: Option<Date>,
    pub currency_code: Option<String>,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct ReadReceiptReply {
    pub success: bool,
    pub source: String,
    pub receipt_data: ReceiptData,
    pub suggestions: ReceiptSuggestions,
}

pub fn suggestions_from(data: &ReceiptData) -> ReceiptSuggestions {
    ReceiptSuggestions {
        vendor: data.vendor.clone(),
        title: data.vendor.as_ref().map(|v| format!("Receipt from {v}")),
        amount: data.total,
        tax_amount: data.tax,
        expense_date: data.date,
        currency_code: Some(data.currency.clone()).filter(|c| !c.is_empty()),
    }
}

pub enum ReceiptInput<'a> {
    Text(&'a str),
    Image { name: &'a str, bytes: &'a [u8] },
}

fn amount_of(value: Option<&Value>) -> Option<Dec4> {
    match value? {
        Value::Number(n) => Dec4::parse(&n.to_string()).ok(),
        Value::String(s) => {
            let text = s.trim().replace(' ', "");
            if text.is_empty() {
                return None;
            }
            let mut normalized = text;
            if normalized.contains(',') && !normalized.contains('.') {
                normalized = normalized.replace(',', ".");
            }
            Dec4::parse(&normalized).ok()
        }
        _ => None,
    }
}

fn date_of(value: Option<&Value>) -> Option<Date> {
    let text = value?.as_str()?.trim();
    if text.is_empty() {
        return None;
    }
    let head: String = text.chars().take(10).collect();
    for format in ["%Y-%m-%d", "%d/%m/%Y", "%m/%d/%Y", "%d-%m-%Y"] {
        if let Ok(date) = chrono::NaiveDate::parse_from_str(&head, format) {
            return Some(Date::from_chrono(date));
        }
    }
    Date::parse(&head).ok()
}

fn text_of(value: Option<&Value>) -> Option<String> {
    value
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

fn find_object(content: &str) -> Option<Value> {
    let trimmed = content.trim();
    if let Ok(value) = serde_json::from_str::<Value>(trimmed)
        && value.is_object()
    {
        return Some(value);
    }
    // A code fence or prose around the object.
    let cleaned = trimmed.replace("```json", "").replace("```", "");
    let start = cleaned.find('{')?;
    let end = cleaned.rfind('}')?;
    if end <= start {
        return None;
    }
    let value: Value = serde_json::from_str(&cleaned[start..=end]).ok()?;
    value.is_object().then_some(value)
}

/// The JSON object in the model's answer becomes the receipt guess; anything missing stays null.
pub fn parse_reply(content: &str) -> ReceiptData {
    let object = find_object(content);
    let get = |key: &str| object.as_ref().and_then(|v| v.get(key));
    let vendor = text_of(get("vendor")).or_else(|| text_of(get("merchant")));
    let date = date_of(get("date"));
    let total = amount_of(get("total"));
    let tax = amount_of(get("tax"));
    let subtotal = amount_of(get("subtotal"));
    let currency = text_of(get("currency"))
        .map(|c| c.to_ascii_uppercase())
        .filter(|c| c.chars().count() == 3)
        .unwrap_or_else(|| "EUR".to_owned());
    let mut items = Vec::new();
    if let Some(Value::Array(list)) = get("items") {
        for item in list {
            let description = text_of(item.get("description"))
                .or_else(|| text_of(item.get("name")))
                .or_else(|| text_of(item.get("item")));
            let amount = amount_of(item.get("amount")).or_else(|| amount_of(item.get("price")));
            if let (Some(description), Some(amount)) = (description, amount) {
                items.push(ReceiptItem {
                    description,
                    amount,
                });
            }
        }
    }
    ReceiptData {
        vendor,
        date,
        total,
        tax,
        subtotal,
        items,
        currency,
        raw_text: content.trim().to_owned(),
    }
}

fn mime_of(name: &str) -> Option<&'static str> {
    let extension = name
        .rsplit_once('.')
        .map(|(_, e)| e.to_ascii_lowercase())
        .unwrap_or_default();
    match extension.as_str() {
        "png" => Some("image/png"),
        "jpg" | "jpeg" => Some("image/jpeg"),
        "gif" => Some("image/gif"),
        "webp" => Some("image/webp"),
        _ => None,
    }
}

const INSTRUCTIONS: &str = "Read this receipt. Return only a JSON object with keys: vendor (string or null), date (YYYY-MM-DD or null), total (number or null), tax (number or null), subtotal (number or null), currency (three-letter code), items (array of {\"description\": string, \"amount\": number}). Use null when a value is not clear. Do not invent values.";

/// Reads a receipt picture or text with the configured provider and returns the guess.
pub async fn read_receipt(
    c: &Ctx,
    _user: &User,
    input: ReceiptInput<'_>,
) -> Result<ReadReceiptReply> {
    let cfg = c.read(llm::config).await?;
    cfg.ensure_enabled()?;
    let (user_content, raw_input) = match input {
        ReceiptInput::Text(text) => {
            let text = text.trim();
            if text.is_empty() {
                return Err(Error::field(
                    "text",
                    "Paste the receipt text or choose a picture.",
                ));
            }
            (
                json!(format!("{INSTRUCTIONS}\n\nReceipt text:\n{text}")),
                text.to_owned(),
            )
        }
        ReceiptInput::Image { name, bytes } => {
            let Some(mime) = mime_of(name) else {
                return Err(Error::field(
                    "receipt_file",
                    "Upload a picture of the receipt (PNG, JPG, GIF or WEBP), or paste its text.",
                ));
            };
            if bytes.is_empty() {
                return Err(Error::field("receipt_file", "The file is empty."));
            }
            let encoded = STANDARD.encode(bytes);
            (
                json!([
                    {"type": "text", "text": INSTRUCTIONS},
                    {"type": "image_url", "image_url": {"url": format!("data:{mime};base64,{encoded}")}},
                ]),
                name.to_owned(),
            )
        }
    };
    let messages = json!([
        {
            "role": "system",
            "content": "You read receipts. Return only JSON. Do not guess values you cannot see."
        },
        {"role": "user", "content": user_content},
    ]);
    let content = llm::chat_completion(&c.app, &cfg, &messages, 900).await?;
    let mut data = parse_reply(&content);
    if data.raw_text.is_empty() {
        data.raw_text = raw_input;
    }
    let suggestions = suggestions_from(&data);
    Ok(ReadReceiptReply {
        success: true,
        source: "ai".to_owned(),
        receipt_data: data,
        suggestions,
    })
}
