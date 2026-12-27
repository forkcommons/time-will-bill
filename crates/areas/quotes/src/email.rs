//! The e-mails of quotes, as app/utils/email.py and app/routes/client_portal.py.

use twb_core::rusqlite::OptionalExtension;
use twb_core::{Dec4, Mail, Reader, Result, Tx};

use crate::store::Quote;

/// A small HTML escape for texts from the database.
fn esc(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn money(value: Dec4, currency: &str) -> String {
    let decimals = twb_core::currency_decimals(currency);
    format!(
        "{} {}",
        value.format(decimals).unwrap_or_else(|_| value.to_string()),
        currency
    )
}

fn date_text(date: Option<twb_core::Date>) -> String {
    date.map(|d| d.to_string())
        .unwrap_or_else(|| "N/A".to_owned())
}

fn app_base(r: &Reader) -> String {
    r.setting::<String>("app_base_url")
        .unwrap_or_default()
        .trim_end_matches('/')
        .to_owned()
}

fn quote_url(r: &Reader, quote: &Quote) -> String {
    let base = app_base(r);
    if base.is_empty() {
        String::new()
    } else {
        format!("{base}/quotes/{}", quote.id)
    }
}

struct Person {
    id: i64,
    name: String,
    email: String,
}

fn user_person(r: &Reader, id: i64, require_notifications: bool) -> Result<Option<Person>> {
    let row: Option<(String, Option<String>, bool)> = r
        .query_row(
            "SELECT coalesce(nullif(full_name, ''), username), email, email_notifications FROM users WHERE id = ?1",
            [id],
            |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?)),
        )
        .optional()?;
    Ok(row.and_then(|(name, email, notifications)| {
        if require_notifications && !notifications {
            return None;
        }
        email
            .filter(|e| !e.trim().is_empty())
            .map(|email| Person { id, name, email })
    }))
}

/// Active administrators (old `User.is_admin`, including role-based admins).
fn admins(r: &Reader) -> Result<Vec<Person>> {
    let mut q = r.prepare(
        "SELECT DISTINCT u.id, coalesce(nullif(u.full_name, ''), u.username), u.email, u.email_notifications
         FROM users u
         LEFT JOIN user_roles ur ON ur.user_id = u.id
         LEFT JOIN roles rl ON rl.id = ur.role_id
         WHERE u.is_active = 1
           AND (u.role = 'admin' OR rl.name IN ('admin', 'super_admin'))
           AND u.email IS NOT NULL AND trim(u.email) <> ''
         ORDER BY u.id",
    )?;
    let rows = q.query_map([], |x| {
        Ok((
            x.get::<_, i64>(0)?,
            x.get::<_, String>(1)?,
            x.get::<_, String>(2)?,
            x.get::<_, bool>(3)?,
        ))
    })?;
    let mut out = Vec::new();
    for row in rows {
        let (id, name, email, _notifications) = row?;
        out.push(Person { id, name, email });
    }
    Ok(out)
}

/// The people told about a quote: its creator, then the administrators.
fn creator_and_admins(
    r: &Reader,
    quote: &Quote,
    require_notifications: bool,
) -> Result<Vec<Person>> {
    let mut out = Vec::new();
    if let Some(creator) = user_person(r, quote.created_by, require_notifications)? {
        out.push(creator);
    }
    for admin in admins(r)? {
        if admin.id != quote.created_by {
            if require_notifications {
                // Check the person's own switch for admins too.
                if user_person(r, admin.id, true)?.is_some() {
                    out.push(admin);
                }
            } else {
                out.push(admin);
            }
        }
    }
    Ok(out)
}

fn header(title: &str, color: &str) -> String {
    format!(
        "<div style=\"background-color: {color}; color: #fff; padding: 20px; border-radius: 5px; margin-bottom: 20px;\"><h1 style=\"margin-top: 0;\">{}</h1></div>",
        esc(title)
    )
}

