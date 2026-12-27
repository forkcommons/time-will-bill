//! Poll the Peppol bridge inbox and store inbound UBL documents.

use roxmltree::Node;
use serde::Serialize;
use twb_core::rusqlite::OptionalExtension;
use serde_json::{Value, json};
use twb_core::http::Request;
use twb_core::{App, Date, Dec4};

use crate::model::Office;
use crate::records;
use crate::ubl::{CAC_NS, CBC_NS};
use crate::util::sha256_hex;

#[derive(Debug, Clone, Default, Serialize)]
pub struct UblSummary {
    pub document_type: Option<String>,
    pub document_number: Option<String>,
    pub issue_date: Option<String>,
    pub currency: Option<String>,
    pub total_amount: Option<String>,
    pub supplier_scheme_id: Option<String>,
    pub supplier_endpoint_id: Option<String>,
    pub supplier_peppol_id: Option<String>,
}

fn child<'a, 'i>(node: Node<'a, 'i>, ns: &str, name: &str) -> Option<Node<'a, 'i>> {
    node.children().find(|c| {
        c.is_element()
            && c.tag_name().name() == name
            && c.tag_name().namespace().unwrap_or("") == ns
    })
}

fn text_of(node: Node<'_, '_>) -> Option<String> {
    node.text()
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .map(str::to_owned)
}

fn parse_date(value: &str) -> Option<String> {
    let text = value.trim();
    // Take the first characters, never bytes: an outside document may carry a multibyte letter.
    let first10: String = text.chars().take(10).collect();
    if first10.chars().count() == 10
        && let Ok(d) = Date::parse(&first10)
    {
        return Some(d.to_string());
    }
    let first8: String = text.chars().take(8).collect();
    if first8.chars().count() == 8 {
        let all_digits = first8.chars().all(|c| c.is_ascii_digit());
        if all_digits
            && let (Ok(y), Ok(m), Ok(day)) = (
                first8.chars().take(4).collect::<String>().parse::<i32>(),
                first8
                    .chars()
                    .skip(4)
                    .take(2)
                    .collect::<String>()
                    .parse::<u32>(),
                first8
                    .chars()
                    .skip(6)
                    .take(2)
                    .collect::<String>()
                    .parse::<u32>(),
            )
            && let Ok(d) = Date::new(y, m, day)
        {
            return Some(d.to_string());
        }
    }
    None
}

fn parse_amount(value: &str) -> Option<String> {
    Dec4::parse(value.trim()).ok().map(|v| v.to_string())
}

/// Best-effort extract of number/date/currency/total and supplier Peppol id.
pub fn parse_ubl_summary(ubl_xml: &str) -> UblSummary {
    let mut out = UblSummary::default();
    if ubl_xml.trim().is_empty() {
        return out;
    }
    let doc = match roxmltree::Document::parse(ubl_xml) {
        Ok(d) => d,
        Err(_) => return out,
    };
    let root = doc.root_element();
    let local = root.tag_name().name().to_lowercase();
    if local.contains("creditnote") {
        out.document_type = Some("credit_note".to_owned());
    } else if local.contains("invoice") {
        out.document_type = Some("invoice".to_owned());
    } else if !local.is_empty() {
        out.document_type = Some(local);
    }

    out.document_number = child(root, CBC_NS, "ID").and_then(text_of);
    out.issue_date = child(root, CBC_NS, "IssueDate")
        .and_then(text_of)
        .and_then(|t| parse_date(&t));
    out.currency = child(root, CBC_NS, "DocumentCurrencyCode").and_then(text_of);
    let total = child(root, CAC_NS, "LegalMonetaryTotal").and_then(|total| {
        child(total, CBC_NS, "PayableAmount")
            .and_then(text_of)
            .or_else(|| child(total, CBC_NS, "TaxInclusiveAmount").and_then(text_of))
    });
    out.total_amount = total.as_deref().and_then(parse_amount);

    let endpoint = child(root, CAC_NS, "AccountingSupplierParty")
        .and_then(|s| child(s, CAC_NS, "Party"))
        .and_then(|p| child(p, CBC_NS, "EndpointID"));
    if let Some(endpoint) = endpoint
        && let Some(value) = text_of(endpoint)
    {
        let scheme = endpoint
            .attribute("schemeID")
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        out.supplier_scheme_id = scheme.clone();
        out.supplier_endpoint_id = Some(value.clone());
        out.supplier_peppol_id = Some(match scheme {
            Some(scheme) if !value.starts_with(&format!("{scheme}:")) => {
                format!("{scheme}:{value}")
            }
            _ => value,
        });
    }
    out
}

