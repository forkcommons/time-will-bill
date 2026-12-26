//! The Peppol Bridge: provider adapters and the bridge HTTP contract, done in Rust.

use std::fmt;
use std::sync::Mutex;
use std::time::Instant;

use base64::Engine as _;
use serde_json::{Map, Value, json};
use twb_core::http::{Method, Request};
use twb_core::{App, Reader, Result as CoreResult};

use crate::transport::PEPPOL_INVOICE_DOCUMENT_TYPE;
use crate::transport::PEPPOL_INVOICE_PROCESS;
use crate::util::sha256_hex;

#[derive(Debug, Clone)]
pub struct ProviderError {
    pub message: String,
}

impl ProviderError {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl fmt::Display for ProviderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for ProviderError {}

impl From<twb_core::Error> for ProviderError {
    fn from(e: twb_core::Error) -> Self {
        ProviderError::new(e.message)
    }
}

#[derive(Debug, Clone)]
pub struct ProviderSendResult {
    pub message_id: Option<String>,
    pub raw: Value,
}

/// The bridge configuration, read from the office settings.
#[derive(Debug, Clone, Default)]
pub struct BridgeConfig {
    pub provider: String,
    pub bridge_auth_token: Option<String>,
    pub timeout_s: f64,
    pub einvoice_base_url: String,
    pub einvoice_api_key: Option<String>,
    pub peppyrus_base_url: String,
    pub peppyrus_api_key: Option<String>,
    pub getpeppr_base_url: String,
    pub getpeppr_api_key: Option<String>,
    pub letspeppol_base_url: String,
    pub letspeppol_client_id: Option<String>,
    pub letspeppol_client_secret: Option<String>,
    pub letspeppol_peppol_id: Option<String>,
    pub letspeppol_token_url: Option<String>,
    pub generic_forward_url: Option<String>,
    pub generic_forward_token: Option<String>,
}

fn clean(value: &str) -> Option<String> {
    let t = value.trim();
    if t.is_empty() {
        None
    } else {
        Some(t.to_owned())
    }
}

fn text(r: &Reader, key: &str, default: &str) -> String {
    r.setting::<String>(key)
        .ok()
        .map(|v| v.trim().to_owned())
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| default.to_owned())
}

fn secret(r: &Reader, key: &str) -> Option<String> {
    clean(&r.secret_setting(key).unwrap_or_default())
}

/// Read the bridge settings from the database.
pub fn load_config(r: &Reader) -> BridgeConfig {
    let timeout = r
        .setting::<i64>("peppol_access_point_timeout")
        .ok()
        .filter(|v| *v > 0)
        .unwrap_or(30) as f64;
    let office = crate::data::office(r).unwrap_or_default();
    BridgeConfig {
        provider: {
            let p = office.peppol_provider.trim().to_lowercase();
            if p.is_empty() {
                "generic_custom".to_owned()
            } else {
                p
            }
        },
        bridge_auth_token: clean(&office.peppol_access_point_token),
        timeout_s: timeout,
        einvoice_base_url: text(r, "einvoice_base_url", "https://api.e-invoice.be")
            .trim_end_matches('/')
            .to_owned(),
        einvoice_api_key: secret(r, "einvoice_api_key"),
        peppyrus_base_url: text(r, "peppyrus_base_url", "https://api.peppyrus.be/v1")
            .trim_end_matches('/')
            .to_owned(),
        peppyrus_api_key: secret(r, "peppyrus_api_key"),
        getpeppr_base_url: text(r, "getpeppr_base_url", "https://api.getpeppr.dev/v1")
            .trim_end_matches('/')
            .to_owned(),
        getpeppr_api_key: secret(r, "getpeppr_api_key"),
        letspeppol_base_url: text(r, "letspeppol_base_url", "https://be.letspeppol.org")
            .trim_end_matches('/')
            .to_owned(),
        letspeppol_client_id: clean(&text(r, "letspeppol_client_id", "")),
        letspeppol_client_secret: secret(r, "letspeppol_client_secret"),
        letspeppol_peppol_id: clean(&text(r, "letspeppol_peppol_id", "")),
        letspeppol_token_url: clean(&text(r, "letspeppol_token_url", "")),
        generic_forward_url: clean(&text(r, "generic_forward_url", "")),
        generic_forward_token: secret(r, "generic_forward_token"),
    }
}

fn response_json(reply: &twb_core::http::Reply) -> Value {
    let content_type = reply
        .headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("content-type"))
        .map(|(_, v)| v.to_ascii_lowercase())
        .unwrap_or_default();
    if content_type.contains("application/json") {
        reply
            .json()
            .unwrap_or_else(|_| json!({"raw": reply.text()}))
    } else {
        json!({"raw": reply.text()})
    }
}

fn json_text(data: &Value) -> String {
    data.as_str()
        .map(str::to_owned)
        .unwrap_or_else(|| data.to_string())
}