/// The price rule for a mail to a person of the office: the amounts only with `see_prices`, asked
/// when the mail is made. Mails to clients always have them.
fn may_see(r: &Reader, user_id: i64) -> Result<bool> {
    Ok(twb_core::user::User::load(r, user_id)?.is_some_and(|u| u.see_prices()))
}

/// The total as a line of the text part of an office mail, empty without the right.
fn total_line(quote: &Quote, amounts: bool, label: &str) -> String {
    if !amounts {
        return String::new();
    }
    format!(
        "{label}{}\n",
        money(quote.total_amount, &quote.currency_code)
    )
}

fn details(quote: &Quote, extra: &[(&str, String)], amounts: bool) -> String {
    let mut rows = vec![
        ("Quote Number", quote.quote_number.clone()),
        ("Title", quote.title.clone()),
        ("Client", quote.client_name.clone()),
    ];
    if amounts {
        rows.push((
            "Total Amount",
            money(quote.total_amount, &quote.currency_code),
        ));
    }
    for (label, value) in extra {
        rows.push((label, value.clone()));
    }
    let body: String = rows
        .iter()
        .map(|(label, value)| format!("<p><strong>{}:</strong> {}</p>", esc(label), esc(value)))
        .collect();
    format!(
        "<div style=\"background-color: #f8f9fa; border-left: 4px solid #667eea; padding: 15px; margin: 20px 0; border-radius: 4px;\">{body}</div>"
    )
}

fn button(url: &str, label: &str, color: &str) -> String {
    if url.is_empty() {
        return String::new();
    }
    format!(
        "<p><a href=\"{}\" style=\"display: inline-block; padding: 12px 24px; background-color: {color}; color: #ffffff; text-decoration: none; border-radius: 4px;\">{}</a></p>",
        esc(url),
        esc(label)
    )
}

fn page(title: &str, content: &str) -> String {
    format!(
        "<!DOCTYPE html><html><head><meta charset=\"utf-8\"><title>{}</title></head><body style=\"font-family: Arial, sans-serif; line-height: 1.6; color: #333; max-width: 600px; margin: 0 auto; padding: 20px;\">{content}<div style=\"margin-top: 20px; padding-top: 20px; border-top: 1px solid #ddd; font-size: 12px; color: #777;\"><p>Time Will Bill - Time Tracking &amp; Project Management</p></div></body></html>",
        esc(title)
    )
}

fn queue(tx: &Tx, person: &Person, subject: &str, text: String, html: String) -> Result<()> {
    let mut mail = Mail::to(person.email.clone(), subject, text);
    mail.html = Some(html);
    tx.mail(&mail)?;
    Ok(())
}

fn sent_at_text(instant: Option<twb_core::Instant>) -> String {
    instant
        .map(|i| {
            i.to_string()
                .replace('T', " ")
                .trim_end_matches('Z')
                .to_owned()
        })
        .unwrap_or_else(|| "N/A".to_owned())
}

pub fn quote_sent(tx: &Tx, quote: &Quote) -> Result<()> {
    let url = quote_url(tx, quote);
    for person in creator_and_admins(tx, quote, true)? {
        let amounts = may_see(tx, person.id)?;
        let subject = format!(
            "Quote {} has been sent to {}",
            quote.quote_number, quote.client_name
        );
        let text = format!(
            "Hello {},\n\nQuote {} has been sent to the client.\n\nQuote Details:\n- Quote Number: {}\n- Title: {}\n- Client: {}\n{}- Sent At: {}\n{}\n---\nTime Will Bill - Time Tracking & Project Management\n",
            person.name,
            quote.quote_number,
            quote.quote_number,
            quote.title,
            quote.client_name,
            total_line(quote, amounts, "- Total Amount: "),
            sent_at_text(quote.sent_at),
            if url.is_empty() {
                String::new()
            } else {
                format!("\nView quote: {url}\n")
            }
        );
        let html = page(
            "Quote Sent",
            &format!(
                "{}{}<p>Hello {},</p><p>Quote <strong>{}</strong> has been sent to the client.</p>{}{}</div></div>",
                header("Quote Sent", "#667eea"),
                "",
                esc(&person.name),
                esc(&quote.quote_number),
                details(quote, &[("Sent At", sent_at_text(quote.sent_at))], amounts),
                button(&url, "View Quote", "#667eea")
            ),
        );
        queue(tx, &person, &subject, text, html)?;
    }
    Ok(())
}

