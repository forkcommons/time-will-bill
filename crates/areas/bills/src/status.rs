//! The one way a bill changes its status. Every path that sends, pays, cancels, writes off or
//! deletes a bill comes through here, so the gates (approval, payments) cannot be walked round.

use serde::Deserialize;
use ts_rs::TS;
use twb_core::rusqlite::{OptionalExtension, params};
use twb_core::{Change, Date, Dec4, Error, Reader, Result, Tx};
use twb_entities::numbering;

use crate::math::{self, Status};
use crate::store::{self, Invoice};

/// What can come with a status change.
#[derive(Debug, Clone, Default, Deserialize, TS)]
#[serde(default)]
pub struct StatusChange {
    pub new_status: String,
    /// The number the person saw, when issuing from a series.
    pub expected_number: Option<String>,
    /// The printed number the person agreed to issue although the client already has it.
    pub confirm_duplicate_printed_number: Option<String>,
    pub payment_date: Option<Date>,
    pub payment_method: Option<String>,
    pub payment_reference: Option<String>,
}

/// Money was received on the bill.
pub fn has_payments(r: &Reader, inv: &Invoice) -> Result<bool> {
    Ok(!math::may_cancel(
        Status::Sent,
        inv.amount_paid,
        r.query_row(
            "SELECT EXISTS (SELECT 1 FROM payments WHERE invoice_id = ?1
               AND coalesce(status, 'completed') = 'completed')",
            [inv.id],
            |x| x.get(0),
        )?,
    ))
}

/// Why the bill may not leave draft or be sent: an approval that is asked for and not given.
pub fn approval_block(r: &Reader, invoice: i64) -> Result<Option<&'static str>> {
    let latest: Option<String> = r
        .query_row(
            "SELECT status FROM invoice_approvals WHERE invoice_id = ?1 ORDER BY id DESC LIMIT 1",
            [invoice],
            |x| x.get(0),
        )
        .optional()?;
    Ok(match latest.as_deref() {
        Some("pending") => Some("This invoice is waiting for approval and cannot be sent yet."),
        Some("rejected") => Some(
            "The approval of this invoice was rejected. Request approval again before sending.",
        ),
        _ => None,
    })
}

pub fn check_approved(r: &Reader, invoice: i64) -> Result<()> {
    match approval_block(r, invoice)? {
        Some(text) => Err(Error::conflict(text).with("reason", "approval_required")),
        None => Ok(()),
    }
}

/// Freezes the design of a bill that leaves draft (through the design area's hook, when it is
/// in the program). Safe to call more than once.
fn freeze_design(tx: &Tx, id: i64) -> Result<()> {
    let Some(hook) = tx.registry().bill_print().cloned() else {
        return Ok(());
    };
    if let Some((reference, version_id)) = (hook.freeze)(tx, id)? {
        tx.execute(
            "UPDATE invoices SET pdf_template_ref = ?1, pdf_template_version_id = ?2 WHERE id = ?3",
            params![reference, version_id, id],
        )?;
    }
    Ok(())
}

