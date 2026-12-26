//! The bank queue, the import and the confirmed match, on `bank_transactions`.
//! The payments area is not built yet: a confirmed match writes the payment and the bill's paid
//! amounts here, and calls the bills area for the bill status.

use serde::Serialize;
use ts_rs::TS;
use twb_bills::math::PaymentStatus;
use twb_bills::status::StatusChange;
use twb_core::rusqlite::{OptionalExtension, params};
use twb_core::{Change, Date, Dec4, Error, Instant, Reader, Result, Tx, User};

use crate::rules::{self, MatchSuggestion, ParsedRow};

const COLUMNS: &str = "id, account_label, booking_date, amount, currency, counterparty, reference, match_status, matched_invoice_id, matched_payment_id, created_at, updated_at";

/// One imported bank line (`BankTransaction.to_dict`).
#[derive(Debug, Clone, Serialize, TS)]
pub struct BankTransaction {
    pub id: i64,
    pub account_label: Option<String>,
    pub booking_date: Date,
    pub amount: Dec4,
    pub currency: String,
    pub counterparty: Option<String>,
    pub reference: Option<String>,
    pub match_status: String,
    pub matched_invoice_id: Option<i64>,
    pub matched_payment_id: Option<i64>,
    pub created_at: Instant,
    pub updated_at: Instant,
}

fn read_transaction(row: &twb_core::rusqlite::Row<'_>) -> twb_core::rusqlite::Result<BankTransaction> {
    Ok(BankTransaction {
        id: row.get(0)?,
        account_label: row.get(1)?,
        booking_date: row.get(2)?,
        amount: row.get(3)?,
        currency: row.get(4)?,
        counterparty: row.get(5)?,
        reference: row.get(6)?,
        match_status: row.get(7)?,
        matched_invoice_id: row.get(8)?,
        matched_payment_id: row.get(9)?,
        created_at: row.get(10)?,
        updated_at: row.get(11)?,
    })
}

pub fn find(r: &Reader, id: i64) -> Result<Option<BankTransaction>> {
    Ok(r.query_row(
        &format!("SELECT {COLUMNS} FROM bank_transactions WHERE id = ?1"),
        [id],
        read_transaction,
    )
    .optional()?)
}

/// A row of the queue, with its suggestions when it is still pending.
#[derive(Debug, Clone, Serialize, TS)]
pub struct QueueItem {
    #[serde(flatten)]
    #[ts(flatten)]
    pub transaction: BankTransaction,
    pub suggestions: Vec<MatchSuggestion>,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct QueueReply {
    pub transactions: Vec<QueueItem>,
    pub total: i64,
}

/// `list_queue`: newest booking day first, then newest line. An empty status means all rows.
pub fn list_queue(r: &Reader, status: Option<&str>) -> Result<Vec<BankTransaction>> {
    let mut rows = Vec::new();
    match status.filter(|s| !s.is_empty()) {
        Some(status) => {
            let mut q = r.prepare(&format!(
                "SELECT {COLUMNS} FROM bank_transactions WHERE match_status = ?1 ORDER BY booking_date DESC, id DESC"
            ))?;
            let mapped = q.query_map([status], read_transaction)?;
            for row in mapped {
                rows.push(row?);
            }
        }
        None => {
            let mut q = r.prepare(&format!(
                "SELECT {COLUMNS} FROM bank_transactions ORDER BY booking_date DESC, id DESC"
            ))?;
            let mapped = q.query_map([], read_transaction)?;
            for row in mapped {
                rows.push(row?);
            }
        }
    }
    Ok(rows)
}

/// `suggest_matches`: open bills within the amount tolerance, scored as the old service scored them.
pub fn suggestions_for(r: &Reader, txn: &BankTransaction, limit: usize) -> Result<Vec<MatchSuggestion>> {
    let mut q = r.prepare(
        "SELECT i.id, i.invoice_number, i.client_name, coalesce(i.total_amount, 0),
                coalesce(i.late_fee_amount, 0), coalesce(i.amount_paid, 0),
                coalesce((SELECT sum(coalesce(cn.amount, 0)) FROM credit_notes cn WHERE cn.invoice_id = i.id), 0),
                coalesce(i.currency_code, 'EUR')
         FROM invoices i WHERE i.payment_status IN ('unpaid', 'partially_paid')",
    )?;
    let mut candidates = Vec::new();
    let mapped = q.query_map([], |row| {
        Ok((
            row.get::<_, i64>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?,
            row.get::<_, Dec4>(3)?,
            row.get::<_, Dec4>(4)?,
            row.get::<_, Dec4>(5)?,
            row.get::<_, Dec4>(6)?,
            row.get::<_, String>(7)?,
        ))
    })?;
    for row in mapped {
        let (id, number, client, total, late_fee, paid, credits, currency) = row?;
        let open = total
            .add(late_fee)?
            .sub(paid)?
            .sub(credits)?;
        candidates.push(rules::InvoiceCandidate {
            invoice_id: id,
            invoice_number: number,
            client_name: client,
            total_amount: total,
            outstanding_amount: open,
            currency,
        });
    }
    Ok(rules::suggest_matches(
        &candidates,
        txn.amount,
        txn.reference.as_deref(),
        txn.counterparty.as_deref(),
        rules::default_tolerance(),
        limit,
    ))
}

fn label(txn: &BankTransaction) -> String {
    txn.counterparty
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| txn.reference.as_deref().filter(|s| !s.trim().is_empty()))
        .unwrap_or("Bank statement line")
        .to_owned()
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct ImportReply {
    pub success: bool,
    pub message: String,
    pub imported: i64,
    pub transactions: Vec<BankTransaction>,
}

/// `import_rows`: each parsed line becomes a pending bank transaction.
pub fn import_rows(tx: &Tx, rows: Vec<ParsedRow>) -> Result<Vec<BankTransaction>> {
    let now = tx.now();
    let mut created = Vec::new();
    for row in rows {
        let payload = row.raw_payload.as_ref().map(|value| value.to_string());
        tx.execute(
            "INSERT INTO bank_transactions (account_label, booking_date, amount, currency, counterparty,
                 reference, raw_payload, match_status, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'pending', ?8, ?8)",
            params![
                row.account_label,
                row.booking_date,
                row.amount,
                row.currency,
                row.counterparty,
                row.reference,
                payload,
                now
            ],
        )?;
        let id = tx.last_insert_rowid();
        let txn = find(tx, id)?.ok_or_else(|| Error::internal("a saved bank line was not found"))?;
        tx.log(Change::created("bank_transaction", id, label(&txn)).after(&txn))?;
        created.push(txn);
    }
    Ok(created)
}

