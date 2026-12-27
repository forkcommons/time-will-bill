//! The payments: creating one (with its events, notice to the client and receipt mail), changing,
//! deleting, bulk actions and listing. A bill's paid state changes only through the bills area's
//! `settle`.

use serde::Serialize;
use ts_rs::TS;
use twb_bills::status as bill_status;
use twb_bills::store::{Invoice, audience as invoice_audience, may_see};
use twb_bills::{calc, store as bills_store};
use twb_core::rusqlite::{OptionalExtension, Row, params};
use twb_core::serde_json::json;
use twb_core::{
    Change, Date, Dec4, Error, Filter, Instant, ListQuery, ListSpec, Mail, Page, Reader, Result,
    Tx, User, list,
};

use crate::rules;

#[derive(Debug, Clone, Serialize, TS)]
pub struct Payment {
    pub id: i64,
    pub invoice_id: i64,
    pub amount: Dec4,
    pub currency: Option<String>,
    pub payment_date: Date,
    pub method: Option<String>,
    pub reference: Option<String>,
    pub notes: Option<String>,
    pub status: String,
    pub received_by: Option<i64>,
    pub gateway_transaction_id: Option<String>,
    pub gateway_fee: Option<Dec4>,
    pub net_amount: Option<Dec4>,
    pub created_at: Instant,
    pub updated_at: Instant,
    pub invoice_number: String,
    pub client_name: String,
}

const COLUMNS: &str = "p.id, p.invoice_id, p.amount, p.currency, p.payment_date, p.method,
  p.reference, p.notes, p.status, p.received_by, p.gateway_transaction_id, p.gateway_fee,
  p.net_amount, p.created_at, p.updated_at, i.invoice_number, i.printed_number, i.client_name";

const FROM: &str = "payments p JOIN invoices i ON i.id = p.invoice_id";

fn read_payment(row: &Row) -> twb_core::rusqlite::Result<Payment> {
    let number: String = row.get(15)?;
    let printed: Option<String> = row.get(16)?;
    let invoice_number = printed.filter(|p| !p.trim().is_empty()).unwrap_or(number);
    Ok(Payment {
        id: row.get(0)?,
        invoice_id: row.get(1)?,
        amount: row.get(2)?,
        currency: row.get(3)?,
        payment_date: row.get(4)?,
        method: row.get(5)?,
        reference: row.get(6)?,
        notes: row.get(7)?,
        status: row.get(8)?,
        received_by: row.get(9)?,
        gateway_transaction_id: row.get(10)?,
        gateway_fee: row.get(11)?,
        net_amount: row.get(12)?,
        created_at: row.get(13)?,
        updated_at: row.get(14)?,
        invoice_number,
        client_name: row.get(17)?,
    })
}

pub fn find(r: &Reader, id: i64) -> Result<Option<Payment>> {
    Ok(r.query_row(
        &format!("SELECT {COLUMNS} FROM {FROM} WHERE p.id = ?1"),
        [id],
        read_payment,
    )
    .optional()?)
}

pub fn get(r: &Reader, id: i64) -> Result<Payment> {
    find(r, id)?.ok_or_else(|| Error::not_found("Payment not found"))
}

/// The payment and its bill, when this person may see the bill.
pub fn visible(r: &Reader, user: &User, id: i64) -> Result<(Payment, Invoice)> {
    let payment = find(r, id)?.ok_or_else(|| Error::not_found("Payment not found"))?;
    let inv = bills_store::find(r, payment.invoice_id)?
        .filter(|inv| may_see(user, inv))
        .ok_or_else(|| Error::not_found("Payment not found"))?;
    Ok((payment, inv))
}

/// The bill when this person may see it, else 404.
pub fn invoice_for(r: &Reader, user: &User, invoice_id: i64) -> Result<Invoice> {
    bills_store::find(r, invoice_id)?
        .filter(|inv| may_see(user, inv))
        .ok_or_else(|| Error::not_found("Invoice not found"))
}

fn invoice_audience_of(inv: &Invoice) -> twb_core::Audience {
    invoice_audience(inv)
}