/// The DRAFT- placeholder or the given number becomes the bill's own number.
fn give_number(tx: &Tx, inv: &mut Invoice, change: &StatusChange, new: Status) -> Result<()> {
    if change
        .expected_number
        .as_deref()
        .is_some_and(|n| !n.trim().is_empty())
        || change.confirm_duplicate_printed_number.is_some()
        || inv.billing_entity_id.is_some()
        || numbering::is_draft_placeholder(&inv.invoice_number)
    {
        let mut number = crate::create::number_of(inv);
        number.status = new.name().into();
        number.expected_number = change
            .expected_number
            .clone()
            .filter(|n| !n.trim().is_empty());
        numbering::set_confirmed_repeat(
            &mut number,
            change.confirm_duplicate_printed_number.as_deref(),
        );
        let kind = numbering::leaving_draft(new.name(), &number.invoice_number, false, true);
        if let Some(kind) = kind {
            let given = numbering::allocate_for_invoice(tx, &mut number, kind)?.map_err(|e| {
                Error::conflict(e.text())
                    .with("reason", e.code())
                    .with("number_error", e.payload())
            })?;
            inv.invoice_number = number.invoice_number;
            inv.printed_number = number.printed_number;
            inv.number_series_id = number.number_series_id;
            if let Some(result) = given
                && result.repeated.is_some()
            {
                tx.log(
                    Change::updated("invoice", inv.id, &inv.invoice_number)
                        .describe("Issued with a printed number the client already has"),
                )?;
            }
        }
        // A placeholder that no series numbers (the module was switched off).
        if numbering::is_draft_placeholder(&inv.invoice_number) {
            inv.invoice_number = crate::numbering::next(tx)?;
            if !inv.printed_number_edited {
                inv.printed_number = None;
            }
        }
    }
    tx.execute(
        "UPDATE invoices SET invoice_number = ?1, printed_number = ?2, number_series_id = ?3 WHERE id = ?4",
        params![inv.invoice_number, inv.printed_number, inv.number_series_id, inv.id],
    )?;
    Ok(())
}

/// Marks the hours on the lines of an issued bill as paid with its number.
pub(crate) fn mark_hours(tx: &Tx, inv: &Invoice) -> Result<usize> {
    let ids: Vec<i64> = {
        let mut q = tx.prepare(
            "SELECT time_entry_id FROM invoice_time_links WHERE invoice_id = ?1
               AND released_at IS NULL AND invoice_item_id IS NOT NULL ORDER BY id",
        )?;
        let rows = q.query_map([inv.id], |x| x.get(0))?;
        rows.collect::<twb_core::rusqlite::Result<_>>()?
    };
    twb_time::billing::mark_paid(tx, &inv.invoice_number, &ids)
}

/// Changes the status of a bill and does what goes with it.
pub fn set(tx: &Tx, id: i64, change: &StatusChange) -> Result<Invoice> {
    Ok(set_with_warnings(tx, id, change)?.0)
}

