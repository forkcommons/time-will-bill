//! Business-level Peppol and SDI services: issue, build, send, check status.

use serde_json::{Value, json};
use twb_core::http::Request;
use twb_core::{Actor, App, Result, Tx};

use crate::data;
use crate::model::{Attachment, EInvoice, Office};
use crate::records;
use crate::transport::{
    GenericSdiTransport, GenericTransport, NativePeppolTransport, TransportError,
};
use crate::{fatturapa, parties, ubl};

#[derive(Debug, Clone, Default)]
pub struct PeppolOutcome {
    pub success: bool,
    pub tx_id: Option<i64>,
    pub message: String,
    pub pdf_status: String,
    pub attachment_filenames: Vec<String>,
}

#[derive(Debug, Clone, Default)]
pub struct SdiOutcome {
    pub success: bool,
    pub tx_id: Option<i64>,
    pub status: Option<String>,
    pub filename: Option<String>,
    pub message: String,
}

fn write_as<T, F>(
    app: &App,
    user_id: Option<i64>,
    f: F,
) -> impl std::future::Future<Output = Result<T>>
where
    F: FnOnce(&Tx) -> Result<T> + Send + 'static,
    T: Send + 'static,
{
    let actor = Actor {
        user_id,
        ..Actor::default()
    };
    let app = app.clone();
    async move { app.write_as(actor, f).await }
}

/// True when a draft must be issued and its number committed before sending.
fn number_before_sending(tx: &Tx, inv: &twb_bills::store::Invoice) -> Result<bool> {
    if !inv.is_draft() {
        return Ok(false);
    }
    if twb_entities::numbering::is_draft_placeholder(&inv.invoice_number) {
        return Ok(true);
    }
    match inv.billing_entity_id {
        Some(id) if twb_entities::store::numbering_on(tx)? => {
            twb_entities::store::entity_has_series(tx, id)
        }
        _ => Ok(false),
    }
}

/// Issue a draft that is about to be sent. A number problem comes back as the bills area's
/// 409 error (with `reason` and `number_error`), so the caller can confirm a duplicate number.
async fn issue_before_sending(
    app: &App,
    user_id: Option<i64>,
    invoice_id: i64,
    confirm: Option<&str>,
) -> Result<()> {
    let confirm = confirm.map(str::to_owned);
    write_as(app, user_id, move |tx| {
        let inv = twb_bills::store::get(tx, invoice_id)?;
        if !number_before_sending(tx, &inv)? {
            return Ok(());
        }
        let change = twb_bills::status::StatusChange {
            new_status: "issued".to_owned(),
            confirm_duplicate_printed_number: confirm,
            ..Default::default()
        };
        twb_bills::status::set(tx, invoice_id, &change)?;
        Ok(())
    })
    .await
}

pub struct InvoiceContext {
    pub office: Office,
    pub invoice: twb_bills::store::Invoice,
    pub client: Option<crate::model::ClientInfo>,
    pub data: EInvoice,
}

pub async fn invoice_context(app: &App, invoice_id: i64) -> Result<InvoiceContext> {
    app.read(move |r| {
        let office = data::office(r)?;
        let invoice = twb_bills::store::get(r, invoice_id)?;
        let client = data::client(r, invoice.client_id)?;
        let data = data::invoice_data(r, &invoice)?;
        Ok(InvoiceContext {
            office,
            invoice,
            client,
            data,
        })
    })
    .await
}

async fn mark_invoice_sent(app: &App, user_id: Option<i64>, invoice_id: i64) -> Result<()> {
    let app = app.clone();
    write_as(&app, user_id, move |tx| {
        let inv = twb_bills::store::get(tx, invoice_id)?;
        if matches!(inv.status.as_str(), "draft" | "issued") {
            let change = twb_bills::status::StatusChange {
                new_status: "sent".to_owned(),
                ..Default::default()
            };
            twb_bills::status::set(tx, invoice_id, &change)?;
        }
        Ok(())
    })
    .await
}

fn value_text(value: Option<&Value>) -> Option<String> {
    value.and_then(|v| match v {
        Value::String(s) => {
            let t = s.trim();
            if t.is_empty() {
                None
            } else {
                Some(t.to_owned())
            }
        }
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    })
}