pub fn quote_accepted(tx: &Tx, quote: &Quote) -> Result<()> {
    let url = quote_url(tx, quote);
    for person in creator_and_admins(tx, quote, true)? {
        let amounts = may_see(tx, person.id)?;
        let subject = format!("Quote {} has been accepted", quote.quote_number);
        let text = format!(
            "Hello {},\n\nGreat news! Quote {} has been accepted by the client.\n\nQuote Details:\n- Quote Number: {}\n- Title: {}\n- Client: {}\n{}- Accepted At: {}\n- Project: {}\n{}\n---\nTime Will Bill - Time Tracking & Project Management\n",
            person.name,
            quote.quote_number,
            quote.quote_number,
            quote.title,
            quote.client_name,
            total_line(quote, amounts, "- Total Amount: "),
            sent_at_text(quote.accepted_at),
            if quote.has_project {
                "Created"
            } else {
                "Not yet created"
            },
            if url.is_empty() {
                String::new()
            } else {
                format!("\nView quote: {url}\n")
            }
        );
        let html = page(
            "Quote Accepted",
            &format!(
                "<p>Good news! The client has accepted quote <strong>{}</strong>.</p>{}<p>You can now proceed with creating a project from this quote.</p>",
                esc(&quote.quote_number),
                details(
                    quote,
                    &[
                        ("Accepted Date", sent_at_text(quote.accepted_at)),
                        (
                            "Project",
                            if quote.has_project {
                                "Created".into()
                            } else {
                                "Not yet created".into()
                            }
                        ),
                    ],
                    amounts
                )
            ),
        );
        queue(tx, &person, &subject, text, html)?;
    }
    Ok(())
}

/// Notification to the quote creator or an admin that the quote was rejected.
pub fn quote_rejected(tx: &Tx, quote: &Quote) -> Result<()> {
    let url = quote_url(tx, quote);
    for person in creator_and_admins(tx, quote, true)? {
        let amounts = may_see(tx, person.id)?;
        let subject = format!("Quote {} has been rejected", quote.quote_number);
        let text = format!(
            "Hello {},\n\nQuote {} has been rejected by the client.\n\nQuote Details:\n- Quote Number: {}\n- Title: {}\n- Client: {}\n{}- Rejected At: {}\n{}\n---\nTime Will Bill - Time Tracking & Project Management\n",
            person.name,
            quote.quote_number,
            quote.quote_number,
            quote.title,
            quote.client_name,
            total_line(quote, amounts, "- Total Amount: "),
            sent_at_text(quote.rejected_at),
            if url.is_empty() {
                String::new()
            } else {
                format!("\nView quote: {url}\n")
            }
        );
        let html = page(
            "Quote Rejected",
            &format!(
                "<p>The client has rejected quote <strong>{}</strong>.</p>{}",
                esc(&quote.quote_number),
                details(
                    quote,
                    &[("Rejected Date", sent_at_text(quote.rejected_at))],
                    amounts
                )
            ),
        );
        queue(tx, &person, &subject, text, html)?;
    }
    Ok(())
}