/// Changes the status of a bill and does what goes with it, and returns what the caller should
/// tell the person (stock that could not be reserved or reduced).
pub fn set_with_warnings(
    tx: &Tx,
    id: i64,
    change: &StatusChange,
) -> Result<(Invoice, Vec<String>)> {
    let mut inv = store::get(tx, id)?;
    let before = inv.clone();
    let new = Status::parse(change.new_status.trim())
        .ok_or_else(|| Error::field("new_status", "Unknown status."))?;
    let old = inv.status();
    if new == old {
        return Ok((inv, Vec::new()));
    }
    if matches!(new, Status::Draft | Status::Issued) && old != Status::Draft {
        return Err(
            Error::conflict("Cannot revert finalized invoice").with("reason", "cannot_revert")
        );
    }
    if new == Status::WrittenOff {
        return Err(Error::field(
            "new_status",
            "Write the invoice off with a date and a reason.",
        ));
    }
    if !old.may_become(new) {
        return Err(
            Error::conflict("Invalid status transition").with("reason", "invalid_transition")
        );
    }
    if new == Status::Cancelled && has_payments(tx, &inv)? {
        return Err(Error::conflict(
            "Money was received on this invoice. Correct it with a credit note instead.",
        )
        .with("reason", "has_payments"));
    }
    if new != Status::Cancelled {
        check_approved(tx, id)?;
    }
    let issuing = old == Status::Draft && new != Status::Cancelled;
    if issuing {
        give_number(tx, &mut inv, change, new)?;
    }
    if old == Status::Draft {
        // The buyer's details as they are on the day the bill leaves draft.
        tx.execute(
            "UPDATE invoices SET (client_name, client_email, client_address) =
               (SELECT name, email, address FROM clients WHERE clients.id = invoices.client_id)
             WHERE id = ?1",
            [id],
        )?;
        freeze_design(tx, id)?;
    }
    let now = tx.now();
    tx.execute(
        "UPDATE invoices SET status = ?1, updated_at = ?2 WHERE id = ?3",
        params![new.name(), now, id],
    )?;
    if new == Status::Cancelled {
        crate::hours::release_time(tx, id, &format!("invoice cancelled (was {})", old.name()))?;
        twb_stock::reservations::cancel_invoice_reservations(tx, id)?;
    } else {
        inv.status = new.name().into();
        mark_hours(tx, &inv)?;
    }
    if new == Status::Paid && !matches!(inv.payment_status.as_str(), "fully_paid" | "overpaid") {
        let day = match change.payment_date {
            Some(d) => d,
            None => tx.today()?,
        };
        tx.execute(
            "UPDATE invoices SET amount_paid = total_amount, payment_status = 'fully_paid',
               payment_date = coalesce(payment_date, ?1), payment_method = coalesce(?2, payment_method),
               payment_reference = coalesce(?3, payment_reference) WHERE id = ?4",
            params![day, change.payment_method, change.payment_reference, id],
        )?;
    }
    // Stock: reserved lines are kept, and stock goes down when the office says so for sent or paid.
    let mut warnings = Vec::new();
    let reduce = (new == Status::Sent
        && old != Status::Sent
        && tx.setting::<bool>("inventory_reduce_on_invoice_sent")?)
        || (new == Status::Paid
            && old != Status::Paid
            && tx.setting::<bool>("inventory_reduce_on_invoice_paid")?);
    if reduce {
        let actor = tx.actor().user_id;
        warnings.extend(twb_stock::reservations::ensure_invoice_reservations(
            tx, id, actor,
        )?);
        warnings.extend(twb_stock::reservations::reduce_for_invoice(tx, id, actor)?);
    }
    let inv = store::get(tx, id)?;
    tx.log(
        Change::updated("invoice", id, &inv.invoice_number)
            .before(&before)
            .after(&inv),
    )?;
    let event = match new {
        Status::Sent => "invoice.sent",
        Status::Paid => "invoice.paid",
        _ => "invoice.updated",
    };
    store::announce(tx, event, &inv)?;
    if issuing {
        // The copy of what went out.
        crate::sent::keep(tx, &inv, new.name())?;
    }
    Ok((inv, warnings))
}