fn percent_encode(text: &str) -> String {
    let mut out = String::new();
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn timeout(req: Request, seconds: f64) -> Request {
    let mut req = req;
    if seconds > 0.0 {
        req.timeout = Some(std::time::Duration::from_secs_f64(seconds));
    }
    req
}

pub struct EInvoiceProvider {
    pub base_url: String,
    pub api_key: String,
    pub timeout_s: f64,
}

impl EInvoiceProvider {
    fn headers(&self) -> Vec<(String, String)> {
        vec![(
            "Authorization".to_owned(),
            format!("Bearer {}", self.api_key),
        )]
    }

    pub async fn test_credentials(&self, app: &App) -> std::result::Result<Value, ProviderError> {
        let url = format!("{}/api/me/", self.base_url);
        let mut req = Request::get(&url);
        for (k, v) in self.headers() {
            req = req.header(k, v);
        }
        let req = timeout(req, self.timeout_s);
        let reply = app.send(req).await.map_err(|e| {
            ProviderError::new(format!("Failed to reach e-invoice.be: {}", e.message))
        })?;
        if reply.status >= 400 {
            return Err(ProviderError::new(format!(
                "e-invoice.be returned HTTP {}: {}",
                reply.status,
                reply.text()
            )));
        }
        Ok(reply
            .json()
            .unwrap_or_else(|_| json!({"raw": reply.text()})))
    }

    async fn create_document_from_ubl(
        &self,
        app: &App,
        ubl_xml: &str,
        filename: &str,
    ) -> std::result::Result<Value, ProviderError> {
        let url = format!("{}/api/documents/ubl", self.base_url);
        let boundary = format!("twb-boundary-{}", twb_core::auth::random_token());
        let mut body = Vec::new();
        body.extend_from_slice(
            format!(
                "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{filename}\"\r\nContent-Type: application/xml\r\n\r\n"
            )
            .as_bytes(),
        );
        body.extend_from_slice(ubl_xml.as_bytes());
        body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
        let mut req = Request::post(&url).header(
            "Content-Type",
            format!("multipart/form-data; boundary={boundary}"),
        );
        for (k, v) in self.headers() {
            req = req.header(k, v);
        }
        let mut req = timeout(req, self.timeout_s);
        req.body = body;
        let reply = app.send(req).await.map_err(|e| {
            ProviderError::new(format!(
                "Failed to call e-invoice.be /api/documents/ubl: {}",
                e.message
            ))
        })?;
        if reply.status >= 400 {
            return Err(ProviderError::new(format!(
                "e-invoice.be returned HTTP {}: {}",
                reply.status,
                reply.text()
            )));
        }
        reply.json().map_err(|_| {
            ProviderError::new(format!(
                "e-invoice.be returned non-JSON response ({})",
                reply.text().chars().take(500).collect::<String>()
            ))
        })
    }

    pub async fn send_ubl(
        &self,
        app: &App,
        ubl_xml: &str,
        document_id: &str,
    ) -> std::result::Result<ProviderSendResult, ProviderError> {
        let filename = format!(
            "{}.xml",
            if document_id.trim().is_empty() {
                "invoice"
            } else {
                document_id.trim()
            }
        );
        let created = self
            .create_document_from_ubl(app, ubl_xml, &filename)
            .await?;
        let mut doc_id: Option<String> = None;
        if let Some(obj) = created.as_object() {
            for key in ["id", "document_id", "documentId"] {
                if let Some(v) = obj.get(key).filter(|v| !v.is_null())
                    && json_text(v) != "null"
                {
                    doc_id = Some(json_text(v));
                    break;
                }
            }
            if doc_id.is_none()
                && let Some(doc) = obj.get("document").and_then(Value::as_object)
            {
                for key in ["id", "document_id"] {
                    if let Some(v) = doc.get(key).filter(|v| !v.is_null()) {
                        doc_id = Some(json_text(v));
                        break;
                    }
                }
            }
        }
        let Some(doc_id) = doc_id else {
            return Err(ProviderError::new(format!(
                "e-invoice.be did not return a document id: {created}"
            )));
        };
        let url = format!("{}/api/documents/{doc_id}/send", self.base_url);
        let mut req = Request::post(&url);
        for (k, v) in self.headers() {
            req = req.header(k, v);
        }
        let req = timeout(req, self.timeout_s);
        let reply = app.send(req).await.map_err(|e| {
            ProviderError::new(format!("Failed to call e-invoice.be send: {}", e.message))
        })?;
        if reply.status >= 400 {
            return Err(ProviderError::new(format!(
                "e-invoice.be returned HTTP {}: {}",
                reply.status,
                reply.text()
            )));
        }
        let sent = reply
            .json()
            .unwrap_or_else(|_| json!({"raw": reply.text()}));
        let message_id = sent
            .as_object()
            .and_then(|o| {
                ["message_id", "messageId", "id"]
                    .iter()
                    .find_map(|k| o.get(*k).filter(|v| !v.is_null()).map(json_text))
            })
            .or_else(|| Some(doc_id.clone()));
        Ok(ProviderSendResult {
            message_id,
            raw: json!({"created": created, "sent": sent}),
        })
    }
}

pub struct PeppyrusProvider {
    pub base_url: String,
    pub api_key: String,
    pub timeout_s: f64,
}

impl PeppyrusProvider {
    fn headers(&self) -> Vec<(String, String)> {
        vec![
            ("X-Api-Key".to_owned(), self.api_key.clone()),
            ("Content-Type".to_owned(), "application/json".to_owned()),
        ]
    }

    pub async fn test_credentials(&self, app: &App) -> std::result::Result<Value, ProviderError> {
        let url = format!("{}/organization/info", self.base_url);
        let mut req = Request::get(&url);
        for (k, v) in self.headers() {
            req = req.header(k, v);
        }
        let req = timeout(req, self.timeout_s);
        let reply = app
            .send(req)
            .await
            .map_err(|e| ProviderError::new(format!("Failed to reach Peppyrus: {}", e.message)))?;
        if reply.status >= 400 {
            return Err(ProviderError::new(format!(
                "Peppyrus returned HTTP {}: {}",
                reply.status,
                reply.text()
            )));
        }
        Ok(reply
            .json()
            .unwrap_or_else(|_| json!({"raw": reply.text()})))
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn send_ubl(
        &self,
        app: &App,
        ubl_xml: &str,
        sender_endpoint_id: &str,
        sender_scheme_id: &str,
        recipient_endpoint_id: &str,
        recipient_scheme_id: &str,
        document_id: &str,
        document_type_id: &str,
        process_id: &str,
    ) -> std::result::Result<ProviderSendResult, ProviderError> {
        let url = format!("{}/message", self.base_url);
        let mut document_type_id = document_type_id.to_owned();
        if !document_type_id.is_empty() && !document_type_id.starts_with("busdox-docid-qns::") {
            document_type_id = format!("busdox-docid-qns::{document_type_id}");
        }
        let mut process_id = process_id.to_owned();
        if !process_id.is_empty() && !process_id.starts_with("cenbii-procid-ubl::") {
            process_id = format!("cenbii-procid-ubl::{process_id}");
        }
        let sender = if sender_scheme_id.is_empty() {
            sender_endpoint_id.to_owned()
        } else {
            format!("{sender_scheme_id}:{sender_endpoint_id}")
        };
        let recipient = if recipient_scheme_id.is_empty() {
            recipient_endpoint_id.to_owned()
        } else {
            format!("{recipient_scheme_id}:{recipient_endpoint_id}")
        };
        let payload = json!({
            "sender": sender,
            "recipient": recipient,
            "documentType": document_type_id,
            "processType": process_id,
            "fileName": format!("{}.xml", if document_id.trim().is_empty() { "invoice" } else { document_id.trim() }),
            "fileContent": base64::engine::general_purpose::STANDARD.encode(ubl_xml.as_bytes()),
        });
        let mut req = Request::post(&url);
        for (k, v) in self.headers() {
            req = req.header(k, v);
        }
        let req = timeout(req, self.timeout_s);
        let req = req.json(&payload)?;
        let reply = app.send(req).await.map_err(|e| {
            ProviderError::new(format!("Failed to call Peppyrus /message: {}", e.message))
        })?;
        if reply.status >= 400 {
            return Err(ProviderError::new(format!(
                "Peppyrus returned HTTP {}: {}",
                reply.status,
                reply.text()
            )));
        }
        let data = reply
            .json()
            .unwrap_or_else(|_| json!({"raw": reply.text()}));
        let message_id = data.as_object().and_then(|o| {
            ["id", "message_id", "messageId"]
                .iter()
                .find_map(|k| o.get(*k).filter(|v| !v.is_null()).map(json_text))
        });
        Ok(ProviderSendResult {
            message_id,
            raw: data,
        })
    }

    pub async fn get_status(
        &self,
        app: &App,
        message_id: &str,
    ) -> std::result::Result<Value, ProviderError> {
        let url = format!("{}/message/{message_id}", self.base_url);
        let mut req = Request::get(&url);
        for (k, v) in self.headers() {
            req = req.header(k, v);
        }
        let req = timeout(req, self.timeout_s);
        let reply = app.send(req).await.map_err(|e| {
            ProviderError::new(format!(
                "Failed to call Peppyrus /message/{{id}}: {}",
                e.message
            ))
        })?;
        if reply.status >= 400 {
            return Err(ProviderError::new(format!(
                "Peppyrus returned HTTP {}: {}",
                reply.status,
                reply.text()
            )));
        }
        let mut data: Value = reply.json().map_err(|_| {
            ProviderError::new(format!(
                "Peppyrus returned non-JSON status: {}",
                reply.text().chars().take(200).collect::<String>()
            ))
        })?;
        if let Some(obj) = data.as_object_mut() {
            obj.remove("fileContent");
        }
        let folder = data
            .as_object()
            .and_then(|o| o.get("folder"))
            .and_then(Value::as_str)
            .map(|f| f.trim().to_lowercase())
            .filter(|f| !f.is_empty());
        let mut out = json!({"folder": folder, "raw": data});
        if folder.as_deref() == Some("failed") {
            let report_url = format!("{url}/report");
            let mut rep_req = Request::get(&report_url);
            for (k, v) in self.headers() {
                rep_req = rep_req.header(k, v);
            }
            let rep_req = timeout(rep_req, self.timeout_s);
            if let Ok(rep) = app.send(rep_req).await
                && rep.status < 400
                && let Ok(report) = rep.json::<Value>()
            {
                let rules = report
                    .get("validationRules")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();
                let fatal: Vec<Value> = rules
                    .into_iter()
                    .filter(|r| {
                        r.get("type")
                            .and_then(Value::as_str)
                            .map(|t| t.to_uppercase() == "FATAL")
                            .unwrap_or(false)
                    })
                    .map(|r| {
                        json!({
                            "id": r.get("id").and_then(Value::as_str).filter(|s| !s.is_empty()).unwrap_or("XSD"),
                            "message": r.get("message").and_then(Value::as_str).unwrap_or("").chars().take(300).collect::<String>(),
                        })
                    })
                    .collect();
                out["fatal_rules"] = Value::Array(fatal);
            }
        }
        Ok(out)
    }
}

fn utc_day() -> String {
    chrono::Utc::now().format("%Y%m%d").to_string()
}

fn drop_attachment_refs(ubl_xml: &str) -> String {
    let mut out = String::with_capacity(ubl_xml.len());
    let mut rest = ubl_xml;
    while let Some(pos) = rest.find("AdditionalDocumentReference") {
        let Some(open_start) = rest[..pos].rfind('<') else {
            break;
        };
        if rest[open_start..].starts_with("</") {
            out.push_str(&rest[..pos + "AdditionalDocumentReference".len()]);
            rest = &rest[pos + "AdditionalDocumentReference".len()..];
            continue;
        }
        let Some(open_end) = rest[open_start..].find('>').map(|p| open_start + p) else {
            break;
        };
        let open_tag = &rest[open_start..=open_end];
        // The tag name with its prefix: `<cac:AdditionalDocumentReference ...>`.
        let name_end = open_tag
            .find(|c: char| c.is_whitespace() || c == '>' || c == '/')
            .unwrap_or(open_tag.len());
        let tag_name = &open_tag[1..name_end];
        let closing = format!("</{tag_name}>");
        let self_closing = open_tag.trim_end().ends_with("/>");
        let (element_end, next) = if self_closing {
            (open_end + 1, open_end + 1)
        } else {
            let Some(close_pos) = rest[open_end..].find(&closing) else {
                break;
            };
            let close_at = open_end + close_pos;
            (close_at + closing.len(), close_at + closing.len())
        };
        out.push_str(&rest[..open_start]);
        let element = &rest[open_start..element_end];
        if !element.contains("EmbeddedDocumentBinaryObject") {
            out.push_str(element);
        }
        rest = &rest[next..];
    }
    out.push_str(rest);
    out
}

fn collapse_between_tags(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < bytes.len() {
        let c = bytes[i] as char;
        out.push(c);
        if c == '>' {
            let mut j = i + 1;
            while j < bytes.len() && (bytes[j] as char).is_ascii_whitespace() {
                j += 1;
            }
            if j < bytes.len() && bytes[j] == b'<' {
                i = j;
                continue;
            }
        }
        i += 1;
    }
    out
}

/// The UBL without embedded attachments and whitespace between tags.
pub fn invoice_fingerprint(ubl_xml: &str) -> String {
    collapse_between_tags(&drop_attachment_refs(ubl_xml))
        .trim()
        .to_owned()
}

/// The idempotency key names the invoice (without attachments), its recipient and the UTC day.
pub fn idempotency_key(ubl_xml: &str, filename: &str, peppol_id: &str, day: &str) -> String {
    let canonical = invoice_fingerprint(ubl_xml);
    let digest = sha256_hex(&format!("{peppol_id}\n{filename}\n{canonical}"));
    format!("timetracker-peppol-bridge-{day}-{digest}")
}

pub struct GetpepprProvider {
    pub base_url: String,
    pub api_key: String,
    pub timeout_s: f64,
    /// For tests: the UTC day of the idempotency key.
    pub day_override: Option<String>,
}

impl GetpepprProvider {
    pub fn new(
        base_url: &str,
        api_key: &str,
        timeout_s: f64,
    ) -> std::result::Result<Self, ProviderError> {
        let base_url = base_url.trim().trim_end_matches('/').to_owned();
        let url = twb_core::http::Url::parse(&base_url).map_err(|_| {
            ProviderError::new(
                "GETPEPPR_BASE_URL must use https (plain http is accepted for localhost only)",
            )
        })?;
        let host = url.host_str().unwrap_or("").to_lowercase();
        let scheme = url.scheme();
        if !(scheme == "https"
            || (scheme == "http" && matches!(host.as_str(), "localhost" | "127.0.0.1" | "::1")))
        {
            return Err(ProviderError::new(
                "GETPEPPR_BASE_URL must use https (plain http is accepted for localhost only)",
            ));
        }
        Ok(Self {
            base_url,
            api_key: api_key.to_owned(),
            timeout_s,
            day_override: None,
        })
    }

    fn headers(&self) -> Vec<(String, String)> {
        vec![
            (
                "Authorization".to_owned(),
                format!("Bearer {}", self.api_key),
            ),
            ("Accept".to_owned(), "application/json".to_owned()),
        ]
    }

    async fn get_json(
        &self,
        app: &App,
        path: &str,
        what: &str,
    ) -> std::result::Result<Value, ProviderError> {
        let url = format!("{}{}", self.base_url, path);
        let mut req = Request::get(&url);
        for (k, v) in self.headers() {
            req = req.header(k, v);
        }
        let req = timeout(req, self.timeout_s);
        let reply = app.send(req).await.map_err(|e| {
            ProviderError::new(format!("Failed to reach getpeppr {what}: {}", e.message))
        })?;
        if reply.status >= 400 {
            return Err(ProviderError::new(format!(
                "getpeppr returned HTTP {}: {}",
                reply.status,
                reply.text().chars().take(500).collect::<String>()
            )));
        }
        let data: Value = reply.json().map_err(|_| {
            ProviderError::new(format!(
                "getpeppr returned non-JSON response: {}",
                reply.text().chars().take(200).collect::<String>()
            ))
        })?;
        if !data.is_object() {
            return Err(ProviderError::new(
                "getpeppr returned an unexpected response shape",
            ));
        }
        Ok(data)
    }

    pub async fn test_credentials(&self, app: &App) -> std::result::Result<Value, ProviderError> {
        let data = self.get_json(app, "/identity", "/identity").await?;
        let le = data.get("legalEntity").and_then(Value::as_object);
        let identifiers: Vec<Value> = data
            .get("identifiers")
            .and_then(Value::as_array)
            .map(|list| {
                list.iter()
                    .filter_map(Value::as_object)
                    .map(|i| {
                        json!({
                            "scheme": i.get("scheme").cloned().unwrap_or(Value::Null),
                            "value": i.get("value").cloned().unwrap_or(Value::Null),
                            "status": i.get("status").cloned().unwrap_or(Value::Null),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        Ok(json!({
            "environment": data.get("environment").cloned().unwrap_or(Value::Null),
            "legal_entity": le.map(|le| json!({
                "company_name": le.get("companyName").cloned().unwrap_or(Value::Null),
                "country": le.get("country").cloned().unwrap_or(Value::Null),
            })).unwrap_or(Value::Null),
            "identifiers": identifiers,
        }))
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn send_ubl(
        &self,
        app: &App,
        ubl_xml: &str,
        recipient_endpoint_id: &str,
        recipient_scheme_id: &str,
        document_id: &str,
    ) -> std::result::Result<ProviderSendResult, ProviderError> {
        let filename = format!(
            "{}.xml",
            if document_id.trim().is_empty() {
                "invoice"
            } else {
                document_id.trim()
            }
        );
        let peppol_id = format!("{recipient_scheme_id}:{recipient_endpoint_id}");
        let body = json!({
            "file": base64::engine::general_purpose::STANDARD.encode(ubl_xml.as_bytes()),
            "filename": filename,
            "to": {"peppolId": peppol_id},
        });
        let day = self.day_override.clone().unwrap_or_else(utc_day);
        let key = idempotency_key(ubl_xml, &filename, &peppol_id, &day);
        let url = format!("{}/invoices/import", self.base_url);
        let mut req = Request::post(&url);
        for (k, v) in self.headers() {
            req = req.header(k, v);
        }
        req = req
            .header("Content-Type", "application/json")
            .header("Idempotency-Key", key);
        let req = timeout(req, self.timeout_s);
        let req = req.json(&body)?;
        let reply = app.send(req).await.map_err(|e| {
            ProviderError::new(format!(
                "Failed to call getpeppr /invoices/import: {}",
                e.message
            ))
        })?;
        if reply.status >= 400 {
            return Err(ProviderError::new(format!(
                "getpeppr returned HTTP {}: {}",
                reply.status,
                reply.text().chars().take(500).collect::<String>()
            )));
        }
        let data: Value = reply.json().map_err(|_| {
            ProviderError::new(format!(
                "getpeppr returned non-JSON response: {}",
                reply.text().chars().take(200).collect::<String>()
            ))
        })?;
        if !data.is_object() {
            return Err(ProviderError::new(
                "getpeppr returned an unexpected response shape",
            ));
        }
        let message_id = data
            .get("providerDocumentId")
            .or_else(|| data.get("id"))
            .filter(|v| !v.is_null())
            .map(json_text);
        let Some(message_id) = message_id else {
            return Err(ProviderError::new(format!(
                "getpeppr did not return a document id: {data}"
            )));
        };
        Ok(ProviderSendResult {
            message_id: Some(message_id),
            raw: data,
        })
    }

    pub async fn get_status(
        &self,
        app: &App,
        message_id: &str,
    ) -> std::result::Result<Value, ProviderError> {
        let path = format!("/invoices/{}", percent_encode(message_id));
        let data = self.get_json(app, &path, "/invoices/{id}").await?;
        let status = data
            .get("status")
            .and_then(Value::as_str)
            .map(|s| s.trim().to_lowercase())
            .unwrap_or_default();
        let folder: Option<&str> = match status.as_str() {
            "submitted" => Some("outbox"),
            "delivered"
            | "acknowledged"
            | "in_process"
            | "under_query"
            | "conditionally_accepted"
            | "accepted"
            | "rejected"
            | "paid"
            | "partially_paid" => Some("sent"),
            "failed" | "no_action" => Some("failed"),
            _ => None,
        };
        let mut raw = Map::new();
        for key in [
            "providerDocumentId",
            "submissionId",
            "number",
            "environment",
            "updatedAt",
        ] {
            raw.insert(
                key.to_owned(),
                data.get(key).cloned().unwrap_or(Value::Null),
            );
        }
        let mut out = json!({
            "folder": folder,
            "status": if status.is_empty() { Value::Null } else { Value::String(status.clone()) },
            "raw": Value::Object(raw),
        });
        if folder == Some("failed") {
            let (rule_id, message) = if status == "no_action" {
                (
                    "getpeppr:no_recipient",
                    format!(
                        "The recipient of document {message_id} was not found on the Peppol network; check its Peppol ID"
                    ),
                )
            } else {
                (
                    "getpeppr:failed",
                    format!(
                        "getpeppr could not deliver document {message_id} to the recipient's access point"
                    ),
                )
            };
            out["fatal_rules"] = json!([{"id": rule_id, "message": message}]);
        }
        Ok(out)
    }
}

const OUTBOX_STATUSES: &[&str] = &[
    "pending",
    "scheduled",
    "queued",
    "created",
    "new",
    "to_send",
    "tosend",
    "waiting",
    "retry",
    "retrying",
];
const SENT_STATUSES: &[&str] = &[
    "sent",
    "delivered",
    "processed",
    "success",
    "ok",
    "completed",
    "done",
    "acknowledged",
    "accepted",
];
const FAILED_STATUSES: &[&str] = &[
    "failed",
    "error",
    "fatal",
    "cancelled",
    "canceled",
    "rejected",
    "unregistered",
    "unauthorized",
];

fn peppol_id(scheme_id: &str, endpoint_id: &str) -> String {
    let scheme = scheme_id.trim();
    let endpoint = endpoint_id.trim();
    if scheme.is_empty() {
        return endpoint.to_owned();
    }
    if endpoint.starts_with(&format!("{scheme}:")) {
        return endpoint.to_owned();
    }
    format!("{scheme}:{endpoint}")
}

fn document_type(ubl_xml: &str, document_type_id: &str) -> &'static str {
    let type_id = document_type_id.to_lowercase();
    let snip: String = ubl_xml.chars().take(500).collect::<String>().to_lowercase();
    if type_id.contains("creditnote") || snip.contains("<creditnote") {
        return "CREDIT_NOTE";
    }
    let compact = type_id.replace([':', '-'], "");
    if compact.contains("selfbillingcreditnote") {
        return "SELF_BILLING_CREDIT_NOTE";
    }
    if compact.contains("selfbilling") || type_id.contains("self-billing") {
        return "SELF_BILLING_INVOICE";
    }
    "INVOICE"
}

pub struct LetsPeppolProvider {
    pub base_url: String,
    pub client_id: String,
    pub client_secret: String,
    pub peppol_id: String,
    pub timeout_s: f64,
    pub token_url: String,
    token: Mutex<Option<(String, Instant)>>,
}

impl LetsPeppolProvider {
    pub fn new(
        base_url: &str,
        client_id: &str,
        client_secret: &str,
        peppol_id: &str,
        timeout_s: f64,
        token_url: Option<&str>,
    ) -> Self {
        let base_url = base_url.trim().trim_end_matches('/').to_owned();
        let token_url = token_url
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| format!("{base_url}/kyc/auth/oauth2/token"));
        Self {
            base_url,
            client_id: client_id.to_owned(),
            client_secret: client_secret.to_owned(),
            peppol_id: peppol_id.trim().to_owned(),
            timeout_s,
            token_url: token_url.trim_end_matches('/').to_owned(),
            token: Mutex::new(None),
        }
    }

    fn clear_token(&self) {
        *self.token.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }

    async fn access_token(&self, app: &App) -> std::result::Result<String, ProviderError> {
        if let Some((token, at)) = self.token.lock().unwrap_or_else(|e| e.into_inner()).clone()
            && at.elapsed().as_secs() < 300
        {
            return Ok(token);
        }
        let body = "grant_type=client_credentials&scope=service";
        let basic = base64::engine::general_purpose::STANDARD
            .encode(format!("{}:{}", self.client_id, self.client_secret));
        let mut req = Request::post(&self.token_url)
            .header("Accept", "application/json")
            .header("Content-Type", "application/x-www-form-urlencoded")
            .header("Authorization", format!("Basic {basic}"));
        req.timeout = Some(std::time::Duration::from_secs_f64(self.timeout_s.max(1.0)));
        req.body = body.as_bytes().to_vec();
        let reply = app.send(req).await.map_err(|e| {
            ProviderError::new(format!(
                "Failed to reach Let’s Peppol token endpoint: {}",
                e.message
            ))
        })?;
        if reply.status >= 400 {
            return Err(ProviderError::new(format!(
                "Let’s Peppol token HTTP {}: {}",
                reply.status,
                reply.text().chars().take(500).collect::<String>()
            )));
        }
        let data: Value = reply
            .json()
            .map_err(|_| ProviderError::new("Let’s Peppol token response was not JSON"))?;
        let token = data
            .get("access_token")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .map(str::to_owned)
            .ok_or_else(|| {
                ProviderError::new("Let’s Peppol token response missing access_token")
            })?;
        let ttl = data
            .get("expires_in")
            .and_then(|v| {
                v.as_f64()
                    .or_else(|| v.as_str().and_then(|s| s.parse().ok()))
            })
            .unwrap_or(300.0)
            .max(30.0);
        *self.token.lock().unwrap_or_else(|e| e.into_inner()) =
            Some((token.clone(), Instant::now()));
        // The stored instant is when it was made; a token lives `ttl` seconds.
        // Keep the effective expiry in a second slot by sleeping logic: use ttl capped at 290s.
        if ttl < 300.0 {
            // Mark the start earlier so that the token is renewed after its shorter life.
            let started = Instant::now() - std::time::Duration::from_secs((300.0 - ttl) as u64);
            *self.token.lock().unwrap_or_else(|e| e.into_inner()) = Some((token.clone(), started));
        }
        Ok(token)
    }

    fn headers(&self, token: &str, json_body: bool) -> Vec<(String, String)> {
        let mut headers = vec![
            ("Authorization".to_owned(), format!("Bearer {token}")),
            ("Accept".to_owned(), "application/json".to_owned()),
        ];
        if json_body {
            headers.push(("Content-Type".to_owned(), "application/json".to_owned()));
        }
        headers
    }

    #[allow(clippy::too_many_arguments)]
    async fn request(
        &self,
        app: &App,
        method: Method,
        path: &str,
        what: &str,
        json_body: Option<&Value>,
        params: &[(&str, &str)],
        expect_json: bool,
    ) -> std::result::Result<Value, ProviderError> {
        let token = self.access_token(app).await?;
        let mut url = format!("{}{}", self.base_url, path);
        if !params.is_empty() {
            let query: Vec<String> = params
                .iter()
                .map(|(k, v)| format!("{}={}", percent_encode(k), percent_encode(v)))
                .collect();
            url.push('?');
            url.push_str(&query.join("&"));
        }
        let mut req = Request::new(method, url);
        for (k, v) in self.headers(&token, json_body.is_some()) {
            req = req.header(k, v);
        }
        req.timeout = Some(std::time::Duration::from_secs_f64(self.timeout_s.max(1.0)));
        if let Some(body) = json_body {
            req = req.json(body)?;
        }
        let reply = app.send(req).await.map_err(|e| {
            ProviderError::new(format!("Failed to call Let’s Peppol {what}: {}", e.message))
        })?;
        if reply.status >= 400 {
            return Err(ProviderError::new(format!(
                "Let’s Peppol {what} HTTP {}: {}",
                reply.status,
                reply.text().chars().take(500).collect::<String>()
            )));
        }
        if !expect_json || reply.status == 204 || reply.text().trim().is_empty() {
            return Ok(Value::Null);
        }
        reply
            .json()
            .map_err(|_| ProviderError::new(format!("Let’s Peppol {what} returned non-JSON")))
    }

    pub async fn test_credentials(&self, app: &App) -> std::result::Result<Value, ProviderError> {
        if self.peppol_id.is_empty() {
            return Err(ProviderError::new("LETSPEPPOL_PEPPOL_ID is not set"));
        }
        self.clear_token();
        let data = self
            .request(
                app,
                Method::GET,
                "/proxy/sapi/registry",
                "registry",
                None,
                &[("peppolId", self.peppol_id.as_str())],
                true,
            )
            .await?;
        let Some(obj) = data.as_object() else {
            return Err(ProviderError::new(
                "Let’s Peppol registry returned an unexpected response shape",
            ));
        };
        Ok(json!({
            "peppol_id": obj.get("peppolId").cloned().unwrap_or_else(|| Value::String(self.peppol_id.clone())),
            "peppol_active": obj.get("peppolActive").cloned().unwrap_or(Value::Null),
            "access_point": obj.get("accessPoint").cloned().unwrap_or(Value::Null),
            "default_access_point": obj.get("defaultAccessPoint").cloned().unwrap_or(Value::Null),
        }))
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn send_ubl(
        &self,
        app: &App,
        ubl_xml: &str,
        sender_endpoint_id: &str,
        sender_scheme_id: &str,
        recipient_endpoint_id: &str,
        recipient_scheme_id: &str,
        document_type_id: &str,
    ) -> std::result::Result<ProviderSendResult, ProviderError> {
        let owner = if self.peppol_id.is_empty() {
            peppol_id(sender_scheme_id, sender_endpoint_id)
        } else {
            self.peppol_id.clone()
        };
        let partner = peppol_id(recipient_scheme_id, recipient_endpoint_id);
        if owner.is_empty() {
            return Err(ProviderError::new(
                "Missing owner Peppol ID (set LETSPEPPOL_PEPPOL_ID or sender identifiers)",
            ));
        }
        if partner.is_empty() {
            return Err(ProviderError::new("Missing recipient Peppol ID"));
        }
        let body = json!({
            "direction": "OUTGOING",
            "type": document_type(ubl_xml, document_type_id),
            "ownerPeppolId": owner,
            "partnerPeppolId": partner,
            "ubl": ubl_xml,
        });
        let created = self
            .request(
                app,
                Method::POST,
                "/proxy/sapi/document",
                "create document",
                Some(&body),
                &[],
                true,
            )
            .await?;
        let Some(created_obj) = created.as_object() else {
            return Err(ProviderError::new(
                "Let’s Peppol create document returned an unexpected response shape",
            ));
        };
        let Some(doc_id) = created_obj
            .get("id")
            .filter(|v| !v.is_null())
            .map(json_text)
        else {
            return Err(ProviderError::new(format!(
                "Let’s Peppol did not return a document id: {created}"
            )));
        };
        let path = format!(
            "/proxy/sapi/document/{}/reschedule",
            percent_encode(&doc_id)
        );
        let scheduled = self
            .request(
                app,
                Method::PUT,
                &path,
                "reschedule document",
                Some(&created),
                &[],
                true,
            )
            .await?;
        let raw = if scheduled.is_object() {
            scheduled
        } else {
            created
        };
        Ok(ProviderSendResult {
            message_id: Some(doc_id),
            raw,
        })
    }

    pub async fn get_status(
        &self,
        app: &App,
        message_id: &str,
    ) -> std::result::Result<Value, ProviderError> {
        let data = self
            .request(
                app,
                Method::POST,
                "/proxy/sapi/document/status",
                "document status",
                Some(&json!([message_id])),
                &[],
                true,
            )
            .await?;
        let docs = data.as_array().cloned().unwrap_or_default();
        let mut found = docs
            .iter()
            .find(|item| item.get("id").map(json_text).as_deref() == Some(message_id));
        if found.is_none() && !docs.is_empty() {
            found = docs.first();
        }
        let Some(match_item) = found else {
            return Ok(json!({"folder": null, "status": null, "raw": {"documents": docs}}));
        };
        let Some(obj) = match_item.as_object() else {
            return Ok(json!({"folder": null, "status": null, "raw": {"documents": docs}}));
        };
        let status = obj
            .get("processedStatus")
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("")
            .to_owned();
        let status_l = status.to_lowercase();
        let folder: Option<&str> = if FAILED_STATUSES.contains(&status_l.as_str())
            || status_l.starts_with("fail")
            || status_l.starts_with("error")
        {
            Some("failed")
        } else if SENT_STATUSES.contains(&status_l.as_str()) {
            Some("sent")
        } else if OUTBOX_STATUSES.contains(&status_l.as_str()) {
            Some("outbox")
        } else {
            None
        };
        let mut out = json!({
            "folder": folder,
            "status": if status.is_empty() { Value::Null } else { Value::String(status.clone()) },
            "raw": {
                "id": obj.get("id").cloned().unwrap_or(Value::Null),
                "processedOn": obj.get("processedOn").cloned().unwrap_or(Value::Null),
                "processedStatus": obj.get("processedStatus").cloned().unwrap_or(Value::Null),
                "partnerPeppolId": obj.get("partnerPeppolId").cloned().unwrap_or(Value::Null),
                "direction": obj.get("direction").cloned().unwrap_or(Value::Null),
            },
        });
        if folder == Some("failed") {
            let id = format!(
                "letspeppol:{}",
                if status_l.is_empty() {
                    "failed"
                } else {
                    &status_l
                }
            );
            let message = format!(
                "Let’s Peppol reported status '{}' for document {message_id}",
                if status.is_empty() { "failed" } else { &status }
            );
            out["fatal_rules"] = json!([{"id": id, "message": message}]);
        }
        Ok(out)
    }

    pub async fn list_inbox(
        &self,
        app: &App,
        size: i64,
    ) -> std::result::Result<Vec<Value>, ProviderError> {
        let size = size.clamp(1, 500);
        let size_text = size.to_string();
        let data = self
            .request(
                app,
                Method::GET,
                "/proxy/sapi/document",
                "inbox",
                None,
                &[("size", size_text.as_str())],
                true,
            )
            .await?;
        let Some(list) = data.as_array() else {
            return Err(ProviderError::new(
                "Let’s Peppol inbox returned an unexpected response shape",
            ));
        };
        Ok(list.iter().filter(|v| v.is_object()).cloned().collect())
    }

    pub async fn ack_downloaded(
        &self,
        app: &App,
        document_ids: &[String],
        no_archive: bool,
    ) -> std::result::Result<(), ProviderError> {
        let ids: Vec<Value> = document_ids
            .iter()
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .map(|s| Value::String(s.to_owned()))
            .collect();
        if ids.is_empty() {
            return Ok(());
        }
        let params: Vec<(&str, &str)> = if no_archive {
            vec![("noArchive", "true")]
        } else {
            vec![]
        };
        self.request(
            app,
            Method::PUT,
            "/proxy/sapi/document/downloaded",
            "ack downloaded",
            Some(&Value::Array(ids)),
            &params,
            false,
        )
        .await?;
        Ok(())
    }
}

pub struct GenericCustomProvider {
    pub forward_url: String,
    pub bearer_token: Option<String>,
    pub timeout_s: f64,
}

impl GenericCustomProvider {
    pub fn test_credentials(&self) -> std::result::Result<Value, ProviderError> {
        if self.forward_url.is_empty() {
            return Err(ProviderError::new("GENERIC_FORWARD_URL is not set"));
        }
        Ok(json!({"ok": true, "forward_url": self.forward_url}))
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn send_ubl(
        &self,
        app: &App,
        ubl_xml: &str,
        sender_endpoint_id: &str,
        sender_scheme_id: &str,
        recipient_endpoint_id: &str,
        recipient_scheme_id: &str,
        document_id: &str,
        document_type_id: &str,
        process_id: &str,
    ) -> std::result::Result<ProviderSendResult, ProviderError> {
        let body = json!({
            "recipient": {"endpoint_id": recipient_endpoint_id, "scheme_id": recipient_scheme_id},
            "sender": {"endpoint_id": sender_endpoint_id, "scheme_id": sender_scheme_id},
            "document": {"id": document_id, "type_id": document_type_id, "process_id": process_id},
            "payload": {"ubl_xml": ubl_xml},
        });
        let mut req = Request::post(&self.forward_url).header("Content-Type", "application/json");
        if let Some(token) = self.bearer_token.as_deref().filter(|t| !t.is_empty()) {
            req = req.header("Authorization", format!("Bearer {token}"));
        }
        let req = timeout(req, self.timeout_s);
        let req = req.json(&body)?;
        let reply = app
            .send(req)
            .await
            .map_err(|e| ProviderError::new(format!("Forward request failed: {}", e.message)))?;
        let data = response_json(&reply);
        if reply.status >= 400 {
            return Err(ProviderError::new(format!(
                "Forward URL returned HTTP {}: {data}",
                reply.status
            )));
        }
        let message_id = data.as_object().and_then(|o| {
            ["message_id", "messageId", "id"]
                .iter()
                .find_map(|k| o.get(*k).filter(|v| !v.is_null()).map(json_text))
        });
        Ok(ProviderSendResult {
            message_id,
            raw: json!({"forward_response": data, "status_code": reply.status}),
        })
    }
}

pub enum Provider {
    EInvoice(EInvoiceProvider),
    Peppyrus(PeppyrusProvider),
    Getpeppr(GetpepprProvider),
    LetsPeppol(LetsPeppolProvider),
    Generic(GenericCustomProvider),
}

impl Provider {
    pub fn name(&self) -> &'static str {
        match self {
            Provider::EInvoice(_) => "e-invoice.be",
            Provider::Peppyrus(_) => "peppyrus",
            Provider::Getpeppr(_) => "getpeppr",
            Provider::LetsPeppol(_) => "letspeppol",
            Provider::Generic(_) => "generic_custom",
        }
    }

    pub fn build(cfg: &BridgeConfig) -> std::result::Result<Provider, ProviderError> {
        match cfg.provider.as_str() {
            "einvoice" | "e-invoice" | "e-invoice.be" | "einvoice.be" => {
                let key = cfg
                    .einvoice_api_key
                    .clone()
                    .ok_or_else(|| ProviderError::new("EINVOICE_API_KEY is not set"))?;
                Ok(Provider::EInvoice(EInvoiceProvider {
                    base_url: cfg.einvoice_base_url.clone(),
                    api_key: key,
                    timeout_s: cfg.timeout_s,
                }))
            }
            "peppyrus" => {
                let key = cfg
                    .peppyrus_api_key
                    .clone()
                    .ok_or_else(|| ProviderError::new("PEPPYRUS_API_KEY is not set"))?;
                Ok(Provider::Peppyrus(PeppyrusProvider {
                    base_url: cfg.peppyrus_base_url.clone(),
                    api_key: key,
                    timeout_s: cfg.timeout_s,
                }))
            }
            "getpeppr" => {
                let key = cfg
                    .getpeppr_api_key
                    .clone()
                    .ok_or_else(|| ProviderError::new("GETPEPPR_API_KEY is not set"))?;
                Ok(Provider::Getpeppr(GetpepprProvider::new(
                    &cfg.getpeppr_base_url,
                    &key,
                    cfg.timeout_s,
                )?))
            }
            "letspeppol" | "lets-peppol" => {
                let client_id = cfg.letspeppol_client_id.clone().ok_or_else(|| {
                    ProviderError::new(
                        "LETSPEPPOL_CLIENT_ID and LETSPEPPOL_CLIENT_SECRET are required",
                    )
                })?;
                let client_secret = cfg.letspeppol_client_secret.clone().ok_or_else(|| {
                    ProviderError::new(
                        "LETSPEPPOL_CLIENT_ID and LETSPEPPOL_CLIENT_SECRET are required",
                    )
                })?;
                let peppol_id = cfg
                    .letspeppol_peppol_id
                    .clone()
                    .ok_or_else(|| ProviderError::new("LETSPEPPOL_PEPPOL_ID is not set"))?;
                Ok(Provider::LetsPeppol(LetsPeppolProvider::new(
                    &cfg.letspeppol_base_url,
                    &client_id,
                    &client_secret,
                    &peppol_id,
                    cfg.timeout_s,
                    cfg.letspeppol_token_url.as_deref(),
                )))
            }
            "generic_custom" | "generic" => {
                let forward_url = cfg.generic_forward_url.clone().ok_or_else(|| {
                    ProviderError::new("GENERIC_FORWARD_URL is not set for generic_custom provider")
                })?;
                Ok(Provider::Generic(GenericCustomProvider {
                    forward_url: forward_url.trim_end_matches('/').to_owned(),
                    bearer_token: cfg.generic_forward_token.clone(),
                    timeout_s: cfg.timeout_s,
                }))
            }
            other => Err(ProviderError::new(format!(
                "Unknown PEPPOL_BRIDGE_PROVIDER: {other}"
            ))),
        }
    }

    pub async fn test_credentials(&self, app: &App) -> std::result::Result<Value, ProviderError> {
        match self {
            Provider::EInvoice(p) => p.test_credentials(app).await,
            Provider::Peppyrus(p) => p.test_credentials(app).await,
            Provider::Getpeppr(p) => p.test_credentials(app).await,
            Provider::LetsPeppol(p) => p.test_credentials(app).await,
            Provider::Generic(p) => p.test_credentials(),
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn send_ubl(
        &self,
        app: &App,
        ubl_xml: &str,
        sender_endpoint_id: &str,
        sender_scheme_id: &str,
        recipient_endpoint_id: &str,
        recipient_scheme_id: &str,
        document_id: &str,
        document_type_id: &str,
        process_id: &str,
    ) -> std::result::Result<ProviderSendResult, ProviderError> {
        match self {
            Provider::EInvoice(p) => p.send_ubl(app, ubl_xml, document_id).await,
            Provider::Peppyrus(p) => {
                p.send_ubl(
                    app,
                    ubl_xml,
                    sender_endpoint_id,
                    sender_scheme_id,
                    recipient_endpoint_id,
                    recipient_scheme_id,
                    document_id,
                    document_type_id,
                    process_id,
                )
                .await
            }
            Provider::Getpeppr(p) => {
                p.send_ubl(
                    app,
                    ubl_xml,
                    recipient_endpoint_id,
                    recipient_scheme_id,
                    document_id,
                )
                .await
            }
            Provider::LetsPeppol(p) => {
                p.send_ubl(
                    app,
                    ubl_xml,
                    sender_endpoint_id,
                    sender_scheme_id,
                    recipient_endpoint_id,
                    recipient_scheme_id,
                    document_type_id,
                )
                .await
            }
            Provider::Generic(p) => {
                p.send_ubl(
                    app,
                    ubl_xml,
                    sender_endpoint_id,
                    sender_scheme_id,
                    recipient_endpoint_id,
                    recipient_scheme_id,
                    document_id,
                    document_type_id,
                    process_id,
                )
                .await
            }
        }
    }

    pub async fn get_status(
        &self,
        app: &App,
        message_id: &str,
    ) -> std::result::Result<Value, ProviderError> {
        match self {
            Provider::Peppyrus(p) => p.get_status(app, message_id).await,
            Provider::Getpeppr(p) => p.get_status(app, message_id).await,
            Provider::LetsPeppol(p) => p.get_status(app, message_id).await,
            Provider::EInvoice(_) => Err(ProviderError::new(
                "Status lookup not supported by provider 'e-invoice.be'",
            )),
            Provider::Generic(_) => Err(ProviderError::new(
                "Status lookup not supported by provider 'generic_custom'",
            )),
        }
    }

    pub async fn list_inbox(
        &self,
        app: &App,
        size: i64,
    ) -> std::result::Result<Vec<Value>, ProviderError> {
        match self {
            Provider::LetsPeppol(p) => p.list_inbox(app, size).await,
            other => Err(ProviderError::new(format!(
                "Inbox polling not supported by provider '{}'",
                other.name()
            ))),
        }
    }

    pub async fn ack_downloaded(
        &self,
        app: &App,
        ids: &[String],
        no_archive: bool,
    ) -> std::result::Result<(), ProviderError> {
        match self {
            Provider::LetsPeppol(p) => p.ack_downloaded(app, ids, no_archive).await,
            other => Err(ProviderError::new(format!(
                "Inbox acknowledgement not supported by provider '{}'",
                other.name()
            ))),
        }
    }
}

// ---------------------------------------------------------------------------
// The bridge HTTP contract (old peppol_bridge/app.py)
// ---------------------------------------------------------------------------

/// The validated TimeTracker contract body of `/send`.
#[derive(Debug, Clone)]
pub struct SendContract {
    pub recipient_endpoint_id: String,
    pub recipient_scheme_id: String,
    pub sender_endpoint_id: String,
    pub sender_scheme_id: String,
    pub document_id: String,
    pub document_type_id: String,
    pub process_id: String,
    pub ubl_xml: String,
}

pub fn validate_send_contract(payload: &Value) -> std::result::Result<SendContract, String> {
    let Some(obj) = payload.as_object() else {
        return Err("Payload must be a JSON object".to_owned());
    };
    let recipient = obj.get("recipient").and_then(Value::as_object);
    let sender = obj.get("sender").and_then(Value::as_object);
    let document = obj.get("document").and_then(Value::as_object);
    let pl = obj.get("payload").and_then(Value::as_object);
    let (Some(recipient), Some(sender), Some(document), Some(pl)) =
        (recipient, sender, document, pl)
    else {
        return Err("Missing or invalid recipient/sender/document/payload object".to_owned());
    };
    let ubl_xml = pl.get("ubl_xml").and_then(Value::as_str).unwrap_or("");
    if ubl_xml.trim().is_empty() {
        return Err("Missing payload.ubl_xml".to_owned());
    }
    let s = |o: &Map<String, Value>, k: &str| {
        o.get(k)
            .and_then(Value::as_str)
            .map(|v| v.trim().to_owned())
            .unwrap_or_default()
    };
    let contract = SendContract {
        recipient_endpoint_id: s(recipient, "endpoint_id"),
        recipient_scheme_id: s(recipient, "scheme_id"),
        sender_endpoint_id: s(sender, "endpoint_id"),
        sender_scheme_id: s(sender, "scheme_id"),
        document_id: s(document, "id"),
        document_type_id: s(document, "type_id"),
        process_id: s(document, "process_id"),
        ubl_xml: ubl_xml.to_owned(),
    };
    if contract.sender_endpoint_id.is_empty() || contract.sender_scheme_id.is_empty() {
        return Err("Missing sender endpoint_id/scheme_id".to_owned());
    }
    if contract.recipient_endpoint_id.is_empty() || contract.recipient_scheme_id.is_empty() {
        return Err("Missing recipient endpoint_id/scheme_id".to_owned());
    }
    if contract.document_id.is_empty()
        || contract.document_type_id.is_empty()
        || contract.process_id.is_empty()
    {
        return Err("Missing document.id/type_id/process_id".to_owned());
    }
    Ok(contract)
}

/// The bearer token of an `Authorization: Bearer ...` header.
pub fn bearer_token(header: Option<&str>) -> Option<String> {
    let raw = header?.trim();
    let (kind, token) = raw.split_once(' ')?;
    if kind.trim().eq_ignore_ascii_case("bearer") {
        let token = token.trim();
        if token.is_empty() {
            None
        } else {
            Some(token.to_owned())
        }
    } else {
        None
    }
}

/// True when the bridge may answer: no token configured, or the right bearer token.
pub fn bridge_allowed(cfg: &BridgeConfig, authorization: Option<&str>) -> bool {
    match cfg.bridge_auth_token.as_deref().filter(|t| !t.is_empty()) {
        None => true,
        Some(wanted) => bearer_token(authorization).is_some_and(|t| t == wanted),
    }
}

/// The provider label shown in the health answer.
pub fn provider_label(cfg: &BridgeConfig) -> String {
    cfg.provider.clone()
}

/// Process id default for sending.
pub fn default_process_id() -> &'static str {
    PEPPOL_INVOICE_PROCESS
}

/// Document type default for sending.
pub fn default_document_type() -> &'static str {
    PEPPOL_INVOICE_DOCUMENT_TYPE
}

/// Read the config in a reader (for the handler).
pub fn config(r: &Reader) -> CoreResult<BridgeConfig> {
    Ok(load_config(r))
}
