//! The rows of `invoice_peppol_transmissions`, `invoice_sdi_transmissions` and
//! `peppol_inbound_documents`, with the data rules of the old models.

use serde::Serialize;
use serde_json::Value;
use ts_rs::TS;
use twb_core::rusqlite::{OptionalExtension, Row, params};
use twb_core::{Date, Dec4, Error, Instant, Reader, Result, Tx};

pub const SDI_FINAL_STATUSES: &[&str] = &[
    "delivered",
    "not_delivered",
    "rejected",
    "accepted",
    "refused",
    "expired",
    "failed",
];

/// SDI notification types and their transmission status.
pub fn sdi_notification_status(kind: &str) -> Option<&'static str> {
    match kind.to_uppercase().as_str() {
        "RC" => Some("delivered"),
        "NS" => Some("rejected"),
        "MC" => Some("not_delivered"),
        "NE" => Some("accepted"),
        "DT" => Some("expired"),
        "AT" => Some("failed"),
        _ => None,
    }
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct PeppolTransmission {
    pub id: i64,
    pub invoice_id: i64,
    pub provider: String,
    pub status: String,
    pub sender_endpoint_id: Option<String>,
    pub sender_scheme_id: Option<String>,
    pub recipient_endpoint_id: Option<String>,
    pub recipient_scheme_id: Option<String>,
    pub document_id: Option<String>,
    pub ubl_sha256: Option<String>,
    pub message_id: Option<String>,
    pub error_message: Option<String>,
    pub created_at: Instant,
    pub sent_at: Option<Instant>,
}

const PEPPOL_COLS: &str = "id, invoice_id, provider, status, sender_endpoint_id, sender_scheme_id,
    recipient_endpoint_id, recipient_scheme_id, document_id, ubl_sha256, message_id, error_message,
    created_at, sent_at";

fn read_peppol(x: &Row) -> twb_core::rusqlite::Result<PeppolTransmission> {
    Ok(PeppolTransmission {
        id: x.get(0)?,
        invoice_id: x.get(1)?,
        provider: x.get(2)?,
        status: x.get(3)?,
        sender_endpoint_id: x.get(4)?,
        sender_scheme_id: x.get(5)?,
        recipient_endpoint_id: x.get(6)?,
        recipient_scheme_id: x.get(7)?,
        document_id: x.get(8)?,
        ubl_sha256: x.get(9)?,
        message_id: x.get(10)?,
        error_message: x.get(11)?,
        created_at: x.get(12)?,
        sent_at: x.get(13)?,
    })
}

pub struct NewPeppolTransmission {
    pub invoice_id: i64,
    pub provider: String,
    pub sender_endpoint_id: String,
    pub sender_scheme_id: String,
    pub recipient_endpoint_id: String,
    pub recipient_scheme_id: String,
    pub document_id: String,
    pub ubl_sha256: String,
    pub ubl_xml: String,
}