fn emit_payment(tx: &Tx, event: &str, payment: &Payment, inv: &Invoice) -> Result<()> {
    tx.event_for(
        event,
        json!({
            "id": payment.id,
            "payment_id": payment.id,
            "invoice_id": payment.invoice_id,
            "amount": payment.amount,
            "status": payment.status,
        }),
        &invoice_audience_of(inv),
    )?;
    Ok(())
}

fn emit_invoice_paid(tx: &Tx, inv: &Invoice, payment_id: i64) -> Result<()> {
    tx.event_for(
        "invoice.paid",
        json!({
            "id": inv.id,
            "invoice_id": inv.id,
            "invoice_number": inv.invoice_number,
            "status": inv.status,
            "payment_status": inv.payment_status,
            "client_id": inv.client_id,
            "project_id": inv.project_id,
            "payment_id": payment_id,
        }),
        &invoice_audience_of(inv),
    )?;
    Ok(())
}

/// What a new payment asks.
#[derive(Debug, Clone, Default)]
pub struct NewPayment {
    pub invoice_id: i64,
    pub amount: Dec4,
    pub currency: Option<String>,
    pub payment_date: Option<Date>,
    pub method: Option<String>,
    pub reference: Option<String>,
    pub notes: Option<String>,
    pub status: Option<String>,
    pub gateway_transaction_id: Option<String>,
    pub gateway_fee: Option<Dec4>,
    /// Empty: the person who records it.
    pub received_by: Option<i64>,
    /// Book money the gateway confirmed on a cancelled or written-off bill. Manual payments keep
    /// refusing such a bill.
    pub allow_closed_bill: bool,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct Created {
    pub payment: Payment,
    pub warning: Option<String>,
    pub overpayment: bool,
}

fn text_opt(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

/// Records a payment. This is the one function every path uses (the API, the form, the bank match).
/// It writes the payment, changes the bill through `twb_bills::status::settle`, writes the events
/// (`payment.created`, and `invoice.paid` when the bill is settled), notices the client in the
/// client portal and sends the receipt mail when the office asks for it.
pub fn create(tx: &Tx, user: &User, new: NewPayment) -> Result<Created> {
    let inv = bills_store::find(tx, new.invoice_id)?
        .ok_or_else(|| Error::not_found("Invoice not found"))?;
    let closed = matches!(inv.status.as_str(), "cancelled" | "written_off");
    if closed && !new.allow_closed_bill {
        if inv.status == "cancelled" {
            return Err(Error::conflict(format!(
                "Invoice {} is cancelled; payments cannot be recorded on it",
                inv.invoice_number
            ))
            .with("code", "invoice_cancelled"));
        }
        return Err(Error::conflict(format!(
            "Invoice {} is written off; payments cannot be recorded on it",
            inv.invoice_number
        ))
        .with("code", "invoice_written_off"));
    }
    if new.amount <= Dec4::ZERO {
        return Err(Error::field("amount", "Amount must be greater than zero"));
    }
    let status = match new
        .status
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(text) => rules::parse_status(text)?,
        None => "completed".to_owned(),
    };
    let payment_date = match new.payment_date {
        Some(day) => day,
        None => tx.today_for(user)?,
    };
    let currency = text_opt(new.currency.as_deref()).unwrap_or_else(|| inv.currency_code.clone());
    let decimals = twb_core::currency_decimals(&currency);
    let amount = new.amount.round_to(decimals)?;
    if amount <= Dec4::ZERO {
        return Err(Error::field("amount", "Amount must be greater than zero"));
    }
    let gateway_fee = match new.gateway_fee {
        Some(fee) => Some(fee.round_to(decimals)?),
        None => None,
    };
    let method = text_opt(new.method.as_deref());
    let reference = text_opt(new.reference.as_deref());
    let notes = if closed && text_opt(new.notes.as_deref()).is_none() {
        Some("Money received on a cancelled bill".to_owned())
    } else {
        text_opt(new.notes.as_deref())
    };
    let gateway_transaction_id = text_opt(new.gateway_transaction_id.as_deref());
    if let Some(fee) = gateway_fee
        && fee.is_negative()
    {
        return Err(Error::field(
            "gateway_fee",
            "Gateway fee cannot be negative",
        ));
    }
    let net_amount = rules::net_amount(amount, gateway_fee)?;
    let received_by = new.received_by.or(Some(user.id));
    let now = tx.now();

    let warning = if status == "completed" && !closed {
        let outstanding = calc::open_amount(tx, &inv)?;
        if !outstanding.is_negative() && amount > outstanding {
            Some(format!(
                "Payment of {} exceeds outstanding amount of {}; invoice will be marked overpaid.",
                amount, outstanding
            ))
        } else {
            None
        }
    } else {
        None
    };

    tx.execute(
        "INSERT INTO payments (invoice_id, amount, currency, payment_date, method, reference, notes,
           status, received_by, gateway_transaction_id, gateway_fee, net_amount, created_at, updated_at)
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?13)",
        params![
            new.invoice_id,
            amount,
            currency,
            payment_date,
            method,
            reference,
            notes,
            status,
            received_by,
            gateway_transaction_id,
            gateway_fee,
            net_amount,
            now
        ],
    )?;
    let id = tx.last_insert_rowid();
    let payment = get(tx, id)?;
    let change = Change::created(
        "payment",
        id,
        format!("Payment for invoice {}", inv.invoice_number),
    )
    .after(&payment);
    let change = if closed {
        change.describe("Money received on a cancelled bill")
    } else {
        change
    };
    tx.log(change)?;
    emit_payment(tx, "payment.created", &payment, &inv)?;

    if status == "completed" {
        let settled = if closed {
            bill_status::settle_closed(tx, inv.id)?
        } else {
            let settled = bill_status::settle(tx, inv.id, None, None)?;
            if matches!(settled.payment_status.as_str(), "fully_paid" | "overpaid") {
                emit_invoice_paid(tx, &settled, id)?;
            }
            settled
        };
        let email = settled
            .client_email
            .clone()
            .filter(|e| !e.trim().is_empty());
        let send_receipt: bool = tx.setting("send_payment_receipt_email")?;
        if send_receipt && let Some(email) = email {
            let d = settled.decimals();
            let (text, html) = rules::receipt_html(&rules::Receipt {
                client_name: settled.client_name.clone(),
                invoice_number: settled.display_number().to_owned(),
                amount: payment
                    .amount
                    .format(d)
                    .unwrap_or_else(|_| payment.amount.to_string()),
                currency: payment
                    .currency
                    .clone()
                    .unwrap_or_else(|| settled.currency_code.clone()),
                payment_date: payment.payment_date.to_string(),
                payment_method: payment.method.clone().unwrap_or_default(),
                reference: payment.reference.clone().unwrap_or_default(),
            });
            let mail = Mail {
                to: vec![email],
                subject: format!(
                    "Payment Receipt \u{2014} Invoice {}",
                    settled.display_number()
                ),
                text,
                html: Some(html),
                ..Mail::default()
            };
            if mail.check().is_ok() {
                tx.mail(&mail)?;
            }
        }
    }

    Ok(Created {
        payment,
        overpayment: warning.is_some(),
        warning,
    })
}