pub fn quote_expired(tx: &Tx, quote: &Quote) -> Result<()> {
    let url = quote_url(tx, quote);
    for person in creator_and_admins(tx, quote, true)? {
        let amounts = may_see(tx, person.id)?;
        let subject = format!("Quote {} has expired", quote.quote_number);
        let text = format!(
            "Hello {},\n\nQuote {} has expired.\n\nQuote Details:\n- Quote Number: {}\n- Title: {}\n- Client: {}\n{}- Valid Until: {}\n\nYou may want to follow up with the client or create a new quote.\n{}\n---\nTime Will Bill - Time Tracking & Project Management\n",
            person.name,
            quote.quote_number,
            quote.quote_number,
            quote.title,
            quote.client_name,
            total_line(quote, amounts, "- Total Amount: "),
            date_text(quote.valid_until),
            if url.is_empty() {
                String::new()
            } else {
                format!("\nView quote: {url}\n")
            }
        );
        let html = page(
            "Quote Expired",
            &format!(
                "{}{}<p>Hello {},</p><p>Quote <strong>{}</strong> has expired.</p>{}<p>You may want to follow up with the client or create a new quote.</p>{}",
                header("Quote Expired", "#f59e0b"),
                "",
                esc(&person.name),
                esc(&quote.quote_number),
                details(
                    quote,
                    &[("Valid Until", date_text(quote.valid_until))],
                    amounts
                ),
                button(&url, "View Quote", "#f59e0b")
            ),
        );
        queue(tx, &person, &subject, text, html)?;
    }
    Ok(())
}

fn quote_expiring_reminder(
    tx: &Tx,
    quote: &Quote,
    person: &Person,
    days_remaining: i64,
) -> Result<()> {
    let amounts = may_see(tx, person.id)?;
    let url = quote_url(tx, quote);
    let day_label = if days_remaining == 1 { "day" } else { "days" };
    let subject = format!(
        "Quote {} expires in {} {}",
        quote.quote_number, days_remaining, day_label
    );
    let text = format!(
        "Hello {},\n\nQuote {} will expire in {} {}.\n\nQuote Details:\n- Quote Number: {}\n- Title: {}\n- Client: {}\n{}- Valid Until: {}\n- Days Remaining: {}\n\nYou may want to follow up with the client before the quote expires.\n{}\n---\nTime Will Bill - Time Tracking & Project Management\n",
        person.name,
        quote.quote_number,
        days_remaining,
        day_label,
        quote.quote_number,
        quote.title,
        quote.client_name,
        total_line(quote, amounts, "- Total Amount: "),
        date_text(quote.valid_until),
        days_remaining,
        if url.is_empty() {
            String::new()
        } else {
            format!("\nView quote: {url}\n")
        }
    );
    let html = page(
        "Quote Expiring Soon",
        &format!(
            "{}{}<p>Hello {},</p><p>Quote <strong>{}</strong> will expire in <strong>{} {}</strong>.</p>{}<p><strong>Action Required:</strong> You may want to follow up with the client before the quote expires.</p>{}",
            header("Quote Expiring Soon", "#f59e0b"),
            "",
            esc(&person.name),
            esc(&quote.quote_number),
            days_remaining,
            day_label,
            details(
                quote,
                &[
                    ("Valid Until", date_text(quote.valid_until)),
                    ("Days Remaining", days_remaining.to_string())
                ],
                amounts
            ),
            button(&url, "View Quote", "#f59e0b")
        ),
    );
    queue(tx, person, &subject, text, html)
}

pub fn quote_approval_request(tx: &Tx, quote: &Quote) -> Result<()> {
    let url = quote_url(tx, quote);
    let requester = quote
        .creator_name
        .clone()
        .unwrap_or_else(|| "N/A".to_owned());
    let admins = admins(tx)?;
    for admin in admins {
        // The old function skipped a person with e-mail notices off.
        if user_person(tx, admin.id, true)?.is_none() {
            continue;
        }
        let amounts = may_see(tx, admin.id)?;
        let subject = format!("Approval requested: Quote {}", quote.quote_number);
        let text = format!(
            "Hello {},\n\nA quote requires your approval.\n\nQuote Details:\n- Quote Number: {}\n- Title: {}\n- Client: {}\n{}- Requested By: {}\n{}\n---\nTime Will Bill - Time Tracking & Project Management\n",
            admin.name,
            quote.quote_number,
            quote.title,
            quote.client_name,
            total_line(quote, amounts, "- Total Amount: "),
            requester,
            if url.is_empty() {
                String::new()
            } else {
                format!("\nReview quote: {url}\n")
            }
        );
        let html = page(
            "Quote Approval Request",
            &format!(
                "{}{}<p>Hello {},</p><p>A quote requires your approval.</p>{}<p>Please review and approve or reject this quote.</p>{}",
                header("Approval Requested", "#f59e0b"),
                "",
                esc(&admin.name),
                details(quote, &[("Requested By", requester.clone())], amounts),
                button(&url, "Review Quote", "#f59e0b")
            ),
        );
        queue(tx, &admin, &subject, text, html)?;
    }
    Ok(())
}