pub fn create_peppol(tx: &Tx, new: &NewPeppolTransmission) -> Result<i64> {
    tx.execute(
        "INSERT INTO invoice_peppol_transmissions
           (invoice_id, provider, status, sender_endpoint_id, sender_scheme_id,
            recipient_endpoint_id, recipient_scheme_id, document_id, ubl_sha256, ubl_xml, created_at)
         VALUES (?1, ?2, 'pending', ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
        params![
            new.invoice_id,
            new.provider,
            new.sender_endpoint_id,
            new.sender_scheme_id,
            new.recipient_endpoint_id,
            new.recipient_scheme_id,
            new.document_id,
            new.ubl_sha256,
            new.ubl_xml,
            tx.now()
        ],
    )?;
    Ok(tx.last_insert_rowid())
}

pub fn peppol_get(r: &Reader, id: i64) -> Result<Option<PeppolTransmission>> {
    Ok(r.query_row(
        &format!("SELECT {PEPPOL_COLS} FROM invoice_peppol_transmissions WHERE id = ?1"),
        [id],
        read_peppol,
    )
    .optional()?)
}

pub fn peppol_list(r: &Reader, invoice_id: i64) -> Result<Vec<PeppolTransmission>> {
    let mut q = r.prepare(&format!(
        "SELECT {PEPPOL_COLS} FROM invoice_peppol_transmissions WHERE invoice_id = ?1 ORDER BY created_at DESC, id DESC"
    ))?;
    let rows = q.query_map([invoice_id], read_peppol)?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

/// `mark_sent` of the old model.
pub fn peppol_mark_sent(
    tx: &Tx,
    id: i64,
    message_id: Option<&str>,
    response: Option<&Value>,
) -> Result<()> {
    let now = tx.now();
    tx.execute(
        "UPDATE invoice_peppol_transmissions SET status = 'sent', sent_at = ?1,
           message_id = CASE WHEN ?2 IS NOT NULL AND ?2 <> '' THEN ?2 ELSE message_id END,
           response_payload = coalesce(?3, response_payload)
         WHERE id = ?4",
        params![
            now,
            message_id.unwrap_or(""),
            response.map(|v| v.to_string()),
            id
        ],
    )?;
    Ok(())
}

/// `mark_failed` of the old model.
pub fn peppol_mark_failed(
    tx: &Tx,
    id: i64,
    error_message: &str,
    response: Option<&Value>,
) -> Result<()> {
    let message = if error_message.is_empty() {
        "Unknown error"
    } else {
        error_message
    };
    tx.execute(
        "UPDATE invoice_peppol_transmissions SET status = 'failed', error_message = ?1,
           response_payload = coalesce(?2, response_payload)
         WHERE id = ?3",
        params![message, response.map(|v| v.to_string()), id],
    )?;
    Ok(())
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct SdiTransmission {
    pub id: i64,
    pub invoice_id: i64,
    pub filename: Option<String>,
    pub progressivo: Option<String>,
    pub formato: Option<String>,
    pub xml_sha256: Option<String>,
    pub status: String,
    pub sdi_identifier: Option<String>,
    pub message_id: Option<String>,
    pub error_message: Option<String>,
    #[ts(type = "unknown")]
    pub notifications: Value,
    pub created_at: Instant,
    pub sent_at: Option<Instant>,
    pub updated_at: Instant,
}

const SDI_COLS: &str = "id, invoice_id, filename, progressivo, formato, xml_sha256, status,
    sdi_identifier, message_id, error_message, notifications, created_at, sent_at, updated_at";

fn parse_notifications(text: Option<String>) -> Value {
    text.and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .filter(Value::is_array)
        .unwrap_or_else(|| Value::Array(Vec::new()))
}

fn read_sdi(x: &Row) -> twb_core::rusqlite::Result<SdiTransmission> {
    Ok(SdiTransmission {
        id: x.get(0)?,
        invoice_id: x.get(1)?,
        filename: x.get(2)?,
        progressivo: x.get(3)?,
        formato: x.get(4)?,
        xml_sha256: x.get(5)?,
        status: x.get(6)?,
        sdi_identifier: x.get(7)?,
        message_id: x.get(8)?,
        error_message: x.get(9)?,
        notifications: parse_notifications(x.get(10)?),
        created_at: x.get(11)?,
        sent_at: x.get(12)?,
        updated_at: x.get(13)?,
    })
}

pub fn create_sdi(tx: &Tx, invoice_id: i64, formato: &str) -> Result<i64> {
    let now = tx.now();
    tx.execute(
        "INSERT INTO invoice_sdi_transmissions (invoice_id, status, formato, progressivo, created_at, updated_at)
         VALUES (?1, 'pending', ?2, '', ?3, ?3)",
        params![invoice_id, formato, now],
    )?;
    Ok(tx.last_insert_rowid())
}

pub fn sdi_get(r: &Reader, id: i64) -> Result<Option<SdiTransmission>> {
    Ok(r.query_row(
        &format!("SELECT {SDI_COLS} FROM invoice_sdi_transmissions WHERE id = ?1"),
        [id],
        read_sdi,
    )
    .optional()?)
}

pub fn sdi_list(r: &Reader, invoice_id: i64) -> Result<Vec<SdiTransmission>> {
    let mut q = r.prepare(&format!(
        "SELECT {SDI_COLS} FROM invoice_sdi_transmissions WHERE invoice_id = ?1 ORDER BY created_at DESC, id DESC"
    ))?;
    let rows = q.query_map([invoice_id], read_sdi)?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

pub fn sdi_store_xml(
    tx: &Tx,
    id: i64,
    progressivo: &str,
    filename: &str,
    xml: &str,
    sha: &str,
) -> Result<()> {
    tx.execute(
        "UPDATE invoice_sdi_transmissions SET progressivo = ?1, filename = ?2, xml = ?3,
           xml_sha256 = ?4, updated_at = ?5 WHERE id = ?6",
        params![progressivo, filename, xml, sha, tx.now(), id],
    )?;
    Ok(())
}

/// `mark_sent` of the old model.
pub fn sdi_mark_sent(
    tx: &Tx,
    id: i64,
    message_id: Option<&str>,
    sdi_identifier: Option<&str>,
    response: Option<&Value>,
) -> Result<()> {
    let now = tx.now();
    let current: Option<String> = tx
        .query_row(
            "SELECT notifications FROM invoice_sdi_transmissions WHERE id = ?1",
            [id],
            |x| x.get(0),
        )
        .optional()?
        .flatten();
    let mut notes = parse_notifications(current);
    if let Some(response) = response
        && let Some(list) = notes.as_array_mut()
    {
        list.push(serde_json::json!({
            "type": "send_response",
            "payload": response,
            "date": now.to_string(),
        }));
    }
    tx.execute(
        "UPDATE invoice_sdi_transmissions SET status = 'sent', sent_at = ?1, updated_at = ?1,
           message_id = CASE WHEN ?2 IS NOT NULL AND ?2 <> '' THEN ?2 ELSE message_id END,
           sdi_identifier = CASE WHEN ?3 IS NOT NULL AND ?3 <> '' THEN ?3 ELSE sdi_identifier END,
           notifications = ?4
         WHERE id = ?5",
        params![
            now,
            message_id.unwrap_or(""),
            sdi_identifier.unwrap_or(""),
            notes.to_string(),
            id
        ],
    )?;
    Ok(())
}

/// `mark_failed` of the old model.
pub fn sdi_mark_failed(
    tx: &Tx,
    id: i64,
    error_message: &str,
    response: Option<&Value>,
) -> Result<()> {
    let now = tx.now();
    let message = if error_message.is_empty() {
        "Unknown error"
    } else {
        error_message
    };
    let current: Option<String> = tx
        .query_row(
            "SELECT notifications FROM invoice_sdi_transmissions WHERE id = ?1",
            [id],
            |x| x.get(0),
        )
        .optional()?
        .flatten();
    let mut notes = parse_notifications(current);
    if let Some(response) = response
        && let Some(list) = notes.as_array_mut()
    {
        list.push(serde_json::json!({
            "type": "error",
            "payload": response,
            "date": now.to_string(),
        }));
    }
    tx.execute(
        "UPDATE invoice_sdi_transmissions SET status = 'failed', updated_at = ?1,
           error_message = ?2, notifications = ?3 WHERE id = ?4",
        params![now, message, notes.to_string(), id],
    )?;
    Ok(())
}

/// `apply_notification` of the old model. Returns the new status.
pub fn sdi_apply_notification(
    tx: &Tx,
    id: i64,
    notif_type: &str,
    detail: Option<&str>,
    date: Option<&str>,
) -> Result<String> {
    let ntype = notif_type.trim().to_uppercase();
    let now = tx.now();
    let tx_row = sdi_get(tx, id)?.ok_or_else(|| Error::not_found("SDI transmission not found"))?;
    let mut notes = tx_row.notifications.clone();
    if let Some(list) = notes.as_array_mut() {
        list.push(serde_json::json!({
            "type": ntype,
            "detail": detail,
            "date": date.unwrap_or(&now.to_string()),
        }));
    }
    let mut status = tx_row.status.clone();
    let mut error_message = tx_row.error_message.clone();
    if ntype == "NE" {
        let detail_s = detail.unwrap_or("").to_lowercase();
        if ["rifiut", "refus", "ec02", "reject"]
            .iter()
            .any(|x| detail_s.contains(x))
        {
            status = "refused".to_owned();
        } else {
            status = "accepted".to_owned();
        }
    } else if let Some(mapped) = sdi_notification_status(&ntype) {
        status = mapped.to_owned();
        if ntype == "NS"
            && let Some(detail) = detail.filter(|d| !d.is_empty())
        {
            error_message = Some(detail.chars().take(2000).collect());
        }
    }
    tx.execute(
        "UPDATE invoice_sdi_transmissions SET status = ?1, error_message = ?2,
           notifications = ?3, updated_at = ?4 WHERE id = ?5",
        params![status, error_message, notes.to_string(), now, id],
    )?;
    Ok(status)
}

pub fn sdi_pending_ids(tx: &Reader, max_age_days: i64) -> Result<Vec<i64>> {
    let cutoff = tx.now().add_seconds(-max_age_days * 86400);
    let mut q = tx.prepare(
        "SELECT id FROM invoice_sdi_transmissions
         WHERE status NOT IN ('delivered', 'not_delivered', 'rejected', 'accepted', 'refused', 'expired', 'failed')
           AND created_at >= ?1 AND message_id IS NOT NULL
         ORDER BY created_at ASC LIMIT 100",
    )?;
    let rows = q.query_map([cutoff], |x| x.get(0))?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct InboundDocument {
    pub id: i64,
    pub external_id: String,
    pub provider: String,
    pub direction: String,
    pub partner_peppol_id: Option<String>,
    pub owner_peppol_id: Option<String>,
    pub document_type: Option<String>,
    pub document_number: Option<String>,
    pub issue_date: Option<Date>,
    pub currency: Option<String>,
    pub total_amount: Option<Dec4>,
    pub ubl_sha256: Option<String>,
    pub processed_status: Option<String>,
    pub status: String,
    pub error_message: Option<String>,
    pub matched_client_id: Option<i64>,
    pub matched_client_name: Option<String>,
    pub created_at: Instant,
    pub updated_at: Instant,
    pub acknowledged_at: Option<Instant>,
    pub has_ubl: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ubl_xml: Option<String>,
}

const INBOUND_SELECT: &str = "d.id, d.external_id, d.provider, d.direction, d.partner_peppol_id,
    d.owner_peppol_id, d.document_type, d.document_number, d.issue_date, d.currency, d.total_amount,
    d.ubl_sha256, d.processed_status, d.status, d.error_message, d.matched_client_id,
    c.name, d.created_at, d.updated_at, d.acknowledged_at,
    CASE WHEN d.ubl_xml IS NOT NULL AND d.ubl_xml <> '' THEN 1 ELSE 0 END";

fn read_inbound(x: &Row, with_xml: bool) -> twb_core::rusqlite::Result<InboundDocument> {
    let has_ubl: bool = x.get(20)?;
    let ubl_xml = if with_xml && has_ubl {
        x.get::<_, Option<String>>(21)?
    } else {
        None
    };
    Ok(InboundDocument {
        id: x.get(0)?,
        external_id: x.get(1)?,
        provider: x.get(2)?,
        direction: x.get(3)?,
        partner_peppol_id: x.get(4)?,
        owner_peppol_id: x.get(5)?,
        document_type: x.get(6)?,
        document_number: x.get(7)?,
        issue_date: x.get(8)?,
        currency: x.get(9)?,
        total_amount: x.get(10)?,
        ubl_sha256: x.get(11)?,
        processed_status: x.get(12)?,
        status: x.get(13)?,
        error_message: x.get(14)?,
        matched_client_id: x.get(15)?,
        matched_client_name: x.get(16)?,
        created_at: x.get(17)?,
        updated_at: x.get(18)?,
        acknowledged_at: x.get(19)?,
        has_ubl,
        ubl_xml,
    })
}

pub fn inbound_list(
    r: &Reader,
    status: Option<&str>,
    page: u32,
    per_page: u32,
) -> Result<(Vec<InboundDocument>, i64)> {
    let status = status.map(str::trim).filter(|s| !s.is_empty());
    let mut where_sql = String::from("1=1");
    if let Some(status) = status
        && ["new", "acknowledged", "error"].contains(&status)
    {
        where_sql.push_str(" AND d.status = ?1");
    }
    let total: i64 = if status.is_some_and(|s| ["new", "acknowledged", "error"].contains(&s)) {
        r.query_row(
            &format!("SELECT count(*) FROM peppol_inbound_documents d WHERE {where_sql}"),
            [status.unwrap()],
            |x| x.get(0),
        )?
    } else {
        r.query_row("SELECT count(*) FROM peppol_inbound_documents", [], |x| {
            x.get(0)
        })?
    };
    let offset = i64::from(page.saturating_sub(1)) * i64::from(per_page);
    let sql = format!(
        "SELECT {INBOUND_SELECT} FROM peppol_inbound_documents d
         LEFT JOIN clients c ON c.id = d.matched_client_id
         WHERE {where_sql} ORDER BY d.created_at DESC, d.id DESC LIMIT ? OFFSET ?"
    );
    let mut q = r.prepare(&sql)?;
    let rows: Vec<InboundDocument> =
        if status.is_some_and(|s| ["new", "acknowledged", "error"].contains(&s)) {
            let s = status.unwrap();
            let mapped = q.query_map(params![s, per_page, offset], |x| read_inbound(x, false))?;
            mapped.collect::<twb_core::rusqlite::Result<_>>()?
        } else {
            let mapped = q.query_map(params![per_page, offset], |x| read_inbound(x, false))?;
            mapped.collect::<twb_core::rusqlite::Result<_>>()?
        };
    Ok((rows, total))
}

pub fn inbound_get(r: &Reader, id: i64, with_xml: bool) -> Result<Option<InboundDocument>> {
    Ok(r.query_row(
        &format!(
            "SELECT {INBOUND_SELECT}, d.ubl_xml FROM peppol_inbound_documents d
             LEFT JOIN clients c ON c.id = d.matched_client_id WHERE d.id = ?1"
        ),
        [id],
        |x| read_inbound(x, with_xml),
    )
    .optional()?)
}

/// The row after an upsert, with its match.
pub struct UpsertResult {
    pub id: i64,
    pub created: bool,
    pub status: String,
}

/// Create or update a local inbound row. Returns `(row_id, created)`.
pub fn upsert_document(tx: &Tx, payload: &Value, provider: &str) -> Result<UpsertResult> {
    let Some(obj) = payload.as_object() else {
        return Err(Error::invalid("Inbound document missing id"));
    };
    let external_id = obj
        .get("id")
        .map(|v| match v {
            Value::String(s) => s.trim().to_owned(),
            Value::Null => String::new(),
            other => other.to_string(),
        })
        .unwrap_or_default();
    if external_id.is_empty() {
        return Err(Error::invalid("Inbound document missing id"));
    }
    let ubl_xml = match obj.get("ubl") {
        Some(Value::String(s)) if !s.is_empty() => Some(s.clone()),
        Some(Value::Null) | None => None,
        Some(other) => {
            let text = other.to_string();
            if text.is_empty() { None } else { Some(text) }
        }
    };
    let summary = crate::inbound::parse_ubl_summary(ubl_xml.as_deref().unwrap_or(""));
    let mut doc_type = summary.document_type.clone();
    if let Some(kind) = obj.get("type").and_then(Value::as_str) {
        let mapped = kind.trim().to_lowercase();
        if !mapped.is_empty() {
            doc_type = Some(match mapped.as_str() {
                "credit_note" | "creditnote" => "credit_note".to_owned(),
                "invoice" => "invoice".to_owned(),
                other => other.to_owned(),
            });
        }
    }
    let partner_raw = obj
        .get("partnerPeppolId")
        .and_then(Value::as_str)
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .or_else(|| summary.supplier_peppol_id.clone());
    let owner = obj
        .get("ownerPeppolId")
        .and_then(Value::as_str)
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty());
    let matched = crate::data::find_client_by_peppol(tx, partner_raw.as_deref())?;
    let matched_id = matched.map(|c| c.id);
    let existing: Option<(i64, Option<String>)> = tx
        .query_row(
            "SELECT id, processed_status FROM peppol_inbound_documents WHERE external_id = ?1",
            [&external_id],
            |x| Ok((x.get(0)?, x.get(1)?)),
        )
        .optional()?;
    let processed_payload = obj
        .get("processedStatus")
        .and_then(Value::as_str)
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty());
    let existing_processed = existing.as_ref().and_then(|(_, p)| p.clone());
    let processed_status = processed_payload.or(existing_processed);
    let mut raw = serde_json::Map::new();
    for key in [
        "id",
        "direction",
        "type",
        "ownerPeppolId",
        "partnerPeppolId",
        "createdOn",
        "scheduledOn",
        "processedOn",
        "processedStatus",
    ] {
        if let Some(v) = obj.get(key) {
            raw.insert(key.to_owned(), v.clone());
        }
    }
    let now = tx.now();
    let sha = ubl_xml.as_deref().map(crate::util::sha256_hex);
    let provider = if provider.trim().is_empty() {
        "letspeppol"
    } else {
        provider.trim()
    };
    if let Some((id, _)) = existing {
        tx.execute(
            "UPDATE peppol_inbound_documents SET provider = ?1, direction = 'inbound',
               partner_peppol_id = ?2, owner_peppol_id = ?3, document_type = ?4, document_number = ?5,
               issue_date = ?6, currency = ?7, total_amount = ?8,
               ubl_xml = coalesce(?9, ubl_xml), ubl_sha256 = coalesce(?10, ubl_sha256),
               processed_status = ?11, raw_payload = ?12,
               matched_client_id = coalesce(?13, matched_client_id), updated_at = ?14
             WHERE id = ?15",
            params![
                provider,
                partner_raw,
                owner,
                doc_type,
                summary.document_number,
                summary.issue_date.map(|d| d.to_string()),
                summary.currency,
                summary.total_amount.as_deref().and_then(|s| Dec4::parse(s).ok()).map(|v| v.raw()),
                ubl_xml,
                sha,
                processed_status,
                Value::Object(raw).to_string(),
                matched_id,
                now,
                id
            ],
        )?;
        let status: String = tx.query_row(
            "SELECT status FROM peppol_inbound_documents WHERE id = ?1",
            [id],
            |x| x.get(0),
        )?;
        Ok(UpsertResult {
            id,
            created: false,
            status,
        })
    } else {
        tx.execute(
            "INSERT INTO peppol_inbound_documents
               (external_id, provider, direction, partner_peppol_id, owner_peppol_id, document_type,
                document_number, issue_date, currency, total_amount, ubl_xml, ubl_sha256,
                processed_status, raw_payload, status, matched_client_id, created_at, updated_at)
             VALUES (?1, ?2, 'inbound', ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, 'new', ?14, ?15, ?15)",
            params![
                external_id,
                provider,
                partner_raw,
                owner,
                doc_type,
                summary.document_number,
                summary.issue_date.map(|d| d.to_string()),
                summary.currency,
                summary.total_amount.as_deref().and_then(|s| Dec4::parse(s).ok()).map(|v| v.raw()),
                ubl_xml,
                sha,
                processed_status,
                Value::Object(raw).to_string(),
                matched_id,
                now
            ],
        )?;
        let id = tx.last_insert_rowid();
        Ok(UpsertResult {
            id,
            created: true,
            status: "new".to_owned(),
        })
    }
}

/// `mark_acknowledged` of the old model.
pub fn inbound_mark_acknowledged(tx: &Tx, id: i64) -> Result<()> {
    let now = tx.now();
    tx.execute(
        "UPDATE peppol_inbound_documents SET status = 'acknowledged', acknowledged_at = ?1,
           error_message = NULL, updated_at = ?1 WHERE id = ?2",
        params![now, id],
    )?;
    Ok(())
}

/// `mark_error` of the old model.
pub fn inbound_mark_error(tx: &Tx, id: i64, message: &str) -> Result<()> {
    let message = if message.is_empty() {
        "Unknown error"
    } else {
        message
    };
    tx.execute(
        "UPDATE peppol_inbound_documents SET status = 'error', error_message = ?1, updated_at = ?2 WHERE id = ?3",
        params![message, tx.now(), id],
    )?;
    Ok(())
}

/// Reset an inbound row in error back to new (as the poll does).
pub fn inbound_reset_error(tx: &Tx, id: i64) -> Result<()> {
    tx.execute(
        "UPDATE peppol_inbound_documents SET status = 'new', error_message = NULL, updated_at = ?1
         WHERE id = ?2 AND status = 'error'",
        params![tx.now(), id],
    )?;
    Ok(())
}

pub fn inbound_ubl(r: &Reader, id: i64) -> Result<Option<(Option<String>, Option<String>)>> {
    Ok(r.query_row(
        "SELECT document_number, ubl_xml FROM peppol_inbound_documents WHERE id = ?1",
        [id],
        |x| Ok((x.get(0)?, x.get(1)?)),
    )
    .optional()?)
}

pub fn peppol_by_message(r: &Reader, message_id: &str) -> Result<Option<PeppolTransmission>> {
    Ok(r.query_row(
        &format!(
            "SELECT {PEPPOL_COLS} FROM invoice_peppol_transmissions WHERE message_id = ?1 ORDER BY id DESC LIMIT 1"
        ),
        [message_id],
        read_peppol,
    )
    .optional()?)
}
