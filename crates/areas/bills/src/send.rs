//! E-mailing a bill, and the private link on which a client reads it without an account.

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use twb_core::mail::Attachment;
use twb_core::rusqlite::{OptionalExtension, params};
use twb_core::{Change, Ctx, Error, Instant, Mail, Reader, Result, Tx};

use crate::math::Status;
use crate::status::{self, StatusChange};
use crate::store::{self, Invoice};

#[derive(Debug, Clone, Default, Deserialize, TS)]
#[serde(default)]
pub struct SendRequest {
    /// Empty: the client's address on the bill.
    #[serde(alias = "recipient")]
    pub recipient_email: Option<String>,
    pub subject: Option<String>,
    #[serde(alias = "message")]
    pub custom_message: Option<String>,
    /// A saved mail text from the settings (its HTML is the body of the mail).
    pub email_template_id: Option<i64>,
    pub expected_number: Option<String>,
    pub confirm_duplicate_printed_number: Option<String>,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct SentMail {
    pub id: i64,
    pub recipient_email: String,
    pub subject: String,
    pub sent_at: Instant,
    pub status: String,
    pub opened_count: i64,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct SendResult {
    pub invoice_email_id: i64,
    pub not_attached: Vec<String>,
}

pub fn history(r: &Reader, invoice: i64) -> Result<Vec<SentMail>> {
    let mut q = r.prepare(
        "SELECT id, recipient_email, subject, sent_at, coalesce(status, 'sent'), coalesce(opened_count, 0)
         FROM invoice_emails WHERE invoice_id = ?1 ORDER BY id DESC",
    )?;
    let rows = q.query_map([invoice], |x| {
        Ok(SentMail {
            id: x.get(0)?,
            recipient_email: x.get(1)?,
            subject: x.get(2)?,
            sent_at: x.get(3)?,
            status: x.get(4)?,
            opened_count: x.get(5)?,
        })
    })?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

/// One e-mail of the history, for sending it again.
pub fn mail_of(r: &Reader, invoice: i64, mail: i64) -> Result<(String, String)> {
    r.query_row(
        "SELECT recipient_email, subject FROM invoice_emails WHERE id = ?1 AND invoice_id = ?2",
        [mail, invoice],
        |x| Ok((x.get(0)?, x.get(1)?)),
    )
    .optional()?
    .ok_or_else(|| Error::not_found("E-mail not found."))
}

/// The bill may go out by e-mail.
fn may_send(r: &Reader, inv: &Invoice) -> Result<()> {
    if matches!(inv.status(), Status::Cancelled | Status::WrittenOff) {
        return Err(Error::conflict(
            "A cancelled or written off invoice cannot be sent.",
        ));
    }
    status::check_approved(r, inv.id)
}

/// The addresses saved for this client: its own and its contacts', small letters.
fn saved_client_address(tx: &Tx, client_id: i64, address: &str) -> Result<bool> {
    let wanted = address.trim().to_lowercase();
    if wanted.is_empty() {
        return Ok(false);
    }
    let own: Option<String> = tx
        .query_row(
            "SELECT email FROM clients WHERE id = ?1",
            [client_id],
            |x| x.get(0),
        )
        .optional()?
        .flatten();
    if own.is_some_and(|email| email.trim().to_lowercase() == wanted) {
        return Ok(true);
    }
    let found: i64 = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM contacts WHERE client_id = ?1 AND email IS NOT NULL
                       AND twb_lower(trim(email)) = ?2)",
        params![client_id, wanted],
        |x| x.get(0),
    )?;
    Ok(found != 0)
}

/// The private link a bill mail carries: the active one, made when there is none.
fn link_for_mail(tx: &Tx, inv: &Invoice) -> Result<Option<Link>> {
    if matches!(inv.status(), Status::Cancelled | Status::WrittenOff) {
        return Ok(None);
    }
    if let Some(link) = active_link(tx, inv.id)? {
        return Ok(Some(link));
    }
    let token = twb_core::auth::random_token();
    let now = tx.now();
    tx.execute(
        "INSERT INTO invoice_links (invoice_id, token_hash, token_sealed, active, created_by, created_at)
         VALUES (?1, ?2, ?3, 1, ?4, ?5)",
        params![
            inv.id,
            twb_core::auth::token_hash(tx, &token),
            tx.seal(&token)?,
            tx.actor().user_id,
            now
        ],
    )?;
    Ok(Some(link_of(token, now)))
}

fn link_url(tx: &Tx, link: &Link) -> Result<String> {
    let base: String = tx.setting("app_base_url").unwrap_or_default();
    let base = base.trim().trim_end_matches('/');
    if base.is_empty() {
        Ok(link.path.clone())
    } else {
        Ok(format!("{base}{}", link.path))
    }
}

/// Sends the bill with its PDF. A draft that needs a number of its own is issued first, so the
/// e-mail and the PDF carry it; if sending then fails it stays issued with that number.
pub async fn send(c: &Ctx, id: i64, request: SendRequest) -> Result<SendResult> {
    let see_prices = c.user()?.see_prices();
    let first = request.clone();
    let (to, subject, inv) = c
        .write(move |tx| {
            let inv = store::get(tx, id)?;
            may_send(tx, &inv)?;
            let to = first
                .recipient_email
                .as_deref()
                .map(str::trim)
                .filter(|t| !t.is_empty())
                .map(str::to_owned)
                .or_else(|| inv.client_email.clone())
                .filter(|t| !t.trim().is_empty())
                .ok_or_else(|| {
                    Error::field("recipient_email", "Recipient email address is required")
                })?;
            if !see_prices && !saved_client_address(tx, inv.client_id, &to)? {
                return Err(Error::new(
                    twb_core::axum::http::StatusCode::FORBIDDEN,
                    "forbidden",
                    "You may not see prices, so a bill can only be emailed to an address saved for this client.",
                ));
            }
            let number = crate::create::number_of(&inv);
            let inv = if twb_entities::numbering::number_before_sending(tx, &number)? {
                status::set(
                    tx,
                    id,
                    &StatusChange {
                        new_status: "issued".into(),
                        expected_number: first.expected_number.clone(),
                        confirm_duplicate_printed_number: first
                            .confirm_duplicate_printed_number
                            .clone(),
                        ..Default::default()
                    },
                )?
            } else {
                inv
            };
            let company: String = tx.setting("company_name")?;
            let subject = first
                .subject
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .unwrap_or_else(|| {
                    format!("Invoice {} from {company}", inv.display_number())
                        .trim_end_matches(" from ")
                        .to_owned()
                });
            Ok((to, subject, inv))
        })
        .await?;
    let rendered = crate::pdf::render(&c.app, id, true).await?;
    let message = request
        .custom_message
        .clone()
        .map(|m| m.trim().to_owned())
        .filter(|m| !m.is_empty());
    let template_id = request.email_template_id;
    let not_attached = rendered.not_attached.clone();
    let mail_id = c
        .write(move |tx| {
            let now_inv = store::get(tx, id)?;
            may_send(tx, &now_inv)?;
            if now_inv.updated_at != inv.updated_at {
                return Err(Error::conflict(
                    "The invoice changed while the e-mail was made. Send it again.",
                ));
            }
            let mut text = format!(
                "Dear {},\n\nPlease find attached invoice {}.\nTotal: {} {}\nDue date: {}\n",
                inv.client_name,
                inv.display_number(),
                inv.currency_code,
                inv.total_amount.format(inv.decimals())?,
                inv.due_date
            );
            if let Some(message) = &message {
                text = format!("{text}\n{message}\n");
            }
            let mut html = None;
            if let Some(template_id) = template_id
                && let Ok(template) = twb_settings::store::template_get(tx, template_id)
                && let Some(template_html) = template
                    .html
                    .as_deref()
                    .map(str::trim)
                    .filter(|h| !h.is_empty())
            {
                let company: String = tx.setting("company_name")?;
                let total = inv.total_amount.format(inv.decimals())?;
                let rendered_html = twb_settings::rules::render_template(
                    template_html,
                    &[
                        ("invoice.display_number", inv.display_number()),
                        ("invoice.invoice_number", &inv.invoice_number),
                        ("invoice.issue_date", &inv.issue_date.to_string()),
                        ("invoice.due_date", &inv.due_date.to_string()),
                        ("invoice.total_amount", &total),
                        ("invoice.currency_code", &inv.currency_code),
                        ("invoice.client_name", &inv.client_name),
                        ("company_name", &company),
                        ("custom_message", message.as_deref().unwrap_or("")),
                    ],
                );
                html = Some(twb_settings::rules::with_css(
                    rendered_html,
                    template.css.as_deref(),
                ));
                text = format!(
                    "Invoice {} - Please see attached PDF for details.",
                    inv.display_number()
                );
            }
            if let Some(link) = link_for_mail(tx, &now_inv)? {
                let url = link_url(tx, &link)?;
                text = format!("{text}\nView and pay online: {url}\n");
                let escaped = url
                    .replace('&', "&amp;")
                    .replace('<', "&lt;")
                    .replace('>', "&gt;")
                    .replace('"', "&quot;");
                let block =
                    format!("<p><a href=\"{escaped}\">View and pay this invoice online</a></p>");
                html = Some(match html {
                    Some(existing) if existing.contains("</body>") => {
                        existing.replacen("</body>", &format!("{block}</body>"), 1)
                    }
                    Some(existing) => format!("{existing}{block}"),
                    None => format!("<!DOCTYPE html><html><body>{block}</body></html>"),
                });
            }
            tx.mail(&Mail {
                to: vec![to.clone()],
                subject: subject.clone(),
                text,
                html,
                attachments: vec![Attachment {
                    filename: format!("{}.pdf", rendered.number),
                    mime: "application/pdf".into(),
                    bytes: rendered.bytes.clone(),
                }],
                ..Default::default()
            })?;
            let now = tx.now();
            tx.execute(
                "INSERT INTO invoice_emails (invoice_id, recipient_email, subject, sent_at, sent_by,
                   status, opened_count, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, 'sent', 0, ?4, ?4)",
                params![id, to, subject, now, tx.actor().user_id],
            )?;
            let mail_id = tx.last_insert_rowid();
            crate::sent::keep_file(tx, &now_inv, &rendered.bytes)?;
            tx.log(
                Change::updated("invoice", id, &now_inv.invoice_number)
                    .describe(format!("E-mailed invoice {}", now_inv.display_number())),
            )?;
            if matches!(now_inv.status(), Status::Draft | Status::Issued) {
                status::set(
                    tx,
                    id,
                    &StatusChange {
                        new_status: "sent".into(),
                        ..Default::default()
                    },
                )?;
            }
            Ok(mail_id)
        })
        .await?;
    Ok(SendResult {
        invoice_email_id: mail_id,
        not_attached,
    })
}

