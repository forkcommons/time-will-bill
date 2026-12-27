//! What the portal does after other areas commit: the in-app client notifications and the survey
//! after a paid bill or a closed project (old `ClientNotificationService`, `ClientSurveyService`).
//! `payments` and `budgets` emit their events; this area owns `client_notifications`.

use serde_json::{Value, json};
use twb_core::rusqlite::OptionalExtension;
use twb_core::{App, Dec4, Event, Result};

use crate::store::{self, NewNotification};

fn id_of(event: &Event, key: &str) -> Option<i64> {
    event
        .payload
        .get(key)
        .or_else(|| event.payload.get("id"))
        .and_then(Value::as_i64)
}

fn amount_of(value: &Value) -> Option<Dec4> {
    serde_json::from_value::<Dec4>(value.clone()).ok()
}

fn money(amount: Dec4, currency: &str) -> String {
    let decimals = twb_core::currency_decimals(currency);
    amount
        .format(decimals)
        .unwrap_or_else(|_| amount.to_string())
}

/// `notify_quote_available`: a visible quote that the client has not heard of yet.
pub async fn quote_available(app: App, event: Event) -> Result<()> {
    let Some(quote_id) = id_of(&event, "id") else {
        return Ok(());
    };
    app.write(move |tx| {
        let row: Option<(i64, String, Dec4, String)> = tx
            .query_row(
                "SELECT client_id, quote_number, total_amount, coalesce(nullif(currency_code, ''), 'EUR')
                 FROM quotes WHERE id = ?1",
                [quote_id],
                |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?, x.get(3)?)),
            )
            .optional()?;
        let Some((client_id, number, total, currency)) = row else {
            return Ok(());
        };
        let link = format!("/client-portal/quotes/{quote_id}");
        if store::already_notified(
            tx,
            client_id,
            "quote_available",
            "quote_id",
            quote_id,
            Some(&link),
        )? {
            return Ok(());
        }
        store::notify(
            tx,
            NewNotification {
                client_id,
                kind: "quote_available".to_owned(),
                title: format!("New Quote: {number}"),
                message: format!(
                    "A new quote has been created for {} {currency}.",
                    money(total, &currency)
                ),
                link_url: Some(link),
                link_text: Some("View Quote".to_owned()),
                metadata: json!({"quote_id": quote_id}),
                // The quotes area sends the "New Quote" mail to the contacts itself.
                send_email: false,
            },
        )?;
        Ok(())
    })
    .await
}

/// `notify_invoice_created`: on an invoice that is no longer a draft.
pub async fn invoice_created(app: App, event: Event) -> Result<()> {
    let Some(invoice_id) = id_of(&event, "invoice_id") else {
        return Ok(());
    };
    app.write(move |tx| {
        let inv = twb_bills::store::find(tx, invoice_id)?;
        let Some(inv) = inv else {
            return Ok(());
        };
        if inv.is_draft() {
            // The client hears of it when it is issued (`invoice.sent` or `invoice.created` later).
            return Ok(());
        }
        let link = format!("/client-portal/invoices/{invoice_id}");
        if store::already_notified(
            tx,
            inv.client_id,
            "invoice_created",
            "invoice_id",
            invoice_id,
            Some(&link),
        )? {
            return Ok(());
        }
        let number = inv.display_number().to_owned();
        store::notify(
            tx,
            NewNotification {
                client_id: inv.client_id,
                kind: "invoice_created".to_owned(),
                title: format!("New Invoice: {number}"),
                message: format!(
                    "A new invoice has been created for {} {}.",
                    money(inv.total_amount, &inv.currency_code),
                    inv.currency_code
                ),
                link_url: Some(link),
                link_text: Some("View Invoice".to_owned()),
                metadata: json!({"invoice_id": invoice_id}),
                send_email: true,
            },
        )?;
        Ok(())
    })
    .await
}

/// `notify_invoice_paid`: a completed payment on a bill.
pub async fn payment_created(app: App, event: Event) -> Result<()> {
    let Some(payment_id) = event
        .payload
        .get("payment_id")
        .or_else(|| event.payload.get("id"))
        .and_then(Value::as_i64)
    else {
        return Ok(());
    };
    let status = event
        .payload
        .get("status")
        .and_then(Value::as_str)
        .unwrap_or("completed")
        .to_owned();
    if status != "completed" {
        return Ok(());
    }
    let Some(invoice_id) = id_of(&event, "invoice_id") else {
        return Ok(());
    };
    let amount = event.payload.get("amount").and_then(amount_of);
    app.write(move |tx| {
        let Some(inv) = twb_bills::store::find(tx, invoice_id)? else {
            return Ok(());
        };
        let amount = match amount {
            Some(value) => value,
            None => {
                let stored: Option<Dec4> = tx
                    .query_row(
                        "SELECT amount FROM payments WHERE id = ?1",
                        [payment_id],
                        |x| x.get(0),
                    )
                    .optional()?;
                match stored {
                    Some(value) => value,
                    None => return Ok(()),
                }
            }
        };
        let link = format!("/client-portal/invoices/{invoice_id}");
        if store::already_notified(
            tx,
            inv.client_id,
            "invoice_paid",
            "payment_id",
            payment_id,
            None,
        )? {
            return Ok(());
        }
        let number = inv.display_number().to_owned();
        store::notify(
            tx,
            NewNotification {
                client_id: inv.client_id,
                kind: "invoice_paid".to_owned(),
                title: format!("Invoice Paid: {number}"),
                message: format!(
                    "Payment of {} {} has been received for invoice {number}.",
                    money(amount, &inv.currency_code),
                    inv.currency_code
                ),
                link_url: Some(link),
                link_text: Some("View Invoice".to_owned()),
                metadata: json!({"invoice_id": invoice_id, "amount": amount, "payment_id": payment_id}),
                send_email: true,
            },
        )?;
        Ok(())
    })
    .await
}