pub fn quote_approved(tx: &Tx, quote: &Quote) -> Result<()> {
    let Some(creator) = user_person(tx, quote.created_by, true)? else {
        return Ok(());
    };
    let amounts = may_see(tx, creator.id)?;
    let url = quote_url(tx, quote);
    let approver = quote
        .approver_name
        .clone()
        .unwrap_or_else(|| "N/A".to_owned());
    let subject = format!("Quote {} has been approved", quote.quote_number);
    let text = format!(
        "Hello {},\n\nGreat news! Your quote has been approved and is ready to be sent.\n\nQuote Details:\n- Quote Number: {}\n- Title: {}\n- Client: {}\n{}- Approved By: {}\n{}\n---\nTime Will Bill - Time Tracking & Project Management\n",
        creator.name,
        quote.quote_number,
        quote.title,
        quote.client_name,
        total_line(quote, amounts, "- Total Amount: "),
        approver,
        if url.is_empty() {
            String::new()
        } else {
            format!("\nView quote: {url}\n")
        }
    );
    let html = page(
        "Quote Approved",
        &format!(
            "{}{}<p>Hello {},</p><p><strong>Great news!</strong> Your quote has been approved and is ready to be sent.</p>{}<p>You can now send this quote to the client.</p>{}",
            header("Quote Approved", "#10b981"),
            "",
            esc(&creator.name),
            details(
                quote,
                &[
                    ("Approved By", approver.clone()),
                    ("Approved At", sent_at_text(quote.approved_at))
                ],
                amounts
            ),
            button(&url, "View Quote", "#10b981")
        ),
    );
    queue(tx, &creator, &subject, text, html)
}

pub fn quote_approval_rejected(tx: &Tx, quote: &Quote) -> Result<()> {
    let Some(creator) = user_person(tx, quote.created_by, true)? else {
        return Ok(());
    };
    let amounts = may_see(tx, creator.id)?;
    let url = quote_url(tx, quote);
    let rejecter = quote
        .rejecter_name
        .clone()
        .unwrap_or_else(|| "N/A".to_owned());
    let reason = quote
        .rejection_reason
        .clone()
        .unwrap_or_else(|| "N/A".to_owned());
    let subject = format!("Quote {} approval rejected", quote.quote_number);
    let text = format!(
        "Hello {},\n\nYour quote approval request has been rejected.\n\nQuote Details:\n- Quote Number: {}\n- Title: {}\n- Client: {}\n{}- Rejected By: {}\n- Reason: {}\n{}\n---\nTime Will Bill - Time Tracking & Project Management\n",
        creator.name,
        quote.quote_number,
        quote.title,
        quote.client_name,
        total_line(quote, amounts, "- Total Amount: "),
        rejecter,
        reason,
        if url.is_empty() {
            String::new()
        } else {
            format!("\nView quote: {url}\n")
        }
    );
    let html = page(
        "Quote Approval Rejected",
        &format!(
            "{}{}<p>Hello {},</p><p>Your quote approval request has been rejected.</p>{}<div style=\"background-color: #fee2e2; border: 1px solid #ef4444; border-radius: 4px; padding: 15px; margin: 20px 0;\"><strong>Rejection Reason:</strong><p>{}</p></div><p>Please review the feedback and update the quote as needed.</p>{}",
            header("Quote Approval Rejected", "#ef4444"),
            "",
            esc(&creator.name),
            details(quote, &[("Rejected By", rejecter)], amounts),
            esc(&reason),
            button(&url, "View Quote", "#ef4444")
        ),
    );
    queue(tx, &creator, &subject, text, html)
}