/// What a change to a payment sends.
#[derive(Debug, Clone, Default)]
pub struct PaymentChange {
    pub amount: Option<Dec4>,
    pub currency: Option<String>,
    pub payment_date: Option<Date>,
    pub method: Option<String>,
    pub reference: Option<String>,
    pub notes: Option<String>,
    pub status: Option<String>,
    pub gateway_transaction_id: Option<Option<String>>,
    pub gateway_fee: Option<Option<Dec4>>,
    /// Only the refund endpoint may flip a closed bill's payment between completed and refunded.
    pub allow_closed_bill: bool,
}

fn closed_bill_conflict(inv: &twb_bills::store::Invoice, action: &str) -> Error {
    if inv.status == "cancelled" {
        Error::conflict(format!(
            "Invoice {} is cancelled; {action}",
            inv.invoice_number
        ))
        .with("code", "invoice_cancelled")
    } else {
        Error::conflict(format!(
            "Invoice {} is written off; {action}",
            inv.invoice_number
        ))
        .with("code", "invoice_written_off")
    }
}

pub fn update(tx: &Tx, _user: &User, id: i64, change: PaymentChange) -> Result<Payment> {
    let before = get(tx, id)?;
    let inv = bills_store::get(tx, before.invoice_id)?;
    let closed = matches!(inv.status.as_str(), "cancelled" | "written_off");
    if closed && (!change.allow_closed_bill || change.amount.is_some() || change.currency.is_some())
    {
        return Err(closed_bill_conflict(
            &inv,
            "payments cannot be changed on it",
        ));
    }
    let old_status = before.status.clone();
    let was_completed = old_status == "completed";
    let currency = match change.currency {
        Some(text) => text_opt(Some(&text)),
        None => before.currency.clone(),
    };
    let decimals =
        twb_core::currency_decimals(currency.as_deref().unwrap_or(inv.currency_code.as_str()));
    let amount = change.amount.unwrap_or(before.amount).round_to(decimals)?;
    if amount <= Dec4::ZERO {
        return Err(Error::field("amount", "Amount must be greater than zero"));
    }
    let status = match change
        .status
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(text) => rules::parse_status(text)?,
        None => before.status.clone(),
    };
    let payment_date = change.payment_date.unwrap_or(before.payment_date);
    let method = match change.method {
        Some(text) => text_opt(Some(&text)),
        None => before.method.clone(),
    };
    let reference = match change.reference {
        Some(text) => text_opt(Some(&text)),
        None => before.reference.clone(),
    };
    let notes = match change.notes {
        Some(text) => text_opt(Some(&text)),
        None => before.notes.clone(),
    };
    let gateway_transaction_id = match change.gateway_transaction_id {
        Some(value) => value.and_then(|t| text_opt(Some(&t))),
        None => before.gateway_transaction_id.clone(),
    };
    let gateway_fee = match change.gateway_fee {
        Some(value) => value.map(|fee| fee.round_to(decimals)).transpose()?,
        None => before.gateway_fee,
    };
    if let Some(fee) = gateway_fee
        && fee.is_negative()
    {
        return Err(Error::field(
            "gateway_fee",
            "Gateway fee cannot be negative",
        ));
    }
    let net_amount = rules::net_amount(amount, gateway_fee)?;
    let now = tx.now();
    tx.execute(
        "UPDATE payments SET amount = ?1, currency = ?2, payment_date = ?3, method = ?4,
           reference = ?5, notes = ?6, status = ?7, gateway_transaction_id = ?8, gateway_fee = ?9,
           net_amount = ?10, updated_at = ?11 WHERE id = ?12",
        params![
            amount,
            currency,
            payment_date,
            method,
            reference,
            notes,
            status,
            gateway_transaction_id,
            gateway_fee,
            net_amount,
            now,
            id
        ],
    )?;
    let after = get(tx, id)?;
    tx.log(
        Change::updated(
            "payment",
            id,
            format!("Payment for invoice {}", inv.invoice_number),
        )
        .before(&before)
        .after(&after),
    )?;
    if was_completed || status == "completed" {
        let settled = if closed {
            bill_status::settle_closed(tx, inv.id)?
        } else {
            bill_status::settle(tx, inv.id, None, None)?
        };
        if status == "refunded" && old_status != "refunded" {
            emit_payment(tx, "payment.refunded", &after, &settled)?;
        }
        if !closed && matches!(settled.payment_status.as_str(), "fully_paid" | "overpaid") {
            emit_invoice_paid(tx, &settled, id)?;
        }
    } else if status == "refunded" && old_status != "refunded" {
        emit_payment(tx, "payment.refunded", &after, &inv)?;
    }
    Ok(after)
}