/// `notify_invoice_overdue`.
pub async fn invoice_overdue(app: App, event: Event) -> Result<()> {
    let Some(invoice_id) = id_of(&event, "invoice_id") else {
        return Ok(());
    };
    app.write(move |tx| {
        let Some(inv) = twb_bills::store::find(tx, invoice_id)? else {
            return Ok(());
        };
        let today = tx.today()?;
        let days = if today > inv.due_date {
            today.days_since(inv.due_date)
        } else {
            0
        };
        let link = format!("/client-portal/invoices/{invoice_id}");
        if store::already_notified(
            tx,
            inv.client_id,
            "invoice_overdue",
            "invoice_id",
            invoice_id,
            None,
        )? {
            return Ok(());
        }
        let number = inv.display_number().to_owned();
        let open = twb_bills::math::owed(
            inv.status(),
            twb_bills::calc::open_amount(tx, &inv)?,
            inv.amount_paid,
        );
        store::notify(
            tx,
            NewNotification {
                client_id: inv.client_id,
                kind: "invoice_overdue".to_owned(),
                title: format!("Overdue Invoice: {number}"),
                message: format!(
                    "Invoice {number} is {days} days overdue. Amount: {} {}.",
                    money(open, &inv.currency_code),
                    inv.currency_code
                ),
                link_url: Some(link),
                link_text: Some("View Invoice".to_owned()),
                metadata: json!({"invoice_id": invoice_id, "days_overdue": days}),
                send_email: true,
            },
        )?;
        Ok(())
    })
    .await
}

/// `notify_budget_alert`: a budget threshold reached on a project of a client.
pub async fn budget_alert_created(app: App, event: Event) -> Result<()> {
    let Some(alert_id) = id_of(&event, "id") else {
        return Ok(());
    };
    let project_id = event.payload.get("project_id").and_then(Value::as_i64);
    app.write(move |tx| {
        let row: Option<(i64, Dec4)> = tx
            .query_row(
                "SELECT project_id, budget_consumed_percent FROM budget_alerts WHERE id = ?1",
                [alert_id],
                |x| Ok((x.get(0)?, x.get(1)?)),
            )
            .optional()?;
        let (project_id, percent) = match row {
            Some((id, percent)) => (id, percent),
            None => match project_id {
                Some(id) => (id, Dec4::ZERO),
                None => return Ok(()),
            },
        };
        let project: Option<(String, i64)> = tx
            .query_row(
                "SELECT name, client_id FROM projects WHERE id = ?1",
                [project_id],
                |x| Ok((x.get(0)?, x.get(1)?)),
            )
            .optional()?;
        let Some((project_name, client_id)) = project else {
            return Ok(());
        };
        if store::already_notified(
            tx,
            client_id,
            "budget_alert",
            "alert_id",
            alert_id,
            None,
        )? {
            return Ok(());
        }
        let percent_text = percent.format(0).unwrap_or_else(|_| percent.to_string());
        store::notify(
            tx,
            NewNotification {
                client_id,
                kind: "budget_alert".to_owned(),
                title: format!("Budget Alert: {project_name}"),
                message: format!("Project {project_name} has reached {percent_text}% of its budget."),
                link_url: Some("/client-portal/projects".to_owned()),
                link_text: Some("View Project".to_owned()),
                metadata: json!({"project_id": project_id, "budget_percentage": percent, "alert_id": alert_id}),
                send_email: true,
            },
        )?;
        Ok(())
    })
    .await
}

/// `ClientSurveyService.on_invoice_paid`: the survey after a paid bill.
pub async fn invoice_paid(app: App, event: Event) -> Result<()> {
    let Some(invoice_id) = id_of(&event, "invoice_id") else {
        return Ok(());
    };
    app.write(move |tx| {
        let Some(inv) = twb_bills::store::find(tx, invoice_id)? else {
            return Ok(());
        };
        if !matches!(inv.payment_status.as_str(), "fully_paid" | "overpaid") {
            return Ok(());
        }
        store::create_survey(
            tx,
            inv.client_id,
            "invoice_paid",
            inv.project_id,
            Some(invoice_id),
            None,
        )?;
        Ok(())
    })
    .await
}

/// `ClientSurveyService.on_project_closed`: the survey after a project is archived or inactive.
pub async fn project_closed(app: App, event: Event) -> Result<()> {
    let Some(project_id) = event
        .payload
        .get("project_id")
        .or_else(|| event.payload.get("id"))
        .and_then(Value::as_i64)
    else {
        return Ok(());
    };
    let archived_event = event.name == "project.archived";
    app.write(move |tx| {
        let row: Option<(i64, String)> = tx
            .query_row(
                "SELECT client_id, status FROM projects WHERE id = ?1",
                [project_id],
                |x| Ok((x.get(0)?, x.get(1)?)),
            )
            .optional()?;
        let Some((client_id, status)) = row else {
            return Ok(());
        };
        if status != "archived" && status != "inactive" && !archived_event {
            return Ok(());
        }
        store::create_survey(tx, client_id, "project_close", Some(project_id), None, None)?;
        Ok(())
    })
    .await
}