/// Derive bridge base (without /send) from PEPPOL_ACCESS_POINT_URL.
pub fn bridge_base_url_from_access_point(access_point_url: &str) -> Option<String> {
    let text = access_point_url.trim();
    if text.is_empty() {
        return None;
    }
    let mut url = url::Url::parse(text).ok()?;
    if url.scheme().is_empty() || url.host_str().unwrap_or("").is_empty() {
        return None;
    }
    let mut path = url.path().trim_end_matches('/').to_owned();
    if path.ends_with("/send") {
        path.truncate(path.len() - "/send".len());
    }
    url.set_path(&path);
    url.set_query(None);
    url.set_fragment(None);
    Some(url.to_string().trim_end_matches('/').to_owned())
}

fn inbox_enabled(office: &Office) -> bool {
    office.peppol_enabled && office.peppol_inbox_enabled
}

fn timeout(seconds: i64) -> std::time::Duration {
    std::time::Duration::from_secs(if seconds > 0 { seconds as u64 } else { 30 })
}

fn inbox_urls(office: &Office) -> (Option<String>, Option<String>) {
    match bridge_base_url_from_access_point(&office.peppol_access_point_url) {
        Some(base) => (
            Some(format!("{base}/inbox")),
            Some(format!("{base}/inbox/ack")),
        ),
        None => (None, None),
    }
}

fn auth_headers(office: &Office) -> Vec<(String, String)> {
    let mut headers = vec![("Accept".to_owned(), "application/json".to_owned())];
    if !office.peppol_access_point_token.trim().is_empty() {
        headers.push((
            "Authorization".to_owned(),
            format!("Bearer {}", office.peppol_access_point_token.trim()),
        ));
    }
    headers
}

/// Fetch the bridge inbox.
pub async fn fetch_inbox(
    app: &App,
    office: &Office,
    size: i64,
) -> std::result::Result<Vec<Value>, String> {
    let (inbox_url, _) = inbox_urls(office);
    let Some(inbox_url) = inbox_url else {
        return Err("Peppol access point URL is not configured".to_owned());
    };
    let size = size.clamp(1, 500);
    let url = format!("{inbox_url}?size={size}");
    let mut req = Request::get(&url);
    for (k, v) in auth_headers(office) {
        req = req.header(k, v);
    }
    req.timeout = Some(timeout(office.peppol_access_point_timeout));
    let reply = app
        .send(req)
        .await
        .map_err(|e| format!("Bridge inbox failed: {}", e.message))?;
    if reply.status >= 400 {
        return Err(format!(
            "Bridge inbox HTTP {}: {}",
            reply.status,
            reply.text().chars().take(300).collect::<String>()
        ));
    }
    let data: Value = reply
        .json()
        .map_err(|_| "Bridge inbox returned an answer that cannot be read".to_owned())?;
    let Some(obj) = data.as_object() else {
        return Err(format!("Bridge inbox error: {data}"));
    };
    if obj.get("ok").and_then(Value::as_bool) != Some(true) {
        return Err(format!("Bridge inbox error: {data}"));
    }
    let Some(docs) = obj.get("documents") else {
        return Ok(Vec::new());
    };
    let Some(list) = docs.as_array() else {
        return Err("Bridge inbox returned unexpected documents payload".to_owned());
    };
    Ok(list.iter().filter(|d| d.is_object()).cloned().collect())
}