/// Notify the client's contacts about a quote that became visible (old notify_quote_available).
/// The in-app notification row belongs to the portal area, so this area writes an event for it.
pub fn notify_quote_available(tx: &Tx, quote: &Quote) -> Result<()> {
    tx.event_for(
        "quote.available",
        serde_json::json!({"id": quote.id, "client_id": quote.client_id}),
        &twb_core::Audience::new().client(quote.client_id),
    )?;
    let prefs: Option<(bool, bool)> = tx
        .query_row(
            "SELECT email_enabled, email_quote_available FROM client_notification_preferences WHERE client_id = ?1",
            [quote.client_id],
            |x| Ok((x.get(0)?, x.get(1)?)),
        )
        .optional()?;
    let Some((enabled, quote_available)) = prefs else {
        return Ok(());
    };
    if !enabled || !quote_available {
        return Ok(());
    }
    let base = app_base(tx);
    let link = if base.is_empty() {
        format!("/client-portal/quotes/{}", quote.id)
    } else {
        format!("{base}/client-portal/quotes/{}", quote.id)
    };
    let title = format!("New Quote: {}", quote.quote_number);
    let message = format!(
        "A new quote has been created for {} {}.",
        quote.total_amount, quote.currency_code
    );
    let mut q = tx.prepare(
        "SELECT first_name, last_name, email FROM contacts WHERE client_id = ?1 AND is_active = 1 ORDER BY id",
    )?;
    let rows = q.query_map([quote.client_id], |x| {
        Ok((
            x.get::<_, String>(0)?,
            x.get::<_, String>(1)?,
            x.get::<_, Option<String>>(2)?,
        ))
    })?;
    let mut contacts = Vec::new();
    for row in rows {
        contacts.push(row?);
    }
    for (first, last, email) in contacts {
        let Some(email) = email.filter(|e| !e.trim().is_empty()) else {
            continue;
        };
        let name = format!("{first} {last}").trim().to_owned();
        let text = format!("Hello {name},\n\n{message}\n\nView quote: {link}\n");
        let html = page(
            "New quote",
            &format!(
                "{}{}<p>Hello {},</p><p>{}</p>{}",
                header(&title, "#1B4D89"),
                "",
                esc(&name),
                esc(&message),
                button(&link, "View Quote", "#1B4D89")
            ),
        );
        let mut mail = Mail::to(email, title.clone(), text);
        mail.html = Some(html);
        tx.mail(&mail)?;
    }
    Ok(())
}