/// Poll the access-point adapter for the AP-side folder of an outbound message.
/// Returns `(folder lowercased or None, fatal_rules)`.
pub async fn poll_ap_status(
    app: &App,
    ap_url: &str,
    ap_token: Option<&str>,
    message_id: &str,
    attempts: i64,
    delay_s: f64,
) -> (Option<String>, Vec<Value>) {
    let mut base = ap_url.trim().trim_end_matches('/').to_owned();
    if base.ends_with("/send") {
        let new_len = base.len() - "/send".len();
        base.truncate(new_len);
    }
    if base.is_empty() {
        return (None, Vec::new());
    }
    let url = format!("{base}/message/{message_id}/status");
    let token = ap_token.map(str::trim).filter(|t| !t.is_empty());
    let mut folder: Option<String> = None;
    let mut rules: Vec<Value> = Vec::new();
    for i in 0..attempts.max(1) {
        if i > 0 && delay_s > 0.0 {
            tokio::time::sleep(std::time::Duration::from_secs_f64(delay_s)).await;
        }
        let mut req = Request::get(&url).header("Accept", "application/json");
        if let Some(token) = token {
            req = req.header("Authorization", format!("Bearer {token}"));
        }
        req.timeout = Some(std::time::Duration::from_secs(15));
        let Ok(reply) = app.send(req).await else {
            continue;
        };
        if reply.status >= 400 {
            continue;
        }
        let data: Value = reply.json().unwrap_or_else(|_| json!({}));
        let found = data
            .get("folder")
            .and_then(Value::as_str)
            .map(|f| f.trim().to_lowercase())
            .filter(|f| !f.is_empty());
        folder = found;
        rules = data
            .get("fatal_rules")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        if matches!(folder.as_deref(), Some("sent") | Some("failed")) {
            break;
        }
    }
    (folder, rules)
}

fn failure_reasons(rules: &[Value]) -> String {
    if rules.is_empty() {
        return "access point reported delivery failure".to_owned();
    }
    rules
        .iter()
        .take(6)
        .map(|r| {
            let id = r.get("id").and_then(Value::as_str).unwrap_or("");
            let message = r.get("message").and_then(Value::as_str).unwrap_or("");
            format!("[{id}] {message}")
        })
        .collect::<Vec<_>>()
        .join("; ")
}

/// One AP status check for an existing transmission; corrects `tx.status` when the AP reports failure.
pub async fn refresh_transmission_status(app: &App, tx_id: i64) -> Result<Value> {
    let (office, tx) = app
        .read(move |r| {
            let office = data::office(r)?;
            let tx = records::peppol_get(r, tx_id)?;
            Ok((office, tx))
        })
        .await?;
    let Some(tx) = tx else {
        return Ok(json!({"folder": null, "fatal_rules": []}));
    };
    let Some(message_id) = tx
        .message_id
        .as_deref()
        .map(str::trim)
        .filter(|m| !m.is_empty())
    else {
        return Ok(json!({"folder": null, "fatal_rules": []}));
    };
    let transport_mode = {
        let m = office.peppol_transport_mode.trim().to_lowercase();
        if m.is_empty() {
            "generic".to_owned()
        } else {
            m
        }
    };
    if transport_mode == "native" {
        return Ok(json!({"folder": null, "fatal_rules": []}));
    }
    let ap_url = office.peppol_access_point_url.trim().to_owned();
    let ap_token = office.peppol_access_point_token.trim();
    let token = if ap_token.is_empty() {
        None
    } else {
        Some(ap_token)
    };
    let (folder, rules) = poll_ap_status(app, &ap_url, token, message_id, 1, 0.0).await;
    if folder.as_deref() == Some("failed") && tx.status != "failed" {
        let reasons = failure_reasons(&rules);
        let message = format!("Access point validation/delivery failed: {reasons}");
        app.write(move |tx_db| {
            records::peppol_mark_failed(tx_db, tx_id, &message, None)?;
            Ok(())
        })
        .await?;
    }
    Ok(json!({"folder": folder, "fatal_rules": rules}))
}

