//! The daily job `generate_recurring_invoices`: makes the bills of the templates whose date has
//! come (old `app/utils/scheduled_tasks.py::generate_recurring_invoices`).

use twb_core::{App, Change, Error, Mail, Result, Tx};

use crate::rules;
use crate::store;

/// What one template did in its transaction.
struct Made {
    invoice_id: i64,
    /// Sent at once when the template asks for it and has an address.
    auto_send_to: Option<String>,
    creator_id: i64,
}

fn process_one(tx: &Tx, id: i64) -> Result<Option<Made>> {
    let Some(ri) = store::maybe_get(tx, id)? else {
        return Ok(None);
    };
    if !ri.is_active {
        return Ok(None);
    }
    let today = tx.today()?;
    if ri.end_date.is_some_and(|end| today > end) {
        store::deactivate_internal(tx, id)?;
        return Ok(None);
    }
    if !rules::should_generate_today(ri.is_active, ri.end_date, ri.next_run_date, today) {
        return Ok(None);
    }
    let creator = store::creator(tx, ri.created_by)?;
    let Some(invoice) = store::generate(tx, &creator, id, false)? else {
        return Ok(None);
    };
    let auto_send_to = if ri.auto_send {
        invoice
            .client_email
            .clone()
            .map(|email| email.trim().to_owned())
            .filter(|email| !email.is_empty())
    } else {
        None
    };
    Ok(Some(Made {
        invoice_id: invoice.id,
        auto_send_to,
        creator_id: ri.created_by,
    }))
}

/// `send_invoice_email` of the job: the bill is numbered and its PDF is made first; the status
/// `sent`, the mail, its history row and the kept file are written in one transaction. If the
/// PDF cannot be made the bill stays `issued`, so the office sees it and it is never `sent`
/// without its mail.
async fn auto_send(app: &App, invoice_id: i64, to: &str, creator_id: i64) -> Result<()> {
    let actor = twb_core::Actor::user(creator_id);
    let (number, client, total, currency, due) = {
        let app = app.clone();
        app.write_as(actor.clone(), move |tx| {
            let inv = twb_bills::store::get(tx, invoice_id)?;
            // The bill leaves draft and gets its final number before the PDF is made.
            let inv = if inv.status == "draft" {
                twb_bills::status::set(
                    tx,
                    invoice_id,
                    &twb_bills::status::StatusChange {
                        new_status: "issued".into(),
                        ..Default::default()
                    },
                )?
            } else {
                inv
            };
            let decimals = inv.decimals();
            Ok((
                inv.display_number().to_owned(),
                inv.client_name.clone(),
                inv.total_amount.format(decimals)?,
                inv.currency_code.clone(),
                inv.due_date.to_string(),
            ))
        })
        .await?
    };
    let rendered = twb_bills::pdf::render(app, invoice_id, true).await?;
    let company: String = app.read(|r| r.setting("company_name")).await?;
    let subject = format!("Invoice {number} from {company}")
        .trim_end_matches(" from ")
        .to_owned();
    let text = format!(
        "Dear {client},\n\nPlease find attached invoice {number}.\nTotal: {currency} {total}\nDue date: {due}\n"
    );
    let bytes = rendered.bytes.clone();
    let filename = format!("{}.pdf", rendered.number);
    let to = to.to_owned();
    let number_log = number.clone();
    app.write_as(actor, move |tx| {
        let inv = twb_bills::store::get(tx, invoice_id)?;
        let inv = if matches!(inv.status.as_str(), "draft" | "issued") {
            twb_bills::status::set(
                tx,
                invoice_id,
                &twb_bills::status::StatusChange {
                    new_status: "sent".into(),
                    ..Default::default()
                },
            )?
        } else {
            inv
        };
        tx.mail(&Mail {
            to: vec![to.clone()],
            subject: subject.clone(),
            text,
            html: None,
            attachments: vec![twb_core::mail::Attachment {
                filename,
                mime: "application/pdf".into(),
                bytes: bytes.clone(),
            }],
            ..Default::default()
        })?;
        let now = tx.now();
        twb_bills::import::record_mail(
            tx,
            &twb_bills::import::MailRecord {
                invoice_id,
                recipient_email: to.clone(),
                subject: subject.clone(),
                sent_at: Some(now),
                sent_by: creator_id,
                status: Some("sent".to_owned()),
            },
        )?;
        twb_bills::sent::keep_file(tx, &inv, &bytes)?;
        tx.log(
            Change::updated("invoice", invoice_id, &inv.invoice_number)
                .describe(format!("E-mailed invoice {number_log}")),
        )?;
        Ok(())
    })
    .await
}

/// The clock job: every active template whose date has come makes one bill.
/// Safe to run twice: the template moves to its next date in the same transaction.
pub async fn generate_due(app: App) -> Result<()> {
    let today = app.read(|r| r.today()).await?;
    let ids = app.read(move |r| store::due_ids(r, today)).await?;
    let mut failures: Vec<String> = Vec::new();
    for id in ids {
        if app.stopping() {
            break;
        }
        let outcome = app.write(move |tx| process_one(tx, id)).await;
        let made = match outcome {
            Ok(made) => made,
            Err(error) => {
                tracing::warn!("recurring invoice {id}: {error}");
                failures.push(format!("template {id}: {}", error.message));
                continue;
            }
        };
        let Some(made) = made else { continue };
        if let Some(to) = made.auto_send_to
            && let Err(error) = auto_send(&app, made.invoice_id, &to, made.creator_id).await
        {
            tracing::warn!(
                "recurring invoice {id}: bill {} was made but not sent: {error}",
                made.invoice_id
            );
            failures.push(format!(
                "template {id}: bill {} was made but not sent: {}",
                made.invoice_id, error.message
            ));
        }
    }
    if failures.is_empty() {
        Ok(())
    } else {
        Err(Error::internal(format!(
            "{} recurring invoice task(s) failed: {}",
            failures.len(),
            failures.join("; ")
        )))
    }
}