/// Send a quote to a client with its PDF attached (old send_quote_email).
#[allow(clippy::too_many_arguments)]
pub fn send_quote_email(
    tx: &Tx,
    quote: &Quote,
    recipient_email: &str,
    custom_message: Option<&str>,
    pdf_bytes: Vec<u8>,
) -> Result<()> {
    let company_name: String = tx.setting("company_name")?;
    let company_name = if company_name.trim().is_empty() {
        "Your Company".to_owned()
    } else {
        company_name
    };
    let subject = format!("Quote {} from {}", quote.quote_number, company_name);
    let mut text = format!(
        "Hello,\n\nPlease find attached quote {} for your review.\n\nQuote Details:\n- Quote Number: {}\n- Title: {}\n- Valid Until: {}\n- Amount: {}\n\n",
        quote.quote_number,
        quote.quote_number,
        quote.title,
        date_text(quote.valid_until),
        money(quote.total_amount, &quote.currency_code)
    );
    if let Some(message) = custom_message.map(str::trim).filter(|m| !m.is_empty()) {
        text.push_str(&format!("\n{message}\n\n"));
    }
    text.push_str(&format!(
        "Please review the attached quote and let us know if you have any questions.\n\nThank you for your interest!\n\n---\n{company_name}\n"
    ));
    let custom_html = match custom_message.map(str::trim).filter(|m| !m.is_empty()) {
        Some(message) => format!(
            "<div style=\"background-color: #fef3c7; padding: 15px; margin: 15px 0; border-left: 4px solid #f59e0b; border-radius: 5px;\"><p><strong>Message:</strong></p><p>{}</p></div>",
            esc(message)
        ),
        None => String::new(),
    };
    let rows = format!(
        "<table><tr><td>Quote Number:</td><td>{}</td></tr><tr><td>Title:</td><td>{}</td></tr><tr><td>Date:</td><td>{}</td></tr>{}<tr><td>Amount:</td><td><strong>{}</strong></td></tr></table>",
        esc(&quote.quote_number),
        esc(&quote.title),
        esc(&quote.created_at.date_in(tx.office_zone()?).to_string()),
        match quote.valid_until {
            Some(d) => format!("<tr><td>Valid Until:</td><td>{d}</td></tr>"),
            None => String::new(),
        },
        esc(&money(quote.total_amount, &quote.currency_code))
    );
    let html = format!(
        "<!DOCTYPE html><html><head><meta charset=\"UTF-8\"><title>Quote {}</title></head><body style=\"font-family: Arial, sans-serif; line-height: 1.6; color: #333; max-width: 600px; margin: 0 auto; padding: 20px;\"><div style=\"background-color: #1B4D89; color: white; padding: 20px; text-align: center; border-radius: 5px;\"><h1>Quote {}</h1></div><div style=\"background-color: #f9fafb; padding: 20px; margin-top: 20px; border-radius: 5px;\"><p>Hello,</p><p>Please find attached quote <strong>{}</strong> for your review.</p><div style=\"background-color: white; padding: 15px; margin: 15px 0; border-left: 4px solid #1B4D89;\">{rows}</div>{}<p>Please review the attached quote and let us know if you have any questions.</p><p>Thank you for your interest!</p></div><div style=\"text-align: center; color: #6b7280; font-size: 12px; margin-top: 30px; padding-top: 20px; border-top: 1px solid #e5e7eb;\"><p><strong>{}</strong></p><p>Time Will Bill - Time Tracking &amp; Project Management</p></div></body></html>",
        esc(&quote.quote_number),
        esc(&quote.quote_number),
        esc(&quote.quote_number),
        custom_html,
        esc(&company_name)
    );
    let mut mail = Mail::to(recipient_email.to_owned(), subject, text);
    mail.html = Some(html);
    mail.attachments.push(twb_core::mail::Attachment {
        filename: format!("quote_{}.pdf", quote.quote_number),
        mime: "application/pdf".to_owned(),
        bytes: pdf_bytes,
    });
    tx.mail(&mail)?;
    Ok(())
}

/// The client accepted or signed the quote in the portal: tell the administrators.
pub fn client_accepted(tx: &Tx, quote: &Quote, client_name: &str, action: &str) -> Result<()> {
    let subject = format!("Quote {} {action} by Client", quote.quote_number);
    for admin in admins(tx)? {
        let amounts = may_see(tx, admin.id)?;
        let html = page(
            "Quote Accepted",
            &format!(
                "{}{}<p>Good news! The client has accepted quote <strong>{}</strong>.</p>{}<p>You can now proceed with creating a project from this quote.</p>",
                header("Quote Accepted", "#27ae60"),
                "",
                esc(&quote.quote_number),
                details(
                    quote,
                    &[
                        ("Client", client_name.to_owned()),
                        ("Accepted Date", sent_at_text(quote.accepted_at))
                    ],
                    amounts
                )
            ),
        );
        let text = format!(
            "Quote {} was accepted by {client_name}.\n{}",
            quote.quote_number,
            total_line(quote, amounts, "Total: ")
        );
        queue(tx, &admin, &subject, text, html)?;
    }
    Ok(())
}