/// Send one invoice via Peppol.
pub async fn send_peppol(
    app: &App,
    user_id: Option<i64>,
    invoice_id: i64,
    confirm: Option<&str>,
) -> Result<PeppolOutcome> {
    issue_before_sending(app, user_id, invoice_id, confirm).await?;
    let ctx = invoice_context(app, invoice_id).await?;
    let mut outcome = PeppolOutcome {
        pdf_status: "not_attempted".to_owned(),
        ..PeppolOutcome::default()
    };
    if !ctx.office.peppol_enabled {
        outcome.message = "Peppol is not enabled".to_owned();
        return Ok(outcome);
    }
    let sender = match parties::peppol_sender(&ctx.office) {
        Ok(s) => s,
        Err(message) => {
            outcome.message = message;
            return Ok(outcome);
        }
    };
    let Some(client) = ctx.client.as_ref() else {
        outcome.message = "Invoice has no linked client".to_owned();
        return Ok(outcome);
    };
    let (recipient, recipient_endpoint_id, recipient_scheme_id) =
        match parties::peppol_recipient(&ctx.data, client) {
            Ok(r) => r,
            Err(message) => {
                outcome.message = message;
                return Ok(outcome);
            }
        };

    // The human-readable PDF as attachment (BG-24).
    let embed_pdf = app
        .read(|r| r.setting::<bool>("peppol_embed_invoice_pdf"))
        .await?;
    let max_mb = app
        .read(|r| r.setting::<i64>("peppol_embed_pdf_max_mb"))
        .await?
        .max(0);
    let mut attachments: Vec<Attachment> = Vec::new();
    if !embed_pdf {
        outcome.pdf_status = "disabled".to_owned();
    } else {
        match twb_bills::pdf::render(app, invoice_id, false).await {
            Err(_) => outcome.pdf_status = "error".to_owned(),
            Ok(rendered) => {
                if rendered.bytes.is_empty() {
                    outcome.pdf_status = "empty".to_owned();
                } else if rendered.bytes.len() > (max_mb as usize) * 1024 * 1024 {
                    outcome.pdf_status = "too_large".to_owned();
                } else {
                    let number = {
                        let n = ctx.data.number.trim();
                        if n.is_empty() {
                            format!("invoice-{}", ctx.data.id)
                        } else {
                            n.to_owned()
                        }
                    };
                    let mut safe = String::new();
                    let mut last_dash = false;
                    for c in number.chars() {
                        if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') {
                            safe.push(c);
                            last_dash = false;
                        } else if !last_dash {
                            safe.push('-');
                            last_dash = true;
                        }
                    }
                    let safe = safe.trim_matches(|c| c == '-' || c == '.').to_owned();
                    let safe = if safe.is_empty() {
                        "invoice".to_owned()
                    } else {
                        safe
                    };
                    let filename = format!("{safe}.pdf");
                    outcome.pdf_status = "embedded".to_owned();
                    outcome.attachment_filenames = vec![filename.clone()];
                    attachments.push(Attachment {
                        document_id: number,
                        filename,
                        mime_code: "application/pdf".to_owned(),
                        content: rendered.bytes,
                        description: Some("Commercial invoice (PDF)".to_owned()),
                    });
                }
            }
        }
    }

    let ubl_options = parties::peppol_invoice_options(&ctx.office, &ctx.data.number);
    let (xml, sha) =
        match ubl::build_invoice(&ctx.data, &sender, &recipient, &attachments, &ubl_options) {
            Ok(v) => v,
            Err(e) => {
                outcome.message = if e.message.is_empty() {
                    "Failed to build UBL XML".to_owned()
                } else {
                    format!("Failed to build UBL XML: {}", e.message)
                };
                return Ok(outcome);
            }
        };

    let provider = {
        let p = ctx.office.peppol_provider.trim();
        if p.is_empty() {
            "generic".to_owned()
        } else {
            p.to_owned()
        }
    };
    let document_id = if ctx.data.number.trim().is_empty() {
        ctx.data.id.to_string()
    } else {
        ctx.data.number.trim().to_owned()
    };
    let sender_endpoint_id = sender.endpoint_id.clone();
    let sender_scheme_id = sender.endpoint_scheme_id.clone();
    let tx_new = records::NewPeppolTransmission {
        invoice_id,
        provider: provider.clone(),
        sender_endpoint_id: sender_endpoint_id.clone(),
        sender_scheme_id: sender_scheme_id.clone(),
        recipient_endpoint_id: recipient_endpoint_id.clone(),
        recipient_scheme_id: recipient_scheme_id.clone(),
        document_id: document_id.clone(),
        ubl_sha256: sha.clone(),
        ubl_xml: xml.clone(),
    };
    let tx_id = write_as(app, user_id, move |tx| records::create_peppol(tx, &tx_new)).await?;
    outcome.tx_id = Some(tx_id);

    let transport_mode = {
        let m = ctx.office.peppol_transport_mode.trim().to_lowercase();
        if m.is_empty() {
            "generic".to_owned()
        } else {
            m
        }
    };
    let send_result: std::result::Result<Value, TransportError> = if transport_mode == "native" {
        let transport = NativePeppolTransport {
            sml_url: {
                let u = ctx.office.peppol_sml_url.trim();
                if u.is_empty() {
                    None
                } else {
                    Some(u.to_owned())
                }
            },
            timeout_s: if ctx.office.peppol_access_point_timeout > 0 {
                ctx.office.peppol_access_point_timeout as f64
            } else {
                60.0
            },
            cert_path: {
                let p = ctx.office.peppol_native_cert_path.trim();
                if p.is_empty() {
                    None
                } else {
                    Some(p.to_owned())
                }
            },
            key_path: {
                let p = ctx.office.peppol_native_key_path.trim();
                if p.is_empty() {
                    None
                } else {
                    Some(p.to_owned())
                }
            },
        };
        transport
            .send(
                app,
                &xml,
                &sender.endpoint_id,
                &sender.endpoint_scheme_id,
                &recipient_endpoint_id,
                &recipient_scheme_id,
                &document_id,
            )
            .await
    } else {
        let token = {
            let t = ctx.office.peppol_access_point_token.trim();
            if t.is_empty() { None } else { Some(t) }
        };
        let transport = GenericTransport::new(
            ctx.office.peppol_access_point_url.trim(),
            token,
            if ctx.office.peppol_access_point_timeout > 0 {
                ctx.office.peppol_access_point_timeout as f64
            } else {
                30.0
            },
        );
        transport
            .send(
                app,
                &xml,
                &sender.endpoint_id,
                &sender.endpoint_scheme_id,
                &recipient_endpoint_id,
                &recipient_scheme_id,
                &document_id,
            )
            .await
    };

    let resp = match send_result {
        Ok(resp) => resp,
        Err(_) => {
            let message = "Peppol send failed".to_owned();
            if let Err(mark) = write_as(app, user_id, move |tx| {
                records::peppol_mark_failed(tx, tx_id, "PeppolTransportError", None)
            })
            .await
            {
                tracing::warn!(
                    "could not mark Peppol transmission {tx_id} failed: {}",
                    mark.message
                );
            }
            outcome.message = message;
            return Ok(outcome);
        }
    };
    let message_id = resp
        .get("data")
        .and_then(|d| {
            d.get("message_id")
                .or_else(|| d.get("messageId"))
                .or_else(|| d.get("id"))
        })
        .and_then(|v| value_text(Some(v)));
    let resp_for_db = resp.clone();
    let mid = message_id.clone();
    write_as(app, user_id, move |tx| {
        records::peppol_mark_sent(tx, tx_id, mid.as_deref(), Some(&resp_for_db))
    })
    .await?;

    let verify = app
        .read(|r| r.setting::<bool>("peppol_verify_after_send"))
        .await?;
    let verified = if verify && message_id.is_some() && transport_mode != "native" {
        let ap_url = ctx.office.peppol_access_point_url.trim().to_owned();
        let token = {
            let t = ctx.office.peppol_access_point_token.trim();
            if t.is_empty() {
                None
            } else {
                Some(t.to_owned())
            }
        };
        let (folder, rules) = poll_ap_status(
            app,
            &ap_url,
            token.as_deref(),
            message_id.as_deref().unwrap_or(""),
            4,
            4.0,
        )
        .await;
        if folder.as_deref() == Some("failed") {
            let reasons = failure_reasons(&rules);
            let error_text = format!("Access point validation/delivery failed: {reasons}");
            if let Err(mark) = write_as(app, user_id, move |tx| {
                records::peppol_mark_failed(tx, tx_id, &error_text, None)
            })
            .await
            {
                tracing::warn!(
                    "could not mark Peppol transmission {tx_id} failed: {}",
                    mark.message
                );
            }
            outcome.message = format!("Peppol send FAILED at access point: {reasons}");
            outcome.success = false;
            return Ok(outcome);
        }
        Some(folder)
    } else {
        None
    };

    outcome.success = true;
    outcome.message = match verified.as_ref().map(|x| x.as_deref()) {
        Some(Some("sent")) => "Invoice sent via Peppol (access point confirmed transmission)".to_owned(),
        Some(_) => "Invoice accepted by access point; async validation/delivery still pending — verify with the peppol-status endpoint before assuming delivery".to_owned(),
        None => "Invoice sent via Peppol".to_owned(),
    };
    mark_invoice_sent(app, user_id, invoice_id).await?;
    Ok(outcome)
}