/// The payment as the old `Payment.to_dict` sent it.
#[derive(Debug, Clone, Serialize, TS)]
pub struct PaymentView {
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
}

fn payment_view(r: &Reader, id: i64) -> Result<PaymentView> {
    Ok(r.query_row(
        "SELECT id, invoice_id, amount, currency, payment_date, method, reference, notes, status,
                received_by, gateway_transaction_id, gateway_fee, net_amount, created_at, updated_at
         FROM payments WHERE id = ?1",
        [id],
        |row| {
            Ok(PaymentView {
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
            })
        },
    )?)
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct ConfirmReply {
    pub success: bool,
    pub message: String,
    pub transaction: BankTransaction,
    pub payment: PaymentView,
}

struct InvoiceRow {
    invoice_number: String,
    status: String,
    currency: String,
    total_amount: Dec4,
}

fn invoice_row(r: &Reader, id: i64) -> Result<Option<InvoiceRow>> {
    Ok(r.query_row(
        "SELECT invoice_number, status, coalesce(currency_code, 'EUR'), coalesce(total_amount, 0)
         FROM invoices WHERE id = ?1",
        [id],
        |row| {
            Ok(InvoiceRow {
                invoice_number: row.get(0)?,
                status: row.get(1)?,
                currency: row.get(2)?,
                total_amount: row.get(3)?,
            })
        },
    )
    .optional()?)
}

/// `confirm_match`: create a completed bank payment for the bill, then mark the line matched.
/// The bill becomes paid when the money covers it. A draft gets its number first, as before.
pub fn confirm_match(
    tx: &Tx,
    user: &User,
    txn_id: i64,
    invoice_id: i64,
) -> Result<ConfirmReply> {
    let Some(txn) = find(tx, txn_id)? else {
        return Err(
            Error::not_found("Bank transaction not found").with("error_code", "not_found"),
        );
    };
    if txn.match_status != "pending" {
        return Err(
            Error::conflict("Transaction is not pending").with("error_code", "not_pending"),
        );
    }
    let Some(invoice) = invoice_row(tx, invoice_id)? else {
        return Err(Error::not_found("Invoice not found").with("error_code", "invalid_invoice"));
    };
    if invoice.status == "cancelled" {
        return Err(Error::conflict(format!(
            "Invoice {} is cancelled; payments cannot be recorded on it",
            invoice.invoice_number
        ))
        .with("error_code", "invoice_cancelled"));
    }
    let pay_amount = rules::abs(txn.amount);
    if pay_amount <= Dec4::ZERO {
        return Err(
            Error::invalid("Amount must be greater than zero").with("error_code", "invalid_amount"),
        );
    }
    let currency = if txn.currency.trim().is_empty() {
        invoice.currency.clone()
    } else {
        txn.currency.clone()
    };
    let now = tx.now();
    // The payments area is not built yet, so the payment row is written here.
    tx.execute(
        "INSERT INTO payments (invoice_id, amount, currency, payment_date, method, reference, notes,
             status, received_by, gateway_transaction_id, gateway_fee, net_amount, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, 'bank_transfer', ?5, ?6, 'completed', ?7, NULL, NULL, ?2, ?8, ?8)",
        params![
            invoice_id,
            pay_amount,
            currency,
            txn.booking_date,
            txn.reference,
            format!("Bank reconciliation txn #{}", txn.id),
            user.id,
            now
        ],
    )?;
    let payment_id = tx.last_insert_rowid();
    let payment = payment_view(tx, payment_id)?;
    tx.log(
        Change::created("payment", payment_id, format!("Payment for invoice {}", invoice.invoice_number))
            .after(&payment),
    )?;

    let total_paid: Dec4 = tx.query_row(
        "SELECT coalesce(sum(amount), 0) FROM payments WHERE invoice_id = ?1 AND status = 'completed'",
        [invoice_id],
        |row| row.get(0),
    )?;
    let state = PaymentStatus::of(total_paid, invoice.total_amount);
    tx.execute(
        "UPDATE invoices SET amount_paid = ?1, payment_status = ?2, updated_at = ?3 WHERE id = ?4",
        params![total_paid, state.name(), now, invoice_id],
    )?;

    if state.is_settled() {
        // The bills area owns the status changes: a draft gets its number, the hours are billed
        // and the bill ends paid (issued and sent are the steps on the way there).
        let mut current = invoice.status;
        loop {
            let next = match current.as_str() {
                "draft" => "issued",
                "issued" => "sent",
                "sent" | "overdue" | "written_off" => "paid",
                "paid" | "cancelled" => break,
                _ => break,
            };
            let changed = twb_bills::status::set(
                tx,
                invoice_id,
                &StatusChange {
                    new_status: next.to_owned(),
                    ..StatusChange::default()
                },
            )?;
            current = changed.status;
        }
    }

    tx.execute(
        "UPDATE bank_transactions SET match_status = 'matched', matched_invoice_id = ?1,
             matched_payment_id = ?2, updated_at = ?3 WHERE id = ?4",
        params![invoice_id, payment_id, now, txn_id],
    )?;
    let updated = find(tx, txn_id)?.ok_or_else(|| Error::internal("the bank line was not found"))?;
    tx.log(
        Change::updated("bank_transaction", txn_id, label(&updated))
            .before(&txn)
            .after(&updated),
    )?;
    Ok(ConfirmReply {
        success: true,
        message: "Matched".to_owned(),
        transaction: updated,
        payment,
    })
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct IgnoreReply {
    pub success: bool,
    pub message: String,
    pub transaction: BankTransaction,
}

/// `ignore_transaction`: a pending or ignored line becomes ignored; a matched one cannot.
pub fn ignore_transaction(tx: &Tx, txn_id: i64) -> Result<IgnoreReply> {
    let Some(txn) = find(tx, txn_id)? else {
        return Err(
            Error::not_found("Bank transaction not found").with("error_code", "not_found"),
        );
    };
    if txn.match_status == "matched" {
        return Err(Error::conflict("Cannot ignore a matched transaction")
            .with("error_code", "already_matched"));
    }
    tx.execute(
        "UPDATE bank_transactions SET match_status = 'ignored', updated_at = ?1 WHERE id = ?2",
        params![tx.now(), txn_id],
    )?;
    let updated = find(tx, txn_id)?.ok_or_else(|| Error::internal("the bank line was not found"))?;
    tx.log(
        Change::updated("bank_transaction", txn_id, label(&updated))
            .before(&txn)
            .after(&updated),
    )?;
    Ok(IgnoreReply {
        success: true,
        message: "Ignored".to_owned(),
        transaction: updated,
    })
}

/// The queue with five suggestions per pending line, as the old page showed.
pub fn queue(r: &Reader, status: Option<&str>) -> Result<QueueReply> {
    let transactions = list_queue(r, status)?;
    let mut items = Vec::with_capacity(transactions.len());
    for transaction in transactions {
        let suggestions = if transaction.match_status == "pending" {
            suggestions_for(r, &transaction, 5)?
        } else {
            Vec::new()
        };
        items.push(QueueItem {
            transaction,
            suggestions,
        });
    }
    let total = items.len() as i64;
    Ok(QueueReply {
        transactions: items,
        total,
    })
}