/// The private link of a bill.
#[derive(Debug, Clone, Serialize, TS)]
pub struct Link {
    /// The long random key; the page is `/b/<token>`.
    pub token: String,
    pub path: String,
    pub created_at: Instant,
}

fn link_of(token: String, created_at: Instant) -> Link {
    Link {
        path: format!("/public/bills/{token}"),
        token,
        created_at,
    }
}

pub fn active_link(r: &Reader, invoice: i64) -> Result<Option<Link>> {
    let row: Option<(String, Instant)> = r
        .query_row(
            "SELECT token_sealed, created_at FROM invoice_links WHERE invoice_id = ?1 AND active = 1
             ORDER BY id DESC LIMIT 1",
            [invoice],
            |x| Ok((x.get(0)?, x.get(1)?)),
        )
        .optional()?;
    match row {
        Some((sealed, at)) => Ok(Some(link_of(r.unseal(&sealed)?, at))),
        None => Ok(None),
    }
}

/// The active link of a bill, made now if there is none.
pub fn make_link(tx: &Tx, invoice: i64) -> Result<Link> {
    let inv = store::get(tx, invoice)?;
    if matches!(inv.status(), Status::Draft | Status::Cancelled) {
        return Err(Error::conflict(
            "Only an issued invoice can have a private link.",
        ));
    }
    status::check_approved(tx, invoice)?;
    if let Some(link) = active_link(tx, invoice)? {
        return Ok(link);
    }
    let token = twb_core::auth::random_token();
    let now = tx.now();
    tx.execute(
        "INSERT INTO invoice_links (invoice_id, token_hash, token_sealed, active, created_by, created_at)
         VALUES (?1, ?2, ?3, 1, ?4, ?5)",
        params![
            invoice,
            twb_core::auth::token_hash(tx, &token),
            tx.seal(&token)?,
            tx.actor().user_id,
            now
        ],
    )?;
    tx.log(
        Change::updated("invoice", invoice, &inv.invoice_number)
            .describe("Private link switched on"),
    )?;
    Ok(link_of(token, now))
}

/// Switches the link off; the old address stops working.
pub fn revoke_link(tx: &Tx, invoice: i64) -> Result<()> {
    let inv = store::get(tx, invoice)?;
    tx.execute(
        "UPDATE invoice_links SET active = 0 WHERE invoice_id = ?1",
        [invoice],
    )?;
    tx.log(
        Change::updated("invoice", invoice, &inv.invoice_number)
            .describe("Private link switched off"),
    )?;
    Ok(())
}

/// The bill an active link opens. A draft or cancelled bill opens nothing.
pub fn by_token(r: &Reader, token: &str) -> Result<Invoice> {
    let id: Option<i64> = r
        .query_row(
            "SELECT invoice_id FROM invoice_links WHERE token_hash = ?1 AND active = 1",
            [twb_core::auth::token_hash(r, token)],
            |x| x.get(0),
        )
        .optional()?;
    let not_found = || Error::not_found("This link does not work.");
    let inv = store::get(r, id.ok_or_else(not_found)?)?;
    if matches!(inv.status(), Status::Draft | Status::Cancelled)
        || status::approval_block(r, inv.id)?.is_some()
    {
        return Err(not_found());
    }
    Ok(inv)
}