/// Send one invoice via SDI (FatturaPA).
pub async fn send_sdi(
    app: &App,
    user_id: Option<i64>,
    invoice_id: i64,
    confirm: Option<&str>,
) -> Result<SdiOutcome> {
    issue_before_sending(app, user_id, invoice_id, confirm).await?;
    let ctx = invoice_context(app, invoice_id).await?;
    if !ctx.office.sdi_enabled {
        return Ok(SdiOutcome {
            success: false,
            message: "SDI is not enabled".to_owned(),
            ..SdiOutcome::default()
        });
    }
    let errors = fatturapa::validate_fatturapa_ready(&ctx.data, &ctx.office, ctx.client.as_ref());
    if !errors.is_empty() {
        return Ok(SdiOutcome {
            success: false,
            message: errors.join("; "),
            ..SdiOutcome::default()
        });
    }
    if ctx.office.sdi_transport_url.trim().is_empty() {
        return Ok(SdiOutcome {
            success: false,
            message: "SDI transport URL is not configured".to_owned(),
            ..SdiOutcome::default()
        });
    }
    let Some(client) = ctx.client.as_ref() else {
        return Ok(SdiOutcome {
            success: false,
            message: "Invoice must be linked to a client.".to_owned(),
            ..SdiOutcome::default()
        });
    };
    let formato = fatturapa::determine_formato(client).to_owned();
    let (codice_dest, pec) = fatturapa::resolve_codice_destinatario(client);
    let formato_for_tx = formato.clone();
    let tx_id = write_as(app, user_id, move |tx| {
        records::create_sdi(tx, invoice_id, &formato_for_tx)
    })
    .await?;
    let progressivo = crate::util::progressivo_from_id(tx_id);
    let (xml, filename, sha) =
        match fatturapa::build_fatturapa_xml(&ctx.data, &ctx.office, client, &progressivo) {
            Ok(v) => v,
            Err(_) => {
                if let Err(mark) = write_as(app, user_id, move |tx| {
                    records::sdi_mark_failed(tx, tx_id, "Failed to build FatturaPA XML", None)
                })
                .await
                {
                    tracing::warn!(
                        "could not mark SDI transmission {tx_id} failed: {}",
                        mark.message
                    );
                }
                return Ok(SdiOutcome {
                    success: false,
                    tx_id: Some(tx_id),
                    status: Some("failed".to_owned()),
                    filename: None,
                    message: "Failed to build FatturaPA XML".to_owned(),
                });
            }
        };
    {
        let progressivo = progressivo.clone();
        let filename = filename.clone();
        let xml = xml.clone();
        let sha = sha.clone();
        write_as(app, user_id, move |tx| {
            records::sdi_store_xml(tx, tx_id, &progressivo, &filename, &xml, &sha)
        })
        .await?;
    }
    let transport = match GenericSdiTransport::new(
        &ctx.office.sdi_transport_url,
        {
            let t = ctx.office.sdi_transport_token.trim();
            if t.is_empty() { None } else { Some(t) }
        },
        ctx.office.sdi_timeout,
    ) {
        Ok(t) => t,
        Err(e) => {
            let message = e.message;
            let stored = message.clone();
            if let Err(mark) = write_as(app, user_id, move |tx| {
                records::sdi_mark_failed(tx, tx_id, &stored, None)
            })
            .await
            {
                tracing::warn!(
                    "could not mark SDI transmission {tx_id} failed: {}",
                    mark.message
                );
            }
            return Ok(SdiOutcome {
                success: false,
                tx_id: Some(tx_id),
                status: Some("failed".to_owned()),
                filename: Some(filename),
                message: "SDI send failed".to_owned(),
            });
        }
    };
    let response = match transport
        .send(
            app,
            &filename,
            &formato,
            &codice_dest,
            pec.as_deref(),
            &xml,
            &sha,
        )
        .await
    {
        Ok(r) => r,
        Err(e) => {
            let stored = e.message;
            if let Err(mark) = write_as(app, user_id, move |tx| {
                records::sdi_mark_failed(tx, tx_id, &stored, None)
            })
            .await
            {
                tracing::warn!(
                    "could not mark SDI transmission {tx_id} failed: {}",
                    mark.message
                );
            }
            return Ok(SdiOutcome {
                success: false,
                tx_id: Some(tx_id),
                status: Some("failed".to_owned()),
                filename: Some(filename),
                message: "SDI send failed".to_owned(),
            });
        }
    };
    let message_id = response
        .get("message_id")
        .or_else(|| response.get("messageId"))
        .or_else(|| response.get("id"))
        .and_then(|v| value_text(Some(v)));
    let sdi_id = response
        .get("sdi_identifier")
        .or_else(|| response.get("sdiIdentifier"))
        .and_then(|v| value_text(Some(v)));
    {
        let response = response.clone();
        write_as(app, user_id, move |tx| {
            records::sdi_mark_sent(
                tx,
                tx_id,
                message_id.as_deref(),
                sdi_id.as_deref(),
                Some(&response),
            )
        })
        .await?;
    }
    mark_invoice_sent(app, user_id, invoice_id).await?;
    Ok(SdiOutcome {
        success: true,
        tx_id: Some(tx_id),
        status: Some("sent".to_owned()),
        filename: Some(filename),
        message: "Invoice sent via SDI".to_owned(),
    })
}

