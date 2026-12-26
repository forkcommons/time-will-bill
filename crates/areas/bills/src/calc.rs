//! The sums of a bill from its rows. All arithmetic is in `math` and `twb_taxes::math`.

use twb_core::rusqlite::params;
use twb_core::{Dec4, Reader, Result, Tx};

use crate::math::{self, PaymentStatus, Status};
use crate::store::{self, Invoice, Item};

/// Goods and expenses that the bill charges besides its lines, in print order.
pub struct Other {
    pub description: String,
    pub quantity: Dec4,
    pub unit_price: Dec4,
    pub amount: Dec4,
    /// `goods` or `expense`.
    pub kind: &'static str,
    pub id: i64,
}

/// The goods and then the expenses of a bill.
pub fn others(r: &Reader, inv: &Invoice) -> Result<Vec<Other>> {
    let d = inv.decimals();
    let mut out = Vec::new();
    let mut goods = twb_prices::goods::list(r, None, Some(inv.id), false)?;
    goods.sort_by_key(|g| g.id);
    for g in goods {
        out.push(Other {
            description: match g.description.as_deref().filter(|t| !t.trim().is_empty()) {
                Some(text) => format!("{}\n{text}", g.name),
                None => g.name.clone(),
            },
            quantity: g.quantity,
            unit_price: g.unit_price,
            amount: g.total_amount.round_to(d)?,
            kind: "goods",
            id: g.id,
        });
    }
    let mut q =
        r.prepare("SELECT id FROM expenses WHERE invoice_id = ?1 ORDER BY expense_date, id")?;
    let ids: Vec<i64> = q
        .query_map([inv.id], |x| x.get(0))?
        .collect::<twb_core::rusqlite::Result<_>>()?;
    for id in ids {
        let e = twb_expenses::store::get(r, id)?;
        let row = twb_expenses::invoice::items_row(&e)?;
        let amount = e.total_amount.round_to(d)?;
        out.push(Other {
            description: row.description,
            quantity: row.quantity,
            unit_price: amount,
            amount,
            kind: "expense",
            id,
        });
    }
    Ok(out)
}

/// The lines as the tax sees them, the goods and expenses last.
fn tax_lines_input(items: &[Item], others: &[Other], d: u32) -> Result<Vec<math::Line>> {
    let mut lines = Vec::with_capacity(items.len() + others.len());
    for item in items {
        lines.push(math::Line {
            net: math::line_amount(&item.math(), d)?,
            rate: item.tax_rate,
            tax2_applies: item.tax2_applies,
            category: item.vat_category.clone(),
        });
    }
    for other in others {
        lines.push(math::Line::new(other.amount));
    }
    Ok(lines)
}

fn work_out(inv: &Invoice, items: &[Item], others: &[Other]) -> Result<math::Totals> {
    let d = inv.decimals();
    math::totals(
        &tax_lines_input(items, others, d)?,
        &math::Rates {
            rate: inv.tax_rate,
            tax2_rate: inv.tax2_rate,
            compound: inv.tax2_compound,
            category: inv.vat_category.clone(),
        },
        math::Discount {
            percent: inv.discount_percent,
            amount: inv.discount_amount,
        },
        d,
    )
}

/// The sums of the bill as its rows say now. Writes nothing.
pub fn totals(r: &Reader, inv: &Invoice) -> Result<math::Totals> {
    work_out(inv, &store::items(r, inv.id)?, &others(r, inv)?)
}

/// Works out a bill again and stores the result. A draft takes the tax rule of its project or
/// client, and its sums follow its rows. A bill that left draft keeps its amounts: it never changes
/// silently; only its payment status and its overdue mark follow.
pub fn recalculate(tx: &Tx, id: i64) -> Result<Invoice> {
    let mut inv = store::get(tx, id)?;
    if inv.is_draft() {
        if let Some(rate) =
            twb_taxes::store::rule_rate(tx, inv.project_id, Some(inv.client_id), inv.issue_date)?
        {
            inv.tax_rate = rate;
        }
        let d = inv.decimals();
        let items = store::items(tx, id)?;
        for item in &items {
            let net = math::line_amount(&item.math(), d)?;
            if net != item.total_amount {
                tx.execute(
                    "UPDATE invoice_items SET total_amount = ?1 WHERE id = ?2",
                    params![net, item.id],
                )?;
            }
        }
        let t = work_out(&inv, &items, &others(tx, &inv)?)?;
        inv.subtotal = t.subtotal;
        inv.tax_amount = t.tax;
        inv.tax2_amount = t.tax2;
        inv.total_amount = t.total;
    }
    inv.payment_status = PaymentStatus::of(inv.amount_paid, inv.total_amount)
        .name()
        .to_owned();
    if inv.status() == Status::Sent && inv.due_date < tx.today()? {
        inv.status = Status::Overdue.name().to_owned();
    }
    inv.updated_at = tx.now();
    tx.execute(
        "UPDATE invoices SET tax_rate = ?1, subtotal = ?2, tax_amount = ?3, tax2_amount = ?4,
           total_amount = ?5, payment_status = ?6, status = ?7, updated_at = ?8 WHERE id = ?9",
        params![
            inv.tax_rate,
            inv.subtotal,
            inv.tax_amount,
            inv.tax2_amount,
            inv.total_amount,
            inv.payment_status,
            inv.status,
            inv.updated_at,
            id
        ],
    )?;
    Ok(inv)
}

/// Money of the credit notes of a bill (every one, also a draft, as the old program).
pub fn credited(r: &Reader, id: i64) -> Result<Dec4> {
    let mut q = r.prepare(
        "SELECT coalesce(total_amount, amount, 0) FROM credit_notes WHERE invoice_id = ?1",
    )?;
    let values: Vec<Dec4> = q
        .query_map([id], |x| x.get(0))?
        .collect::<twb_core::rusqlite::Result<_>>()?;
    Dec4::sum(values)
}

/// Total and late fees, less money received and credit notes.
pub fn open_amount(r: &Reader, inv: &Invoice) -> Result<Dec4> {
    math::open_amount(
        inv.total_amount,
        inv.late_fee_amount,
        inv.amount_paid,
        credited(r, inv.id)?,
    )
}