/// The money on a bill changed. `paid` is the amount paid now (`None`: the sum of the bill's
/// completed payments); the payment status follows. A settled bill becomes paid (a draft gets its
/// number and its hours are billed, past the approval gate); a paid bill no longer settled is sent
/// again. `cancel_reason`: a full credit note cancels the bill, even when it was paid. The caller
/// writes the events of its own action.
pub fn settle(
    tx: &Tx,
    id: i64,
    paid: Option<Dec4>,
    cancel_reason: Option<&str>,
) -> Result<Invoice> {
    let before = store::get(tx, id)?;
    let old = before.status();
    let total_paid = match paid {
        Some(value) => value,
        None => tx.query_row(
            "SELECT coalesce(sum(amount), 0) FROM payments WHERE invoice_id = ?1
               AND coalesce(status, 'completed') = 'completed'",
            [id],
            |x| x.get::<_, Dec4>(0),
        )?,
    };
    let state = math::PaymentStatus::of(total_paid, before.total_amount);
    let now = tx.now();
    tx.execute(
        "UPDATE invoices SET amount_paid = ?1, payment_status = ?2, updated_at = ?3 WHERE id = ?4",
        params![total_paid, state.name(), now, id],
    )?;
    if let Some(reason) = cancel_reason {
        if old != Status::Cancelled {
            if old == Status::Draft {
                freeze_design(tx, id)?;
            }
            tx.execute(
                "UPDATE invoices SET status = 'cancelled', cancel_reason = ?1, updated_at = ?2 WHERE id = ?3",
                params![reason, now, id],
            )?;
            crate::hours::release_time(tx, id, "invoice cancelled by a credit note")?;
            twb_stock::reservations::cancel_invoice_reservations(tx, id)?;
        }
        let inv = store::get(tx, id)?;
        tx.log(
            Change::updated("invoice", id, &inv.invoice_number)
                .before(&before)
                .after(&inv),
        )?;
        return Ok(inv);
    }
    let mut inv = before.clone();
    inv.amount_paid = total_paid;
    inv.payment_status = state.name().to_owned();
    let target = math::status_after_payment(old, state);
    if target != old {
        if target == Status::Paid {
            // The approval gate holds: a bill asked for approval and not given cannot go out.
            check_approved(tx, id)?;
            if old == Status::Draft {
                give_number(
                    tx,
                    &mut inv,
                    &StatusChange {
                        new_status: "paid".into(),
                        ..Default::default()
                    },
                    Status::Paid,
                )?;
                // The buyer's details as they are on the day the bill leaves draft.
                tx.execute(
                    "UPDATE invoices SET (client_name, client_email, client_address) =
                       (SELECT name, email, address FROM clients WHERE clients.id = invoices.client_id)
                     WHERE id = ?1",
                    [id],
                )?;
                freeze_design(tx, id)?;
            }
            tx.execute(
                "UPDATE invoices SET status = 'paid', updated_at = ?1 WHERE id = ?2",
                params![now, id],
            )?;
            inv.status = "paid".into();
            mark_hours(tx, &inv)?;
            if tx.setting::<bool>("inventory_reduce_on_invoice_paid")? {
                let actor = tx.actor().user_id;
                twb_stock::reservations::ensure_invoice_reservations(tx, id, actor)?;
                twb_stock::reservations::reduce_for_invoice(tx, id, actor)?;
            }
        } else {
            tx.execute(
                "UPDATE invoices SET status = ?1, updated_at = ?2 WHERE id = ?3",
                params![target.name(), now, id],
            )?;
        }
    }
    let updated = store::get(tx, id)?;
    if updated.amount_paid != before.amount_paid
        || updated.payment_status != before.payment_status
        || updated.status != before.status
    {
        tx.log(
            Change::updated("invoice", id, &updated.invoice_number)
                .before(&before)
                .after(&updated),
        )?;
    }
    Ok(updated)
}

/// Money was received on a cancelled or written-off bill (a gateway confirmation that arrived
/// late): the paid amount and payment status follow the completed payments, and the bill keeps
/// its status. Nothing to pay stays zero for such a bill (`math::owed`).
pub fn settle_closed(tx: &Tx, id: i64) -> Result<Invoice> {
    let before = store::get(tx, id)?;
    let total_paid = tx.query_row(
        "SELECT coalesce(sum(amount), 0) FROM payments WHERE invoice_id = ?1
           AND coalesce(status, 'completed') = 'completed'",
        [id],
        |x| x.get::<_, Dec4>(0),
    )?;
    let state = math::PaymentStatus::of(total_paid, before.total_amount);
    let now = tx.now();
    tx.execute(
        "UPDATE invoices SET amount_paid = ?1, payment_status = ?2, updated_at = ?3 WHERE id = ?4",
        params![total_paid, state.name(), now, id],
    )?;
    let after = store::get(tx, id)?;
    if after.amount_paid != before.amount_paid || after.payment_status != before.payment_status {
        tx.log(
            Change::updated("invoice", id, &after.invoice_number)
                .before(&before)
                .after(&after),
        )?;
    }
    Ok(after)
}

/// Writes a bill off: it is not owed any more. It can be undone.
pub fn write_off(tx: &Tx, id: i64, date: Option<Date>, reason: &str) -> Result<Invoice> {
    let before = store::get(tx, id)?;
    let old = before.status();
    if old == Status::WrittenOff {
        return Err(Error::conflict("This invoice is already written off."));
    }
    if !old.may_become(Status::WrittenOff) {
        return Err(Error::conflict(
            "Only an issued invoice that is not paid can be written off.",
        ));
    }
    let reason = reason.trim();
    if reason.is_empty() {
        return Err(Error::field("reason", "Enter a reason."));
    }
    let date = match date {
        Some(d) => d,
        None => tx.today()?,
    };
    if date < before.issue_date {
        return Err(Error::field("date", "The date is before the issue date."));
    }
    tx.execute(
        "UPDATE invoices SET status = 'written_off', written_off_date = ?1, written_off_reason = ?2,
           written_off_from = ?3, updated_at = ?4 WHERE id = ?5",
        params![
            date,
            reason.chars().take(500).collect::<String>(),
            old.name(),
            tx.now(),
            id
        ],
    )?;
    let inv = store::get(tx, id)?;
    tx.log(
        Change::updated("invoice", id, &inv.invoice_number)
            .describe("Written off")
            .before(&before)
            .after(&inv),
    )?;
    store::announce(tx, "invoice.updated", &inv)?;
    Ok(inv)
}