/// Poll the intermediary for the status of an SDI transmission and apply notifications.
pub async fn refresh_sdi_status(app: &App, tx_id: i64) -> Result<Value> {
    let (office, tx) = app
        .read(move |r| {
            let office = data::office(r)?;
            let tx = records::sdi_get(r, tx_id)?;
            Ok((office, tx))
        })
        .await?;
    let Some(tx) = tx else {
        return Ok(json!({"ok": false, "error": "Transmission not found"}));
    };
    let Some(message_id) = tx
        .message_id
        .as_deref()
        .map(str::trim)
        .filter(|m| !m.is_empty())
    else {
        return Ok(json!({"ok": false, "error": "No message_id on transmission"}));
    };
    if records::SDI_FINAL_STATUSES.contains(&tx.status.as_str()) {
        return Ok(json!({"ok": true, "status": tx.status, "skipped": true}));
    }
    let transport = match GenericSdiTransport::new(
        &office.sdi_transport_url,
        {
            let t = office.sdi_transport_token.trim();
            if t.is_empty() { None } else { Some(t) }
        },
        office.sdi_timeout,
    ) {
        Ok(t) => t,
        Err(_) => return Ok(json!({"ok": false, "error": "SDI status refresh failed"})),
    };
    let data = match transport.get_status(app, message_id).await {
        Ok(d) => d,
        Err(_) => return Ok(json!({"ok": false, "error": "SDI status refresh failed"})),
    };
    let status = apply_sdi_status_data(app, tx_id, &data).await?;
    Ok(json!({"ok": true, "status": status, "data": data}))
}

