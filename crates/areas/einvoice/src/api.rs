//! The doors of the area: invoice exports and sends, the inbox, the setup wizard, the bridge and
//! the DATEV export.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use ts_rs::TS;
use twb_core::axum::http::{HeaderMap, StatusCode};
use twb_core::axum::response::Response;
use twb_core::http::Request;
use twb_core::{Ctx, Date, Dec4, Error, Json, Path, Query, Result, files};

use crate::bridge::{self, BridgeConfig, Provider};
use crate::data;
use crate::datev::{self, DatevInvoice};
use crate::fatturapa;
use crate::inbound;
use crate::model::ECreditNote;
use crate::parties;
use crate::records::{self, PeppolTransmission, SdiTransmission};
use crate::service;
use crate::{ubl, xrechnung};

#[derive(Debug, Clone, Serialize, TS)]
pub struct InvoiceEinvoice {
    pub invoice_id: i64,
    pub number: String,
    pub status: String,
    pub currency_code: String,
    pub peppol_enabled: bool,
    pub peppol_recipient_ready: bool,
    pub sdi_enabled: bool,
    pub sdi_recipient_ready: bool,
    pub peppol_history: Vec<PeppolTransmission>,
    pub sdi_history: Vec<SdiTransmission>,
    pub peppol_compliance_warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct WizardInvoice {
    pub id: i64,
    pub number: String,
    pub client_name: String,
    pub status: String,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct WizardSettings {
    pub peppol_enabled: bool,
    pub peppol_provider: String,
    pub peppol_sender_endpoint_id: String,
    pub peppol_sender_scheme_id: String,
    pub peppol_sender_country: String,
    pub peppol_access_point_url: String,
    pub peppol_inbox_enabled: bool,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct WizardView {
    pub settings: WizardSettings,
    pub invoices: Vec<WizardInvoice>,
}

async fn seen(c: &Ctx, id: i64) -> Result<()> {
    let user = c.user()?;
    c.read(move |r| twb_bills::store::visible(r, &user, id).map(|_| ()))
        .await
}

fn refuse_second_tax(inv: &twb_bills::store::Invoice) -> Result<()> {
    if inv.tax2_rate.is_some() || !inv.tax2_amount.is_zero() {
        return Err(Error::invalid(
            "Electronic invoices cannot carry a second tax. Remove the second tax before exporting.",
        ));
    }
    Ok(())
}

fn refuse_credit_second_tax(cn: &ECreditNote) -> Result<()> {
    if cn.tax2_rate.is_some() || !cn.tax2_amount.is_zero() {
        return Err(Error::invalid(
            "Electronic invoices cannot carry a second tax. Remove the second tax before exporting.",
        ));
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Invoice exports
// ---------------------------------------------------------------------------

pub async fn export_ubl(c: Ctx, Path(id): Path<i64>) -> Result<Response> {
    seen(&c, id).await?;
    let ctx = service::invoice_context(&c.app, id).await?;
    refuse_second_tax(&ctx.invoice)?;
    let sender = parties::peppol_sender(&ctx.office).map_err(Error::invalid)?;
    let Some(client) = ctx.client.as_ref() else {
        return Err(Error::invalid("Invoice has no linked client"));
    };
    let (recipient, _, _) = parties::peppol_recipient(&ctx.data, client).map_err(Error::invalid)?;
    let options = parties::peppol_invoice_options(&ctx.office, &ctx.data.number);
    let (xml, _sha) = ubl::build_invoice(&ctx.data, &sender, &recipient, &[], &options)
        .map_err(|e| Error::invalid(e.message))?;
    let filename = format!("{}.xml", ctx.data.number);
    files::download(xml.into_bytes(), &filename)
}

pub async fn export_xrechnung(c: Ctx, Path(id): Path<i64>) -> Result<Response> {
    seen(&c, id).await?;
    let ctx = service::invoice_context(&c.app, id).await?;
    refuse_second_tax(&ctx.invoice)?;
    let Some(client) = ctx.client.as_ref() else {
        return Err(Error::invalid("Invoice must be linked to a client."));
    };
    let issues = xrechnung::validate_xrechnung_ready(&ctx.data, &ctx.office, Some(client));
    if !issues.is_empty() {
        return Err(Error::new(
            StatusCode::BAD_REQUEST,
            "xrechnung_not_ready",
            "xrechnung_not_ready",
        )
        .with("messages", json!(issues)));
    }
    let (xml, _sha) = xrechnung::build_xrechnung_ubl_invoice_xml(&ctx.data, &ctx.office, client)?;
    let filename = format!("{}-xrechnung.xml", ctx.data.number);
    files::download(xml.into_bytes(), &filename)
}

pub async fn export_fatturapa(c: Ctx, Path(id): Path<i64>) -> Result<Response> {
    seen(&c, id).await?;
    let ctx = service::invoice_context(&c.app, id).await?;
    refuse_second_tax(&ctx.invoice)?;
    let issues = fatturapa::validate_fatturapa_ready(&ctx.data, &ctx.office, ctx.client.as_ref());
    if !issues.is_empty() {
        return Err(Error::new(
            StatusCode::BAD_REQUEST,
            "fatturapa_not_ready",
            "fatturapa_not_ready",
        )
        .with("messages", json!(issues)));
    }
    let Some(client) = ctx.client.as_ref() else {
        return Err(Error::invalid("Invoice must be linked to a client."));
    };
    let progressivo = crate::util::progressivo_from_id(ctx.data.id.max(1));
    let (xml, filename, _sha) =
        fatturapa::build_fatturapa_xml(&ctx.data, &ctx.office, client, &progressivo)?;
    files::download(xml.into_bytes(), &filename)
}

// ---------------------------------------------------------------------------
// Credit note exports
// ---------------------------------------------------------------------------

async fn credit_context(c: &Ctx, cn_id: i64) -> Result<(service::InvoiceContext, ECreditNote)> {
    let user = c.user()?;
    let invoice_id: i64 = c
        .read(move |r| {
            r.query_row(
                "SELECT invoice_id FROM credit_notes WHERE id = ?1",
                [cn_id],
                |x| x.get(0),
            )
            .map_err(|_| Error::not_found("Credit note not found"))
        })
        .await?;
    let ctx = service::invoice_context(&c.app, invoice_id).await?;
    let inv = c
        .read(move |r| twb_bills::store::visible(r, &user, invoice_id))
        .await?;
    let _ = inv;
    let invoice_for_read = ctx.invoice.clone();
    let credit: Option<ECreditNote> = c
        .read(move |r| data::credit_note_data(r, cn_id, &invoice_for_read))
        .await?;
    let credit = credit.ok_or_else(|| Error::not_found("Credit note not found"))?;
    Ok((ctx, credit))
}

pub async fn export_credit_note_ubl(c: Ctx, Path(cn_id): Path<i64>) -> Result<Response> {
    let (ctx, credit) = credit_context(&c, cn_id).await?;
    refuse_credit_second_tax(&credit)?;
    refuse_second_tax(&ctx.invoice)?;
    let supplier = parties::peppol_sender(&ctx.office).unwrap_or_else(|_| crate::model::Party {
        endpoint_id: ctx.office.peppol_sender_endpoint_id.trim().to_owned(),
        endpoint_scheme_id: {
            let s = ctx.office.peppol_sender_scheme_id.trim();
            if s.is_empty() {
                "0088".to_owned()
            } else {
                s.to_owned()
            }
        },
        name: {
            let n = ctx.office.company_name.trim();
            if n.is_empty() {
                "Supplier".to_owned()
            } else {
                n.to_owned()
            }
        },
        tax_id: {
            let t = ctx.office.company_tax_id.trim();
            if t.is_empty() {
                None
            } else {
                Some(t.to_owned())
            }
        },
        ..Default::default()
    });
    let customer = match ctx.client.as_ref() {
        Some(client) => parties::peppol_recipient(&ctx.data, client)
            .map(|(p, _, _)| p)
            .unwrap_or_else(|_| crate::model::Party::default()),
        None => crate::model::Party::default(),
    };
    let customer = if customer.endpoint_id.is_empty() {
        crate::model::Party {
            endpoint_id: ctx.data.buyer_reference.clone().unwrap_or_default(),
            endpoint_scheme_id: "0088".to_owned(),
            name: if ctx.data.client_name.trim().is_empty() {
                "Customer".to_owned()
            } else {
                ctx.data.client_name.clone()
            },
            ..customer
        }
    } else {
        customer
    };
    let (xml, _doc_id) = ubl::build_credit_note(&credit, &ctx.data, &supplier, &customer)?;
    let filename = format!("credit-note-{}-ubl.xml", credit.number);
    files::download(xml.into_bytes(), &filename)
}

pub async fn export_credit_note_fatturapa(c: Ctx, Path(cn_id): Path<i64>) -> Result<Response> {
    let (ctx, credit) = credit_context(&c, cn_id).await?;
    refuse_credit_second_tax(&credit)?;
    refuse_second_tax(&ctx.invoice)?;
    let Some(client) = ctx.client.as_ref() else {
        return Err(Error::invalid("Invoice must be linked to a client."));
    };
    let (bytes, filename) =
        fatturapa::build_fatturapa_credit_note_xml(&credit, &ctx.data, &ctx.office, client)?;
    files::download(bytes, &filename)
}

// ---------------------------------------------------------------------------
// Invoice sends
// ---------------------------------------------------------------------------

pub async fn send_peppol(c: Ctx, Path(id): Path<i64>) -> Result<(StatusCode, Json<Value>)> {
    seen(&c, id).await?;
    let user = c.user()?;
    let inv = c.read(move |r| twb_bills::store::get(r, id)).await?;
    refuse_second_tax(&inv)?;
    let outcome = service::send_peppol(&c.app, Some(user.id), id)
        .await
        .map_err(|e| Error::new(StatusCode::BAD_GATEWAY, "send_failed", e.message))?;
    let ok = outcome.success;
    let mut payload = json!({
        "success": ok,
        "message": if ok { "Invoice sent via Peppol" } else { "Failed to send via Peppol" },
        "peppol_tx_id": outcome.tx_id,
        "pdf_attached": outcome.pdf_status == "embedded",
        "pdf_status": outcome.pdf_status,
        "attachment_filenames": outcome.attachment_filenames,
    });
    if !ok {
        payload["error"] = Value::String("Failed to send invoice via Peppol".to_owned());
        payload["detail"] = Value::String(outcome.message);
    }
    Ok((
        if ok {
            StatusCode::OK
        } else {
            StatusCode::BAD_REQUEST
        },
        Json(payload),
    ))
}

pub async fn send_sdi(c: Ctx, Path(id): Path<i64>) -> Result<(StatusCode, Json<Value>)> {
    seen(&c, id).await?;
    let user = c.user()?;
    let inv = c.read(move |r| twb_bills::store::get(r, id)).await?;
    refuse_second_tax(&inv)?;
    let outcome = service::send_sdi(&c.app, Some(user.id), id)
        .await
        .map_err(|e| Error::new(StatusCode::BAD_GATEWAY, "send_failed", e.message))?;
    let ok = outcome.success;
    let mut payload = json!({
        "success": ok,
        "sdi_tx_id": outcome.tx_id,
        "status": outcome.status,
        "filename": outcome.filename,
        "message": if ok { "Invoice sent via SDI" } else { "Failed to send via SDI" },
    });
    if !ok {
        payload["error"] = Value::String("Failed to send invoice via SDI".to_owned());
        payload["detail"] = Value::String(outcome.message);
    }
    Ok((
        if ok {
            StatusCode::OK
        } else {
            StatusCode::BAD_REQUEST
        },
        Json(payload),
    ))
}

pub async fn refresh_sdi(c: Ctx, Path(tx_id): Path<i64>) -> Result<Json<Value>> {
    let tx = c.read(move |r| records::sdi_get(r, tx_id)).await?;
    let Some(tx) = tx else {
        return Err(Error::not_found("SDI transmission not found"));
    };
    seen(&c, tx.invoice_id).await?;
    let result = service::refresh_sdi_status(&c.app, tx_id).await?;
    if result.get("ok").and_then(Value::as_bool) != Some(true) {
        return Err(Error::new(
            StatusCode::BAD_REQUEST,
            "refresh_failed",
            "Refresh failed",
        ));
    }
    let updated = c.read(move |r| records::sdi_get(r, tx_id)).await?;
    Ok(Json(json!({
        "success": true,
        "status": result.get("status").cloned().unwrap_or(Value::Null),
        "transmission": updated,
    })))
}

pub async fn invoice_einvoice(c: Ctx, Path(id): Path<i64>) -> Result<Json<InvoiceEinvoice>> {
    seen(&c, id).await?;
    let user = c.user()?;
    let out = c
        .read(move |r| {
            let office = data::office(r)?;
            let inv = twb_bills::store::visible(r, &user, id)?;
            let client = data::client(r, inv.client_id)?;
            let data = data::invoice_data(r, &inv)?;
            let peppol_history = records::peppol_list(r, id)?;
            let sdi_history = records::sdi_list(r, id)?;
            let peppol_recipient_ready = client.as_ref().is_some_and(|cl| {
                !cl.custom("peppol_endpoint_id").trim().is_empty()
                    && !cl.custom("peppol_scheme_id").trim().is_empty()
            });
            let sdi_recipient_ready = client
                .as_ref()
                .is_some_and(|cl| !fatturapa::resolve_codice_destinatario(cl).0.is_empty());
            let warnings = service::peppol_compliance_warnings(&office, &data, client.as_ref());
            Ok(InvoiceEinvoice {
                invoice_id: id,
                number: inv.display_number().to_owned(),
                status: inv.status.clone(),
                currency_code: inv.currency_code.clone(),
                peppol_enabled: office.peppol_enabled,
                peppol_recipient_ready,
                sdi_enabled: office.sdi_enabled,
                sdi_recipient_ready,
                peppol_history,
                sdi_history,
                peppol_compliance_warnings: warnings,
            })
        })
        .await?;
    Ok(Json(out))
}

// ---------------------------------------------------------------------------
// Peppol inbox
// ---------------------------------------------------------------------------

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct InboxQuery {
    pub status: Option<String>,
}

pub async fn inbox_list(
    c: Ctx,
    Query(filter): Query<InboxQuery>,
    Query(q): Query<twb_core::ListQuery>,
) -> Result<Json<Value>> {
    let page = q.page.unwrap_or(1).max(1);
    let per_page = q.per_page.unwrap_or(50).clamp(1, 100);
    let status = filter.status.filter(|s| !s.trim().is_empty());
    let (items, total) = c
        .read(move |r| records::inbound_list(r, status.as_deref(), page, per_page))
        .await?;
    let p = twb_core::Page {
        items,
        total,
        page,
        per_page,
    };
    Ok(Json(p.also_as("documents")?))
}

pub async fn inbox_get(c: Ctx, Path(id): Path<i64>) -> Result<Json<Value>> {
    let doc = c
        .read(move |r| records::inbound_get(r, id, true))
        .await?
        .ok_or_else(|| Error::not_found("Inbound document not found"))?;
    Ok(Json(json!({"document": doc})))
}

pub async fn inbox_ubl(c: Ctx, Path(id): Path<i64>) -> Result<Response> {
    let found = c.read(move |r| records::inbound_ubl(r, id)).await?;
    let Some((number, xml)) = found else {
        return Err(Error::not_found("Inbound document not found"));
    };
    let Some(xml) = xml.filter(|x| !x.trim().is_empty()) else {
        return Err(Error::invalid("No UBL XML is stored for this document."));
    };
    let filename = format!(
        "{}.xml",
        number
            .filter(|n| !n.trim().is_empty())
            .unwrap_or_else(|| format!("inbound-{id}"))
    );
    files::download(xml.into_bytes(), &filename)
}

pub async fn inbox_poll(c: Ctx) -> Result<Json<Value>> {
    let result = inbound::poll_and_import(&c.app, 100).await;
    Ok(Json(result))
}

// ---------------------------------------------------------------------------
// Peppol setup wizard
// ---------------------------------------------------------------------------

pub async fn wizard_view(c: Ctx) -> Result<Json<WizardView>> {
    let user = c.user()?;
    let (settings, invoices) = c
        .read(move |r| {
            let office = data::office(r)?;
            let invoices = if user.is_admin {
                let mut q = r.prepare(
                    "SELECT id, invoice_number, client_name, status FROM invoices ORDER BY id DESC LIMIT 20",
                )?;
                let rows = q.query_map([], |x| {
                    Ok(WizardInvoice {
                        id: x.get(0)?,
                        number: x.get(1)?,
                        client_name: x.get(2)?,
                        status: x.get(3)?,
                    })
                })?;
                rows.collect::<twb_core::rusqlite::Result<Vec<_>>>()?
            } else {
                Vec::new()
            };
            Ok((
                WizardSettings {
                    peppol_enabled: office.peppol_enabled,
                    peppol_provider: office.peppol_provider.clone(),
                    peppol_sender_endpoint_id: office.peppol_sender_endpoint_id.clone(),
                    peppol_sender_scheme_id: office.peppol_sender_scheme_id.clone(),
                    peppol_sender_country: office.peppol_sender_country.clone(),
                    peppol_access_point_url: office.peppol_access_point_url.clone(),
                    peppol_inbox_enabled: office.peppol_inbox_enabled,
                },
                invoices,
            ))
        })
        .await?;
    Ok(Json(WizardView { settings, invoices }))
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct CheckBridgeInput {
    pub bridge_base_url: Option<String>,
    pub bridge_token: Option<String>,
}

pub async fn wizard_check_bridge(
    c: Ctx,
    Json(input): Json<CheckBridgeInput>,
) -> Result<(StatusCode, Json<Value>)> {
    let base = input
        .bridge_base_url
        .unwrap_or_default()
        .trim()
        .trim_end_matches('/')
        .to_owned();
    let token = input.bridge_token.unwrap_or_default().trim().to_owned();
    if base.is_empty() {
        return Ok((
            StatusCode::BAD_REQUEST,
            Json(json!({"ok": false, "error": "Missing bridge_base_url"})),
        ));
    }
    let parsed = match twb_core::http::Url::parse(&base) {
        Ok(u) if matches!(u.scheme(), "http" | "https") && u.host_str().is_some() => u,
        _ => {
            return Ok((
                StatusCode::BAD_REQUEST,
                Json(json!({"ok": false, "error": "Invalid bridge URL"})),
            ));
        }
    };
    let _ = parsed;
    let health_url = format!("{base}/health");
    let test_url = format!("{base}/test");
    let auth = |mut req: Request| {
        req = req.header("Accept", "application/json");
        if !token.is_empty() {
            req = req.header("Authorization", format!("Bearer {token}"));
        }
        req.timeout = Some(std::time::Duration::from_secs(5));
        req
    };
    let health_reply = match c.app.send(auth(Request::get(&health_url))).await {
        Ok(r) => r,
        Err(_) => {
            return Ok((
                StatusCode::BAD_REQUEST,
                Json(json!({"ok": false, "error": "Failed to reach bridge /health"})),
            ));
        }
    };
    if health_reply.status >= 400 {
        return Ok((
            StatusCode::BAD_REQUEST,
            Json(json!({
                "ok": false,
                "error": format!("Bridge /health returned HTTP {}", health_reply.status)
            })),
        ));
    }
    let health_json: Value = health_reply.json().unwrap_or_else(|_| json!({}));
    let test_reply = match c.app.send(auth(Request::post(&test_url))).await {
        Ok(r) => r,
        Err(_) => {
            return Ok((
                StatusCode::BAD_REQUEST,
                Json(json!({
                    "ok": false,
                    "error": "Failed to call bridge /test",
                    "health": health_json
                })),
            ));
        }
    };
    if test_reply.status >= 400 {
        return Ok((
            StatusCode::BAD_REQUEST,
            Json(json!({
                "ok": false,
                "error": format!("Bridge /test returned HTTP {}", test_reply.status),
                "health": health_json
            })),
        ));
    }
    let test_json: Value = test_reply.json().unwrap_or_else(|_| json!({}));
    Ok((
        StatusCode::OK,
        Json(json!({"ok": true, "health": health_json, "test": test_json})),
    ))
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct ApplyInput {
    pub bridge_base_url: Option<String>,
    pub bridge_token: Option<String>,
    pub provider_label: Option<String>,
    pub sender_endpoint_id: Option<String>,
    pub sender_scheme_id: Option<String>,
    pub sender_country: Option<String>,
}

pub async fn wizard_apply(
    c: Ctx,
    Json(input): Json<ApplyInput>,
) -> Result<(StatusCode, Json<Value>)> {
    let base = input
        .bridge_base_url
        .unwrap_or_default()
        .trim()
        .trim_end_matches('/')
        .to_owned();
    let token = input.bridge_token.unwrap_or_default().trim().to_owned();
    let provider_label = {
        let p = input.provider_label.unwrap_or_default().trim().to_owned();
        if p.is_empty() {
            "generic".to_owned()
        } else {
            p
        }
    };
    let sender_endpoint_id = input
        .sender_endpoint_id
        .unwrap_or_default()
        .trim()
        .to_owned();
    let sender_scheme_id = input.sender_scheme_id.unwrap_or_default().trim().to_owned();
    let sender_country = input.sender_country.unwrap_or_default().trim().to_owned();
    if base.is_empty() {
        return Ok((
            StatusCode::BAD_REQUEST,
            Json(json!({"ok": false, "error": "Missing bridge_base_url"})),
        ));
    }
    if sender_endpoint_id.is_empty() || sender_scheme_id.is_empty() {
        return Ok((
            StatusCode::BAD_REQUEST,
            Json(json!({"ok": false, "error": "Missing sender endpoint_id/scheme_id"})),
        ));
    }
    let url = format!("{base}/send");
    let inbox_enabled = provider_label
        .to_lowercase()
        .replace([' ', '-'], "")
        .contains("letspeppol");
    let url_for_reply = url.clone();
    c.write(move |tx| {
        tx.set_setting("peppol_enabled", "true")?;
        tx.set_setting("peppol_transport_mode", "generic")?;
        tx.set_setting("peppol_provider", &provider_label)?;
        tx.set_setting("peppol_sender_endpoint_id", &sender_endpoint_id)?;
        tx.set_setting("peppol_sender_scheme_id", &sender_scheme_id)?;
        tx.set_setting("peppol_sender_country", &sender_country)?;
        tx.set_setting("peppol_access_point_url", &url)?;
        if !token.is_empty() {
            tx.set_setting("peppol_access_point_token", &token)?;
        }
        if inbox_enabled {
            tx.set_setting("peppol_inbox_enabled", "true")?;
        }
        Ok(())
    })
    .await?;
    Ok((
        StatusCode::OK,
        Json(json!({
            "ok": true,
            "message": "Peppol settings saved",
            "peppol_access_point_url": url_for_reply
        })),
    ))
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct SendTestInput {
    pub invoice_id: Option<Value>,
}

pub async fn wizard_send_test(
    c: Ctx,
    Json(input): Json<SendTestInput>,
) -> Result<(StatusCode, Json<Value>)> {
    let invoice_id = match input.invoice_id {
        Some(Value::Number(n)) => n.as_i64(),
        Some(Value::String(s)) => s.trim().parse::<i64>().ok(),
        _ => None,
    };
    let Some(invoice_id) = invoice_id else {
        return Ok((
            StatusCode::BAD_REQUEST,
            Json(json!({"ok": false, "error": "Invalid invoice_id"})),
        ));
    };
    let exists = c
        .read(move |r| twb_bills::store::find(r, invoice_id))
        .await?;
    if exists.is_none() {
        return Ok((
            StatusCode::NOT_FOUND,
            Json(json!({"ok": false, "error": "Invoice not found"})),
        ));
    }
    let user = c.user()?;
    match service::send_peppol(&c.app, Some(user.id), invoice_id).await {
        Ok(outcome) if outcome.success => Ok((
            StatusCode::OK,
            Json(json!({
                "ok": true,
                "message": "Invoice sent via Peppol",
                "peppol_tx_id": outcome.tx_id
            })),
        )),
        Ok(outcome) => Ok((
            StatusCode::BAD_REQUEST,
            Json(json!({
                "ok": false,
                "error": "Failed to send invoice via Peppol",
                "peppol_tx_id": outcome.tx_id
            })),
        )),
        Err(_) => Ok((
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({"ok": false, "error": "Failed to send invoice via Peppol"})),
        )),
    }
}

// ---------------------------------------------------------------------------
// Peppol bridge endpoints
// ---------------------------------------------------------------------------

fn authorization(headers: &HeaderMap) -> Option<String> {
    headers
        .get("authorization")
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned)
}

fn unauthorized() -> (StatusCode, Json<Value>) {
    (
        StatusCode::UNAUTHORIZED,
        Json(json!({"ok": false, "error": "Unauthorized"})),
    )
}

fn bridge_error(status: StatusCode) -> (StatusCode, Json<Value>) {
    (
        status,
        Json(json!({"ok": false, "error": "An unexpected error occurred"})),
    )
}

async fn bridge_config(c: &Ctx) -> Result<BridgeConfig> {
    c.read(|r| Ok(bridge::load_config(r))).await
}

pub async fn bridge_index() -> Json<Value> {
    Json(json!({
        "service": "peppol-bridge",
        "endpoints": [
            "/api/v1/peppol-bridge/health",
            "/api/v1/peppol-bridge/test",
            "/api/v1/peppol-bridge/send",
            "/api/v1/peppol-bridge/message/{id}/status",
            "/api/v1/peppol-bridge/inbox",
            "/api/v1/peppol-bridge/inbox/ack"
        ]
    }))
}

pub async fn bridge_health(c: Ctx) -> Result<Json<Value>> {
    let cfg = bridge_config(&c).await?;
    let now = c.read(|r| Ok(r.now().unix())).await?;
    Ok(Json(json!({
        "ok": true,
        "service": "peppol-bridge",
        "provider": bridge::provider_label(&cfg),
        "time": now
    })))
}

pub async fn bridge_test(c: Ctx) -> Result<(StatusCode, Json<Value>)> {
    let cfg = bridge_config(&c).await?;
    let provider = match Provider::build(&cfg) {
        Ok(p) => p,
        Err(_) => return Ok(bridge_error(StatusCode::BAD_REQUEST)),
    };
    match provider.test_credentials(&c.app).await {
        Ok(data) => Ok((
            StatusCode::OK,
            Json(json!({"ok": true, "provider": provider.name(), "data": data})),
        )),
        Err(_) => Ok(bridge_error(StatusCode::BAD_REQUEST)),
    }
}

pub async fn bridge_send(
    c: Ctx,
    headers: HeaderMap,
    Json(payload): Json<Value>,
) -> Result<(StatusCode, Json<Value>)> {
    let cfg = bridge_config(&c).await?;
    if !bridge::bridge_allowed(&cfg, authorization(&headers).as_deref()) {
        return Ok(unauthorized());
    }
    let contract = match bridge::validate_send_contract(&payload) {
        Ok(c) => c,
        Err(message) => {
            return Ok((
                StatusCode::BAD_REQUEST,
                Json(json!({"ok": false, "error": message})),
            ));
        }
    };
    let provider = match Provider::build(&cfg) {
        Ok(p) => p,
        Err(_) => return Ok(bridge_error(StatusCode::BAD_GATEWAY)),
    };
    match provider
        .send_ubl(
            &c.app,
            &contract.ubl_xml,
            &contract.sender_endpoint_id,
            &contract.sender_scheme_id,
            &contract.recipient_endpoint_id,
            &contract.recipient_scheme_id,
            &contract.document_id,
            &contract.document_type_id,
            &contract.process_id,
        )
        .await
    {
        Ok(result) => Ok((
            StatusCode::OK,
            Json(json!({
                "ok": true,
                "message_id": result.message_id,
                "provider": provider.name(),
                "raw": result.raw
            })),
        )),
        Err(_) => Ok(bridge_error(StatusCode::BAD_GATEWAY)),
    }
}

pub async fn bridge_message_status(
    c: Ctx,
    headers: HeaderMap,
    Path(message_id): Path<String>,
) -> Result<(StatusCode, Json<Value>)> {
    let cfg = bridge_config(&c).await?;
    if !bridge::bridge_allowed(&cfg, authorization(&headers).as_deref()) {
        return Ok(unauthorized());
    }
    let provider = match Provider::build(&cfg) {
        Ok(p) => p,
        Err(_) => return Ok(bridge_error(StatusCode::BAD_GATEWAY)),
    };
    match provider.get_status(&c.app, &message_id).await {
        Ok(data) => {
            let mut reply = match data {
                Value::Object(map) => map,
                other => {
                    let mut map = serde_json::Map::new();
                    map.insert("data".to_owned(), other);
                    map
                }
            };
            reply.insert("ok".to_owned(), Value::Bool(true));
            reply.insert(
                "provider".to_owned(),
                Value::String(provider.name().to_owned()),
            );
            Ok((StatusCode::OK, Json(Value::Object(reply))))
        }
        Err(_) => Ok(bridge_error(StatusCode::BAD_GATEWAY)),
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct InboxSizeQuery {
    pub size: Option<String>,
}

pub async fn bridge_inbox(
    c: Ctx,
    headers: HeaderMap,
    Query(q): Query<InboxSizeQuery>,
) -> Result<(StatusCode, Json<Value>)> {
    let cfg = bridge_config(&c).await?;
    if !bridge::bridge_allowed(&cfg, authorization(&headers).as_deref()) {
        return Ok(unauthorized());
    }
    let size = q
        .size
        .as_deref()
        .and_then(|s| s.trim().parse::<i64>().ok())
        .unwrap_or(100);
    let provider = match Provider::build(&cfg) {
        Ok(p) => p,
        Err(_) => return Ok(bridge_error(StatusCode::BAD_GATEWAY)),
    };
    match provider.list_inbox(&c.app, size).await {
        Ok(documents) => Ok((
            StatusCode::OK,
            Json(json!({"ok": true, "provider": provider.name(), "documents": documents})),
        )),
        Err(_) => Ok(bridge_error(StatusCode::BAD_GATEWAY)),
    }
}

pub async fn bridge_inbox_ack(
    c: Ctx,
    headers: HeaderMap,
    Json(payload): Json<Value>,
) -> Result<(StatusCode, Json<Value>)> {
    let cfg = bridge_config(&c).await?;
    if !bridge::bridge_allowed(&cfg, authorization(&headers).as_deref()) {
        return Ok(unauthorized());
    }
    let Some(obj) = payload.as_object() else {
        return Ok((
            StatusCode::BAD_REQUEST,
            Json(json!({"ok": false, "error": "Payload must be a JSON object"})),
        ));
    };
    let ids: Vec<String> = obj
        .get("ids")
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .map(|v| match v {
                    Value::String(s) => s.trim().to_owned(),
                    Value::Number(n) => n.to_string(),
                    Value::Null => String::new(),
                    other => other.to_string(),
                })
                .filter(|s| !s.is_empty())
                .collect()
        })
        .unwrap_or_default();
    if ids.is_empty() {
        return Ok((
            StatusCode::BAD_REQUEST,
            Json(json!({"ok": false, "error": "Missing ids[]"})),
        ));
    }
    let no_archive = obj
        .get("no_archive")
        .or_else(|| obj.get("noArchive"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let provider = match Provider::build(&cfg) {
        Ok(p) => p,
        Err(_) => return Ok(bridge_error(StatusCode::BAD_GATEWAY)),
    };
    match provider.ack_downloaded(&c.app, &ids, no_archive).await {
        Ok(()) => Ok((
            StatusCode::OK,
            Json(json!({"ok": true, "provider": provider.name(), "acked": ids.len()})),
        )),
        Err(_) => Ok(bridge_error(StatusCode::BAD_GATEWAY)),
    }
}

// ---------------------------------------------------------------------------
// DATEV export
// ---------------------------------------------------------------------------

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct DatevQuery {
    pub consultant_number: Option<String>,
    pub client_number: Option<String>,
    pub account_revenue: Option<String>,
    pub account_receivable: Option<String>,
    pub fiscal_year_start: Option<String>,
}

pub async fn datev_export(c: Ctx, Query(q): Query<DatevQuery>) -> Result<Response> {
    let (consultant, client_nr, revenue, receivable, fiscal_start) = c
        .read(move |r| {
            let consultant = q
                .consultant_number
                .clone()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or(r.setting::<String>("datev_consultant_number")?);
            let client_nr = q
                .client_number
                .clone()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or(r.setting::<String>("datev_client_number")?);
            let revenue = q
                .account_revenue
                .clone()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or(r.setting::<String>("datev_account_revenue")?);
            let receivable = q
                .account_receivable
                .clone()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or(r.setting::<String>("datev_account_receivable")?);
            let fiscal_start = match q
                .fiscal_year_start
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                Some(text) => Date::parse(text).ok(),
                None => None,
            };
            Ok((consultant, client_nr, revenue, receivable, fiscal_start))
        })
        .await?;
    let invoices = c
        .read(|r| {
            let mut stmt = r.prepare(
                "SELECT total_amount, issue_date, invoice_number, id, client_name
                 FROM invoices WHERE status IN ('sent', 'paid') ORDER BY issue_date ASC, id ASC LIMIT 500",
            )?;
            let rows = stmt.query_map([], |x| {
                Ok(DatevInvoice {
                    total_amount: x.get::<_, Dec4>(0)?,
                    issue_date: x.get::<_, Option<Date>>(1)?,
                    invoice_number: x.get::<_, String>(2)?,
                    id: x.get::<_, i64>(3)?,
                    client_name: x.get::<_, Option<String>>(4)?,
                })
            })?;
            rows.collect::<twb_core::rusqlite::Result<Vec<_>>>()
                .map_err(Error::from)
        })
        .await?;
    let csv = datev::build_datev_buchungsstapel(
        &invoices,
        &consultant,
        &client_nr,
        &revenue,
        &receivable,
        fiscal_start,
    );
    let filename = format!(
        "EXTF_Buchungsstapel_{}.csv",
        chrono::Utc::now().format("%Y%m%d_%H%M%S")
    );
    files::download(csv.into_bytes(), &filename)
}