pub fn delete(tx: &Tx, _user: &User, id: i64) -> Result<()> {
    let before = get(tx, id)?;
    let inv = bills_store::get(tx, before.invoice_id)?;
    if matches!(inv.status.as_str(), "cancelled" | "written_off") {
        return Err(closed_bill_conflict(
            &inv,
            "payments cannot be deleted on it",
        ));
    }
    tx.execute("DELETE FROM payments WHERE id = ?1", [id])?;
    tx.log(
        Change::deleted(
            "payment",
            id,
            format!("Payment for invoice {}", inv.invoice_number),
        )
        .before(&before),
    )?;
    bill_status::settle(tx, inv.id, None, None)?;
    Ok(())
}

/// How many payments a bulk action changed and which it skipped.
#[derive(Debug, Clone, Default, Serialize, TS)]
pub struct BulkResult {
    pub done: i64,
    pub skipped: i64,
    pub errors: Vec<String>,
}

const BULK_MAX: usize = 500;

fn each(
    tx: &Tx,
    user: &User,
    ids: &[i64],
    mut act: impl FnMut(&Payment, &mut BulkResult) -> Result<()>,
) -> Result<BulkResult> {
    if ids.is_empty() || ids.len() > BULK_MAX {
        return Err(Error::field("payment_ids", "Choose 1 to 500 payments."));
    }
    let mut out = BulkResult::default();
    let mut ids = ids.to_vec();
    ids.sort_unstable();
    ids.dedup();
    for id in ids {
        let Some(payment) = find(tx, id)? else {
            continue;
        };
        let inv = bills_store::get(tx, payment.invoice_id)?;
        if !may_see(user, &inv) {
            out.skipped += 1;
            continue;
        }
        tx.execute_batch("SAVEPOINT bulk_payment")?;
        match act(&payment, &mut out) {
            Ok(()) => {
                tx.execute_batch("RELEASE bulk_payment")?;
                out.done += 1;
            }
            Err(e) => {
                tx.execute_batch("ROLLBACK TO bulk_payment; RELEASE bulk_payment")?;
                out.skipped += 1;
                out.errors.push(format!("Payment #{id}: {}", e.message));
            }
        }
    }
    Ok(out)
}