async fn apply_sdi_status_data(app: &App, tx_id: i64, data: &Value) -> Result<String> {
    let data = data.clone();
    write_as(app, None, move |tx| {
        if let Some(sdi_id) = data
            .get("sdi_identifier")
            .or_else(|| data.get("sdiIdentifier"))
            .and_then(|v| value_text(Some(v)))
        {
            tx.execute(
                "UPDATE invoice_sdi_transmissions SET sdi_identifier = ?1 WHERE id = ?2",
                twb_core::rusqlite::params![sdi_id, tx_id],
            )?;
        }
        let notifications: Vec<Value> = data
            .get("notifications")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        for n in &notifications {
            let Some(obj) = n.as_object() else { continue };
            let ntype = obj
                .get("type")
                .or_else(|| obj.get("Tipo"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned();
            let upper = ntype.trim().to_uppercase();
            let current = records::sdi_get(tx, tx_id)?;
            let existing: std::collections::HashSet<String> = current
                .map(|t| t.notifications)
                .unwrap_or(Value::Array(Vec::new()))
                .as_array()
                .map(|list| {
                    list.iter()
                        .filter_map(|x| x.get("type").and_then(Value::as_str))
                        .map(|t| t.to_uppercase())
                        .collect()
                })
                .unwrap_or_default();
            if existing.contains(&upper) && upper != "NE" {
                continue;
            }
            let detail = obj
                .get("detail")
                .or_else(|| obj.get("Descrizione"))
                .and_then(Value::as_str);
            let date = obj.get("date").and_then(|v| match v {
                Value::String(s) if !s.trim().is_empty() => Some(s.trim().to_owned()),
                _ => None,
            });
            records::sdi_apply_notification(tx, tx_id, &ntype, detail, date.as_deref())?;
        }
        let top_status = data
            .get("status")
            .and_then(Value::as_str)
            .map(|s| s.trim().to_lowercase())
            .unwrap_or_default();
        if notifications.is_empty()
            && [
                "sent",
                "delivered",
                "not_delivered",
                "rejected",
                "accepted",
                "refused",
                "expired",
                "failed",
                "pending",
            ]
            .contains(&top_status.as_str())
        {
            tx.execute(
                "UPDATE invoice_sdi_transmissions SET status = ?1, updated_at = ?2 WHERE id = ?3",
                twb_core::rusqlite::params![top_status, tx.now(), tx_id],
            )?;
        }
        let after = records::sdi_get(tx, tx_id)?;
        Ok(after.map(|t| t.status).unwrap_or_default())
    })
    .await
}

/// Refresh non-final SDI transmissions newer than `max_age_days`. Returns the count refreshed.
pub async fn poll_pending_sdi(app: &App, max_age_days: i64) -> Result<usize> {
    let office = app.read(data::office).await?;
    if !office.sdi_enabled || office.sdi_transport_url.trim().is_empty() {
        return Ok(0);
    }
    let ids = app
        .read(move |r| records::sdi_pending_ids(r, max_age_days))
        .await?;
    let mut count = 0usize;
    for id in ids {
        if app.stopping() {
            break;
        }
        let result = refresh_sdi_status(app, id).await?;
        if result.get("ok").and_then(Value::as_bool) == Some(true) {
            count += 1;
        }
    }
    Ok(count)
}

/// Compliance warnings of the invoice page when `invoices_peppol_compliant` is on.
pub fn peppol_compliance_warnings(
    office: &Office,
    invoice: &EInvoice,
    client: Option<&crate::model::ClientInfo>,
) -> Vec<String> {
    let mut warnings = Vec::new();
    if !office.invoices_peppol_compliant {
        return warnings;
    }
    if office.company_tax_id.trim().is_empty() {
        warnings.push(
            "Company Tax ID (VAT) is missing in Admin → Settings → Company Branding.".to_owned(),
        );
    }
    if office.peppol_sender_endpoint_id.trim().is_empty() {
        warnings.push(
            "Sender Endpoint ID is missing in Admin → Settings → Peppol e-Invoicing.".to_owned(),
        );
    }
    if office.peppol_sender_scheme_id.trim().is_empty() {
        warnings.push(
            "Sender Scheme ID is missing in Admin → Settings → Peppol e-Invoicing.".to_owned(),
        );
    }
    match client {
        Some(client) => {
            if client.custom("peppol_endpoint_id").trim().is_empty() {
                warnings.push("Client Peppol Endpoint ID is missing. Add peppol_endpoint_id to the client's custom fields.".to_owned());
            }
            if client.custom("peppol_scheme_id").trim().is_empty() {
                warnings.push("Client Peppol Scheme ID is missing. Add peppol_scheme_id to the client's custom fields.".to_owned());
            }
        }
        None => {
            let _ = invoice;
            warnings.push(
                "Invoice has no linked client; buyer PEPPOL identifiers cannot be checked."
                    .to_owned(),
            );
        }
    }
    warnings
}