/// Takes a write-off back: the bill is owed again.
pub fn undo_write_off(tx: &Tx, id: i64) -> Result<Invoice> {
    let before = store::get(tx, id)?;
    if before.status() != Status::WrittenOff {
        return Err(Error::conflict("This invoice is not written off."));
    }
    tx.execute(
        "UPDATE invoices SET status = coalesce(written_off_from, 'sent'), written_off_date = NULL,
           written_off_reason = NULL, written_off_from = NULL, updated_at = ?1 WHERE id = ?2",
        params![tx.now(), id],
    )?;
    let inv = crate::calc::recalculate(tx, id)?;
    tx.log(
        Change::updated("invoice", id, &inv.invoice_number)
            .describe("Write-off undone")
            .before(&before)
            .after(&inv),
    )?;
    store::announce(tx, "invoice.updated", &inv)?;
    Ok(inv)
}

/// Deletes a draft: everything on it is free again. A bill that left draft is cancelled instead.
/// Returns what to tell the person when the number leaves a gap.
pub fn delete(tx: &Tx, id: i64) -> Result<Option<String>> {
    let inv = store::get(tx, id)?;
    if !inv.is_draft() {
        return Err(
            Error::conflict("Only a draft can be deleted. Cancel this invoice instead.")
                .with("reason", "not_a_draft"),
        );
    }
    if has_payments(tx, &inv)? {
        return Err(
            Error::conflict("Money was received on this invoice. It cannot be deleted.")
                .with("reason", "has_payments"),
        );
    }
    let gap = numbering::gap_warning(tx, &crate::create::number_of(&inv))?.map(|number| {
        format!("{number} will become a gap: later invoices of the series skipped it.")
    });
    crate::hours::release_time(tx, id, "invoice deleted")?;
    twb_stock::reservations::cancel_invoice_reservations(tx, id)?;
    // What belongs to the bill alone goes with it. A payment or credit note on it keeps it.
    for table in [
        "invoice_items",
        "invoice_emails",
        "invoice_approvals",
        "invoice_images",
    ] {
        tx.execute(&format!("DELETE FROM {table} WHERE invoice_id = ?1"), [id])?;
    }
    tx.execute("DELETE FROM invoices WHERE id = ?1", [id])?;
    tx.log(Change::deleted("invoice", id, &inv.invoice_number).before(&inv))?;
    store::announce(tx, "invoice.deleted", &inv)?;
    Ok(gap)
}

/// The daily job: an issued or sent bill past its due day, not fully paid, is overdue.
pub fn mark_overdue(tx: &Tx) -> Result<usize> {
    let ids: Vec<i64> = {
        let mut q = tx.prepare(
            "SELECT id FROM invoices WHERE due_date < ?1 AND status IN ('sent', 'issued')
               AND coalesce(payment_status, 'unpaid') <> 'fully_paid'",
        )?;
        q.query_map([tx.today()?], |x| x.get(0))?
            .collect::<twb_core::rusqlite::Result<_>>()?
    };
    for id in &ids {
        tx.execute(
            "UPDATE invoices SET status = 'overdue', updated_at = ?1 WHERE id = ?2",
            params![tx.now(), id],
        )?;
        store::announce(tx, "invoice.overdue", &store::get(tx, *id)?)?;
    }
    Ok(ids.len())
}