pub fn bulk_delete(tx: &Tx, user: &User, ids: &[i64]) -> Result<BulkResult> {
    each(tx, user, ids, |payment, _| delete(tx, user, payment.id))
}

pub fn bulk_status(tx: &Tx, user: &User, ids: &[i64], status: &str) -> Result<BulkResult> {
    let new_status = rules::parse_status(status)?;
    each(tx, user, ids, |payment, _| {
        update(
            tx,
            user,
            payment.id,
            PaymentChange {
                status: Some(new_status.clone()),
                ..PaymentChange::default()
            },
        )?;
        Ok(())
    })
}

/// `GET /api/v1/payments` and the screen list.
pub fn page(
    r: &Reader,
    user: &User,
    query: &ListQuery,
    asked: &ListFilter,
) -> Result<Page<Payment>> {
    const SPEC: ListSpec = ListSpec {
        select: COLUMNS,
        from: FROM,
        sort: &[
            ("date", "p.payment_date"),
            ("payment_date", "p.payment_date"),
            ("status", "p.status"),
            ("method", "p.method"),
            ("invoice", "i.invoice_number"),
            ("invoice_number", "i.invoice_number"),
            ("created", "p.created_at"),
        ],
        price_sort: &[("amount", "p.amount")],
        cost_sort: &[],
        default_sort: "-date",
        search: &[
            "p.reference",
            "p.notes",
            "p.method",
            "i.invoice_number",
            "i.client_name",
        ],
    };
    if let Some(invoice_id) = asked.invoice_id {
        invoice_for(r, user, invoice_id)?;
    }
    let mut filter = Filter::new();
    if !user.is_admin {
        filter.bind("i.created_by = ?", user.id);
    }
    if let Some(status) = asked.status.as_deref().filter(|s| !s.trim().is_empty()) {
        filter.bind("p.status = ?", status.trim().to_owned());
    }
    if let Some(method) = asked.method.as_deref().filter(|s| !s.trim().is_empty()) {
        filter.bind("p.method = ?", method.trim().to_owned());
    }
    if let Some(from) = asked.date_from {
        filter.bind("p.payment_date >= ?", from.to_string());
    }
    if let Some(to) = asked.date_to {
        filter.bind("p.payment_date <= ?", to.to_string());
    }
    if let Some(invoice_id) = asked.invoice_id {
        filter.bind("p.invoice_id = ?", invoice_id);
    }
    list(r, user, &SPEC, query, filter, read_payment)
}

/// The filters of the payment list and the export.
#[derive(Debug, Clone, Default)]
pub struct ListFilter {
    pub status: Option<String>,
    pub method: Option<String>,
    pub date_from: Option<Date>,
    pub date_to: Option<Date>,
    pub invoice_id: Option<i64>,
}