/// Acknowledge downloaded documents at the bridge.
pub async fn ack_downloaded(
    app: &App,
    office: &Office,
    external_ids: &[String],
) -> std::result::Result<(), String> {
    let (_, ack_url) = inbox_urls(office);
    let Some(ack_url) = ack_url else {
        return Err("Peppol access point URL is not configured".to_owned());
    };
    let ids: Vec<String> = external_ids
        .iter()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .collect();
    if ids.is_empty() {
        return Ok(());
    }
    let mut req = Request::post(&ack_url);
    for (k, v) in auth_headers(office) {
        req = req.header(k, v);
    }
    let req = req
        .header("Content-Type", "application/json")
        .json(&json!({"ids": ids}))
        .map_err(|e| e.message)?;
    let mut req = req;
    req.timeout = Some(timeout(office.peppol_access_point_timeout));
    let reply = app
        .send(req)
        .await
        .map_err(|e| format!("Bridge inbox ack failed: {}", e.message))?;
    if reply.status >= 400 {
        return Err(format!(
            "Bridge inbox ack HTTP {}: {}",
            reply.status,
            reply.text().chars().take(300).collect::<String>()
        ));
    }
    Ok(())
}

/// Fetch inbox, upsert locally, ack successfully stored ids.
pub async fn poll_and_import(app: &App, size: i64) -> Value {
    let office = match app.read(crate::data::office).await {
        Ok(o) => o,
        Err(e) => return json!({"ok": false, "error": e.message}),
    };
    if !inbox_enabled(&office) {
        return json!({"ok": true, "skipped": true, "reason": "inbox_disabled"});
    }
    let documents = match fetch_inbox(app, &office, size).await {
        Ok(d) => d,
        Err(e) => return json!({"ok": false, "error": e}),
    };
    let provider_label = {
        let p = office.peppol_provider.trim();
        if p.is_empty() {
            "letspeppol".to_owned()
        } else {
            p.to_owned()
        }
    };
    let mut created_count = 0i64;
    let mut updated_count = 0i64;
    let mut ack_ids: Vec<String> = Vec::new();
    let mut errors: Vec<String> = Vec::new();
    for payload in &documents {
        let external_id = payload
            .get("id")
            .map(|v| match v {
                Value::String(s) => s.trim().to_owned(),
                Value::Null => String::new(),
                other => other.to_string(),
            })
            .unwrap_or_default();
        let provider_for_doc = provider_label.clone();
        let payload_for_doc = payload.clone();
        let outcome = app
            .write(move |tx| {
                let result = records::upsert_document(tx, &payload_for_doc, &provider_for_doc)?;
                if result.status == "error" {
                    records::inbound_reset_error(tx, result.id)?;
                }
                Ok(result)
            })
            .await;
        match outcome {
            Ok(result) => {
                if result.created {
                    created_count += 1;
                } else {
                    updated_count += 1;
                }
                if !external_id.is_empty() {
                    ack_ids.push(external_id);
                }
            }
            Err(e) => {
                errors.push(format!(
                    "{}: {}",
                    if external_id.is_empty() {
                        "?"
                    } else {
                        &external_id
                    },
                    e.message
                ));
            }
        }
    }
    let mut acked = 0i64;
    if !ack_ids.is_empty() {
        match ack_downloaded(app, &office, &ack_ids).await {
            Ok(()) => {
                acked = ack_ids.len() as i64;
                let ids_for_mark = ack_ids.clone();
                if let Err(e) = app
                    .write(move |tx| {
                        for external_id in &ids_for_mark {
                            let id: Option<i64> = tx
                                .query_row(
                                    "SELECT id FROM peppol_inbound_documents WHERE external_id = ?1",
                                    [external_id],
                                    |x| x.get(0),
                                )
                                .optional()?;
                            if let Some(id) = id {
                                let status: String = tx.query_row(
                                    "SELECT status FROM peppol_inbound_documents WHERE id = ?1",
                                    [id],
                                    |x| x.get(0),
                                )?;
                                if status != "error" {
                                    records::inbound_mark_acknowledged(tx, id)?;
                                }
                            }
                        }
                        Ok(())
                    })
                    .await
                {
                    errors.push(format!("ack mark: {}", e.message));
                }
            }
            Err(e) => errors.push(format!("ack: {e}")),
        }
    }
    json!({
        "ok": errors.is_empty(),
        "fetched": documents.len(),
        "created": created_count,
        "updated": updated_count,
        "acked": acked,
        "errors": errors,
    })
}

/// Store a row with the SHA of its UBL XML.
pub fn sha_of_ubl(ubl: &str) -> String {
    sha256_hex(ubl)
}