/// The client rejected the quote in the portal: tell the administrators.
pub fn client_rejected(
    tx: &Tx,
    quote: &Quote,
    client_name: &str,
    reason: Option<&str>,
) -> Result<()> {
    let subject = format!("Quote {} Rejected by Client", quote.quote_number);
    for admin in admins(tx)? {
        let amounts = may_see(tx, admin.id)?;
        let reason_html = match reason.map(str::trim).filter(|r| !r.is_empty()) {
            Some(reason) => format!(
                "<div style=\"background-color: #fff3cd; border-left: 4px solid #ffc107; padding: 15px; margin: 20px 0;\"><p><strong>Reason provided by client:</strong></p><p>{}</p></div>",
                esc(reason)
            ),
            None => String::new(),
        };
        let html = page(
            "Quote Rejected",
            &format!(
                "{}{}<p>The client has rejected quote <strong>{}</strong>.</p>{}<p>You may want to follow up with the client to discuss alternatives or modifications.</p>",
                header("Quote Rejected", "#e74c3c"),
                "",
                esc(&quote.quote_number),
                details(
                    quote,
                    &[
                        ("Client", client_name.to_owned()),
                        ("Rejected Date", sent_at_text(quote.rejected_at))
                    ],
                    amounts
                )
                .to_owned()
                    + &reason_html
            ),
        );
        let text = format!(
            "Quote {} was rejected by {client_name}.\n{}",
            quote.quote_number,
            reason.map(|r| format!("Reason: {r}\n")).unwrap_or_default()
        );
        queue(tx, &admin, &subject, text, html)?;
    }
    Ok(())
}

/// Unused by the old routes, kept for the old e-mail function `send_quote_rejected_notification` to
/// a single person.
pub fn quote_rejected_to_user(tx: &Tx, quote: &Quote, user_id: i64) -> Result<()> {
    let Some(person) = user_person(tx, user_id, true)? else {
        return Ok(());
    };
    let amounts = may_see(tx, person.id)?;
    let subject = format!("Quote {} has been rejected", quote.quote_number);
    let html = page(
        "Quote Rejected",
        &format!(
            "<p>The client has rejected quote <strong>{}</strong>.</p>{}",
            esc(&quote.quote_number),
            details(
                quote,
                &[("Rejected At", sent_at_text(quote.rejected_at))],
                amounts
            )
        ),
    );
    let text = format!("Quote {} was rejected.\n", quote.quote_number);
    queue(tx, &person, &subject, text, html)
}

/// Unused by the old routes, kept for `send_quote_expired_notification` to a single person.
pub fn quote_expired_to_user(tx: &Tx, quote: &Quote, user_id: i64) -> Result<()> {
    let Some(person) = user_person(tx, user_id, true)? else {
        return Ok(());
    };
    let amounts = may_see(tx, person.id)?;
    let subject = format!("Quote {} has expired", quote.quote_number);
    let html = page(
        "Quote Expired",
        &format!(
            "<p>Quote <strong>{}</strong> has expired.</p>{}",
            esc(&quote.quote_number),
            details(
                quote,
                &[("Valid Until", date_text(quote.valid_until))],
                amounts
            )
        ),
    );
    let text = format!("Quote {} has expired.\n", quote.quote_number);
    queue(tx, &person, &subject, text, html)
}

/// The ids told about a quote's expiry: its creator and the active administrators.
pub fn reminder_recipient_ids(tx: &Tx, quote: &Quote) -> Result<Vec<i64>> {
    let mut ids = vec![quote.created_by];
    for admin in admins(tx)? {
        if !ids.contains(&admin.id) {
            ids.push(admin.id);
        }
    }
    Ok(ids)
}

/// Send the expiring reminder to one person when they take e-mail notices.
pub fn quote_expiring_to_user(tx: &Tx, quote: &Quote, user_id: i64, days: i64) -> Result<bool> {
    match user_person(tx, user_id, true)? {
        Some(person) => {
            quote_expiring_reminder(tx, quote, &person, days)?;
            Ok(true)
        }
        None => Ok(false),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn amounts_in_a_mail_use_the_currency_decimals() {
        assert_eq!(money(Dec4::parse("12.5").unwrap(), "EUR"), "12.50 EUR");
        assert_eq!(money(Dec4::parse("1200").unwrap(), "JPY"), "1200 JPY");
        assert_eq!(esc("<b>&\"x\""), "&lt;b&gt;&amp;&quot;x&quot;");
    }
}
