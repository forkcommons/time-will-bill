//! What the screens and doors show: the list with its sums, one bill with everything on it, and the
//! exports.

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use twb_core::rusqlite::OptionalExtension;
use twb_core::table::{Cell, Column, Table};
use twb_core::{Date, Dec4, Filter, ListQuery, ListSpec, Page, Reader, Result, User, list};

use crate::math::{self, Status};
use crate::store::{self, Invoice, Item};
use crate::{approve, calc, send, sent};

#[derive(Debug, Clone, Serialize, TS)]
pub struct Row {
    pub id: i64,
    pub invoice_number: String,
    pub printed_number: Option<String>,
    pub client_id: i64,
    pub client_name: String,
    pub project_id: Option<i64>,
    pub project_name: Option<String>,
    pub issue_date: Date,
    pub due_date: Date,
    pub status: String,
    pub payment_status: String,
    pub currency_code: String,
    pub total_amount: Dec4,
    pub amount_paid: Dec4,
    pub outstanding: Dec4,
    pub overpaid_amount: Dec4,
    pub is_overdue: bool,
    pub days_overdue: i64,
}

#[derive(Debug, Clone, Default, Deserialize, TS)]
#[serde(default)]
pub struct ListFilter {
    pub status: Option<String>,
    pub payment_status: Option<String>,
    pub client_id: Option<i64>,
    pub project_id: Option<i64>,
    pub search: Option<String>,
}

const SPEC: ListSpec = ListSpec {
    select: "i.id, i.invoice_number, i.printed_number, i.client_id, i.client_name, i.project_id,
        p.name, i.issue_date, i.due_date, i.status, coalesce(i.payment_status, 'unpaid'), i.currency_code,
        coalesce(i.total_amount, 0), coalesce(i.amount_paid, 0), coalesce(i.late_fee_amount, 0),
        coalesce((SELECT sum(coalesce(c.total_amount, c.amount, 0)) FROM credit_notes c WHERE c.invoice_id = i.id), 0)",
    from: "invoices i LEFT JOIN projects p ON p.id = i.project_id LEFT JOIN clients c ON c.id = i.client_id",
    sort: &[
        ("number", "i.invoice_number"),
        ("client", "i.client_name"),
        ("issued", "i.issue_date"),
        ("due", "i.due_date"),
        ("status", "i.status"),
        ("created", "i.created_at"),
    ],
    price_sort: &[("total", "i.total_amount")],
    cost_sort: &[],
    default_sort: "-created",
    search: &[
        "i.invoice_number",
        "i.printed_number",
        "i.client_name",
        "c.name",
    ],
};

/// The bills a person sees: an admin all, everybody else their own.
fn scope(user: &User, filter: &mut Filter, asked: &ListFilter) {
    if !user.is_admin {
        filter.bind("i.created_by = ?", user.id);
    }
    if let Some(status) = asked.status.as_deref().filter(|s| !s.is_empty()) {
        let status = if status == "void" {
            "cancelled"
        } else {
            status
        };
        filter.bind("i.status = ?", status.to_owned());
    }
    if let Some(p) = asked.payment_status.as_deref().filter(|s| !s.is_empty()) {
        filter.bind("coalesce(i.payment_status, 'unpaid') = ?", p.to_owned());
    }
    if let Some(id) = asked.client_id {
        filter.bind("i.client_id = ?", id);
    }
    if let Some(id) = asked.project_id {
        filter.bind("i.project_id = ?", id);
    }
}

fn amounts(
    status: &str,
    total: Dec4,
    late: Dec4,
    paid: Dec4,
    credited: Dec4,
) -> Result<(Dec4, Dec4)> {
    let status = Status::parse(status).unwrap_or(Status::Draft);
    let open = math::open_amount(total, late, paid, credited)?;
    Ok((
        math::owed(status, open, paid),
        math::overpaid(status, open, paid),
    ))
}

pub fn page(r: &Reader, user: &User, query: &ListQuery, asked: &ListFilter) -> Result<Page<Row>> {
    let mut query = query.clone();
    if query.q.is_none() {
        query.q = asked.search.clone();
    }
    let mut filter = Filter::new();
    scope(user, &mut filter, asked);
    let today = r.today()?;
    let mut failed = None;
    let page = list(r, user, &SPEC, &query, filter, |x| {
        let status: String = x.get(9)?;
        let due: Date = x.get(8)?;
        let payment: String = x.get(10)?;
        let total: Dec4 = x.get(12)?;
        let paid: Dec4 = x.get(13)?;
        let (open, overpaid) = amounts(&status, total, x.get(14)?, paid, x.get(15)?)
            .map_err(|e| failed = Some(e))
            .unwrap_or((Dec4::ZERO, Dec4::ZERO));
        let overdue = matches!(status.as_str(), "issued" | "sent" | "overdue")
            && payment != "fully_paid"
            && due < today;
        Ok(Row {
            id: x.get(0)?,
            invoice_number: x.get(1)?,
            printed_number: x.get(2)?,
            client_id: x.get(3)?,
            client_name: x.get(4)?,
            project_id: x.get(5)?,
            project_name: x.get(6)?,
            issue_date: x.get(7)?,
            due_date: due,
            status,
            payment_status: payment,
            currency_code: x.get(11)?,
            total_amount: total,
            amount_paid: paid,
            outstanding: open,
            overpaid_amount: overpaid,
            is_overdue: overdue,
            days_overdue: if overdue { today.days_since(due) } else { 0 },
        })
    })?;
    match failed {
        Some(e) => Err(e),
        None => Ok(page),
    }
}

/// The sums above the list, one set per currency: money of two currencies is never added.
#[derive(Debug, Clone, Default, Serialize, TS)]
pub struct Summary {
    pub currency_code: String,
    pub total_invoices: i64,
    pub total_amount: Dec4,
    pub paid_amount: Dec4,
    pub fully_paid_amount: Dec4,
    pub partially_paid_amount: Dec4,
    pub overdue_amount: Dec4,
    pub outstanding_amount: Dec4,
    pub overpaid_amount: Dec4,
}

pub fn summary(r: &Reader, user: &User) -> Result<Vec<Summary>> {
    let mut q = r.prepare(
        "SELECT currency_code, status, coalesce(payment_status, 'unpaid'), coalesce(total_amount, 0),
           coalesce(amount_paid, 0), coalesce(late_fee_amount, 0),
           coalesce((SELECT sum(coalesce(c.total_amount, c.amount, 0)) FROM credit_notes c
                      WHERE c.invoice_id = i.id), 0), due_date
         FROM invoices i WHERE ?1 OR created_by = ?2",
    )?;
    let today = r.today()?;
    let mut out = std::collections::BTreeMap::<String, Summary>::new();
    let mut rows = q.query(twb_core::rusqlite::params![user.is_admin, user.id])?;
    while let Some(x) = rows.next()? {
        let code: String = x.get(0)?;
        let status: String = x.get(1)?;
        let payment: String = x.get(2)?;
        let total: Dec4 = x.get(3)?;
        let paid: Dec4 = x.get(4)?;
        let (open, overpaid) = amounts(&status, total, x.get(5)?, paid, x.get(6)?)?;
        let due: Date = x.get(7)?;
        let s = out.entry(code.clone()).or_insert_with(|| Summary {
            currency_code: code,
            ..Summary::default()
        });
        s.total_invoices += 1;
        // Cancelled and written off bills are not money to come.
        if matches!(status.as_str(), "cancelled" | "written_off") {
            s.paid_amount = s.paid_amount.add(paid)?;
            continue;
        }
        s.total_amount = s.total_amount.add(total)?;
        s.paid_amount = s.paid_amount.add(paid)?;
        match payment.as_str() {
            "fully_paid" => s.fully_paid_amount = s.fully_paid_amount.add(total)?,
            "partially_paid" => s.partially_paid_amount = s.partially_paid_amount.add(paid)?,
            _ => {}
        }
        s.outstanding_amount = s.outstanding_amount.add(open)?;
        s.overpaid_amount = s.overpaid_amount.add(overpaid)?;
        let late =
            status == "overdue" || (matches!(status.as_str(), "issued" | "sent") && due < today);
        if late {
            s.overdue_amount = s.overdue_amount.add(open)?;
        }
    }
    Ok(out.into_values().collect())
}

/// A line as shown, with what hangs on it.
#[derive(Debug, Clone, Serialize, TS)]
pub struct LineView {
    #[serde(flatten)]
    #[ts(flatten)]
    pub item: Item,
    pub entries: Vec<crate::hours::BillEntry>,
    pub cost_ids: Vec<i64>,
    /// What the warehouse of the line has of its stock item, on hand less reserved.
    pub stock_left: Option<Dec4>,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct OtherLine {
    pub kind: &'static str,
    pub id: i64,
    pub description: String,
    pub quantity: Dec4,
    pub unit_price: Dec4,
    pub total_amount: Dec4,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct TaxRowView {
    /// `first` or `second`.
    pub kind: &'static str,
    pub tax_rate: Dec4,
    pub compound: bool,
    pub tax_amount: Dec4,
}

/// One bill with everything the page shows.
#[derive(Debug, Clone, Serialize, TS)]
pub struct Detail {
    #[serde(flatten)]
    #[ts(flatten)]
    pub invoice: Invoice,
    pub project_name: Option<String>,
    pub items: Vec<LineView>,
    pub other_lines: Vec<OtherLine>,
    /// The project costs this bill bills, oldest first.
    pub costs: Vec<twb_prices::projectcosts::ProjectCost>,
    /// The expenses this bill bills, oldest first.
    pub expenses: Vec<twb_expenses::store::Expense>,
    /// The goods of this bill (its own and those moved from its projects), by id.
    pub goods: Vec<twb_prices::goods::Good>,
    pub tax_lines: Vec<TaxRowView>,
    pub outstanding: Dec4,
    pub overpaid_amount: Dec4,
    pub is_overdue: bool,
    pub days_overdue: i64,
    pub approval: Option<approve::Approval>,
    pub approval_block: Option<&'static str>,
    pub link: Option<send::Link>,
    pub emails: Vec<send::SentMail>,
    pub sent_copies: Vec<sent::SentCopy>,
    /// The new draft that replaced this cancelled bill.
    pub reissued_as_id: Option<i64>,
    pub warnings: Vec<String>,
}

pub fn tax_rows(r: &Reader, inv: &Invoice) -> Result<Vec<TaxRowView>> {
    let d = inv.decimals();
    let mut totals = calc::totals(r, inv)?;
    // As the old `tax_lines()`, the printed first-tax rows add up to the tax stored on the bill, even
    // when its rows changed after it left draft (a cancelled bill gives its expenses back). The
    // difference goes to the first-tax group with the largest tax.
    let first_total = inv.tax_amount.sub(inv.tax2_amount)?.round_to(d)?;
    let firsts: Vec<usize> = totals
        .tax_lines
        .iter()
        .enumerate()
        .filter(|(_, line)| line.kind == twb_taxes::math::Kind::First)
        .map(|(index, _)| index)
        .collect();
    if firsts.is_empty() {
        if !first_total.is_zero() {
            let category = inv
                .vat_category
                .as_deref()
                .map(str::trim)
                .filter(|c| !c.is_empty())
                .unwrap_or("S")
                .to_uppercase();
            totals.tax_lines.push(twb_taxes::math::TaxLine {
                kind: twb_taxes::math::Kind::First,
                category,
                rate: inv.tax_rate,
                compound: false,
                taxable: Dec4::ZERO,
                amount: first_total,
            });
        }
    } else {
        let mut sum = Dec4::ZERO;
        let mut largest = firsts[0];
        let mut largest_weight = -1i128;
        for &index in &firsts {
            let line = &totals.tax_lines[index];
            sum = sum.add(line.amount)?;
            let weight = i128::from(line.taxable.raw())
                .saturating_mul(i128::from(line.rate.raw()))
                .abs();
            if weight > largest_weight {
                largest_weight = weight;
                largest = index;
            }
        }
        let difference = first_total.sub(sum)?;
        if !difference.is_zero() {
            totals.tax_lines[largest].amount = totals.tax_lines[largest].amount.add(difference)?;
        }
    }
    if let Some(second) = totals
        .tax_lines
        .iter_mut()
        .find(|line| line.kind == twb_taxes::math::Kind::Second)
    {
        second.amount = inv.tax2_amount.round_to(d)?;
    } else if inv.tax2_rate.is_some() || !inv.tax2_amount.is_zero() {
        totals.tax_lines.push(twb_taxes::math::TaxLine {
            kind: twb_taxes::math::Kind::Second,
            category: String::new(),
            rate: inv.tax2_rate.unwrap_or(Dec4::ZERO),
            compound: inv.tax2_compound,
            taxable: Dec4::ZERO,
            amount: inv.tax2_amount.round_to(d)?,
        });
    }
    Ok(
        twb_taxes::math::printed_rows(&totals.tax_lines, inv.tax_rate)?
            .into_iter()
            .map(|row| TaxRowView {
                kind: if row.kind == twb_taxes::math::Kind::Second {
                    "second"
                } else {
                    "first"
                },
                tax_rate: row.rate,
                compound: row.compound,
                tax_amount: row.amount,
            })
            .collect(),
    )
}

pub fn lines(r: &Reader, invoice: i64) -> Result<Vec<LineView>> {
    let costs = twb_prices::costlines::by_line(r, invoice)?;
    let mut out = Vec::new();
    for item in store::items(r, invoice)? {
        let entries = crate::hours::line_entries(r, item.id)?;
        let cost_ids = costs
            .get(&item.id)
            .map(|c| c.iter().map(|c| c.id).collect())
            .unwrap_or_default();
        let stock_left =
            twb_stock::reservations::stock_left(r, item.stock_item_id, item.warehouse_id)?;
        out.push(LineView {
            item,
            entries,
            cost_ids,
            stock_left,
        });
    }
    Ok(out)
}

pub fn detail(r: &Reader, id: i64) -> Result<Detail> {
    let inv = store::get(r, id)?;
    let today = r.today()?;
    let overdue = math::is_overdue(inv.status(), inv.due_date, today);
    let raw_open = calc::open_amount(r, &inv)?;
    let open = math::owed(inv.status(), raw_open, inv.amount_paid);
    let overpaid_amount = math::overpaid(inv.status(), raw_open, inv.amount_paid);
    let project_name = match inv.project_id {
        Some(p) => r
            .query_row("SELECT name FROM projects WHERE id = ?1", [p], |x| x.get(0))
            .optional()?,
        None => None,
    };
    let other_lines = calc::others(r, &inv)?
        .into_iter()
        .map(|o| OtherLine {
            kind: o.kind,
            id: o.id,
            description: o.description,
            quantity: o.quantity,
            unit_price: o.unit_price,
            total_amount: o.amount,
        })
        .collect();
    let reissued_as_id = r.query_row(
        "SELECT max(id) FROM invoices WHERE reissue_of_id = ?1",
        [id],
        |x| x.get(0),
    )?;
    let cost_ids: Vec<i64> = {
        let mut q =
            r.prepare("SELECT id FROM project_costs WHERE invoice_id = ?1 ORDER BY cost_date, id")?;
        let rows = q.query_map([id], |x| x.get(0))?;
        rows.collect::<twb_core::rusqlite::Result<_>>()?
    };
    let mut costs = Vec::new();
    for cost in cost_ids {
        costs.push(twb_prices::projectcosts::get(r, cost)?);
    }
    let expense_ids: Vec<i64> = {
        let mut q =
            r.prepare("SELECT id FROM expenses WHERE invoice_id = ?1 ORDER BY expense_date, id")?;
        let rows = q.query_map([id], |x| x.get(0))?;
        rows.collect::<twb_core::rusqlite::Result<_>>()?
    };
    let mut expenses = Vec::new();
    for expense in expense_ids {
        expenses.push(twb_expenses::store::get(r, expense)?);
    }
    let goods = twb_prices::goods::list(r, None, Some(id), false)?;
    Ok(Detail {
        project_name,
        items: lines(r, id)?,
        other_lines,
        costs,
        expenses,
        goods,
        tax_lines: tax_rows(r, &inv)?,
        outstanding: open,
        overpaid_amount,
        is_overdue: overdue,
        days_overdue: if overdue {
            today.days_since(inv.due_date)
        } else {
            0
        },
        approval: approve::of_invoice(r, id)?,
        approval_block: crate::status::approval_block(r, id)?,
        link: send::active_link(r, id)?,
        emails: send::history(r, id)?,
        sent_copies: sent::list(r, id)?,
        reissued_as_id,
        warnings: Vec::new(),
        invoice: inv,
    })
}

/// What a client reads on the private link: the bill and nothing of the office.
#[derive(Debug, Clone, Serialize, TS)]
pub struct PublicBill {
    pub number: String,
    pub client_name: String,
    pub company_name: String,
    pub issue_date: Date,
    pub due_date: Date,
    pub status: String,
    pub currency_code: String,
    pub subtotal: Dec4,
    pub tax_lines: Vec<TaxRowView>,
    pub total_amount: Dec4,
    pub amount_paid: Dec4,
    pub outstanding: Dec4,
    pub overpaid_amount: Dec4,
    pub lines: Vec<PublicLine>,
    pub notes: Option<String>,
    pub terms: Option<String>,
    pub payment_details: Option<String>,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct PublicLine {
    pub description: String,
    pub quantity: Dec4,
    pub unit_price: Dec4,
    pub total_amount: Dec4,
}

/// True when the bill shows a payment of its online checkout. When the bill has checkout
/// sessions, the newest one must be booked (`paid`) and the bill must show money received; an
/// older payment of the bill alone does not count. A bill with no checkout session keeps the
/// simple rule: it shows money received or is paid.
pub fn checkout_payment_booked(r: &Reader, inv: &Invoice) -> Result<bool> {
    let shown = inv.amount_paid > Dec4::ZERO || inv.status == "paid";
    if !shown {
        return Ok(false);
    }
    let has_sessions: bool = r.query_row(
        "SELECT EXISTS (SELECT 1 FROM onlinepay_checkout_sessions WHERE invoice_id = ?1)",
        [inv.id],
        |x| x.get(0),
    )?;
    if !has_sessions {
        let gateway_paid: bool = r.query_row(
            "SELECT EXISTS (SELECT 1 FROM payments WHERE invoice_id = ?1
               AND coalesce(status, 'completed') = 'completed'
               AND gateway_transaction_id IS NOT NULL
               AND trim(gateway_transaction_id) <> '')",
            [inv.id],
            |x| x.get(0),
        )?;
        return Ok(gateway_paid);
    }
    let latest: Option<String> = r
        .query_row(
            "SELECT status FROM onlinepay_checkout_sessions WHERE invoice_id = ?1
             ORDER BY id DESC LIMIT 1",
            [inv.id],
            |x| x.get(0),
        )
        .optional()?;
    if latest.as_deref() == Some("paid") {
        return Ok(true);
    }
    if inv.status == "paid" {
        let any_paid: bool = r.query_row(
            "SELECT EXISTS (SELECT 1 FROM onlinepay_checkout_sessions
               WHERE invoice_id = ?1 AND status = 'paid')",
            [inv.id],
            |x| x.get(0),
        )?;
        return Ok(any_paid);
    }
    Ok(false)
}

pub fn public(r: &Reader, token: &str) -> Result<PublicBill> {
    let inv = send::by_token(r, token)?;
    let mut lines: Vec<PublicLine> = store::items(r, inv.id)?
        .into_iter()
        .map(|i| PublicLine {
            description: i.description,
            quantity: i.quantity,
            unit_price: i.unit_price,
            total_amount: i.total_amount,
        })
        .collect();
    lines.extend(calc::others(r, &inv)?.into_iter().map(|o| PublicLine {
        description: o.description,
        quantity: o.quantity,
        unit_price: o.unit_price,
        total_amount: o.amount,
    }));
    let seller = inv
        .seller_snapshot
        .as_deref()
        .and_then(|t| twb_core::serde_json::from_str::<twb_entities::store::SellerSnapshot>(t).ok())
        .map(|s| s.legal_name);
    let raw_open = calc::open_amount(r, &inv)?;
    Ok(PublicBill {
        number: inv.display_number().to_owned(),
        client_name: inv.client_name.clone(),
        company_name: match seller {
            Some(name) => name,
            None => r.setting("company_name")?,
        },
        issue_date: inv.issue_date,
        due_date: inv.due_date,
        status: inv.status.clone(),
        currency_code: inv.currency_code.clone(),
        subtotal: inv.subtotal,
        tax_lines: tax_rows(r, &inv)?,
        total_amount: inv.total_amount,
        amount_paid: inv.amount_paid,
        outstanding: math::owed(inv.status(), raw_open, inv.amount_paid),
        overpaid_amount: math::overpaid(inv.status(), raw_open, inv.amount_paid),
        lines,
        notes: inv.notes.clone(),
        terms: inv.terms.clone(),
        payment_details: inv.payment_details_text.clone(),
    })
}

/// All chosen bills as a table for CSV or Excel.
pub fn table(r: &Reader, user: &User, asked: &ListFilter) -> Result<Table> {
    let mut out = Table::new(
        "Invoices",
        vec![
            Column::new("invoice_number", "Invoice Number"),
            Column::new("client_name", "Client"),
            Column::new("project_name", "Project"),
            Column::new("issue_date", "Issue Date"),
            Column::new("due_date", "Due Date"),
            Column::new("status", "Status"),
            Column::new("currency_code", "Currency"),
            Column::new("total_amount", "Total Amount").price(),
            Column::new("amount_paid", "Paid").price(),
            Column::new("outstanding", "Outstanding").price(),
            Column::new("overpaid_amount", "Paid more than the bill").price(),
        ],
    );
    let mut query = ListQuery {
        page: Some(1),
        per_page: Some(u32::MAX),
        sort: None,
        q: None,
    };
    loop {
        let found = page(r, user, &query, asked)?;
        let last = found.items.is_empty()
            || i64::from(found.page) * i64::from(found.per_page) >= found.total;
        for row in found.items {
            out.rows.push(vec![
                Cell::Text(row.printed_number.unwrap_or(row.invoice_number)),
                Cell::Text(row.client_name),
                Cell::Text(row.project_name.unwrap_or_default()),
                Cell::Text(row.issue_date.to_string()),
                Cell::Text(row.due_date.to_string()),
                Cell::Text(row.status),
                Cell::Text(row.currency_code),
                Cell::Number(row.total_amount),
                Cell::Number(row.amount_paid),
                Cell::Number(row.outstanding),
                Cell::Number(row.overpaid_amount),
            ]);
        }
        if last {
            return Ok(out);
        }
        query.page = query.page.map(|p| p + 1);
    }
}

/// One bill with its lines (old `export/csv`).
pub fn lines_table(r: &Reader, id: i64) -> Result<Table> {
    let inv = store::get(r, id)?;
    let mut out = Table::new(
        inv.display_number(),
        vec![
            Column::new("description", "Description"),
            Column::new("quantity", "Quantity (Hours)"),
            Column::new("unit_price", "Unit Price").price(),
            Column::new("total_amount", "Total Amount").price(),
        ],
    );
    let mut push = |d: String, q: Dec4, p: Dec4, t: Dec4| {
        out.rows.push(vec![
            Cell::Text(d),
            Cell::Number(q),
            Cell::Number(p),
            Cell::Number(t),
        ]);
    };
    for i in store::items(r, id)? {
        push(i.description, i.quantity, i.unit_price, i.total_amount);
    }
    for o in calc::others(r, &inv)? {
        push(o.description, o.quantity, o.unit_price, o.amount);
    }
    let blank = |label: &str, value: Dec4| {
        vec![
            Cell::Text(label.into()),
            Cell::Empty,
            Cell::Empty,
            Cell::Number(value),
        ]
    };
    out.rows.push(blank("Subtotal", inv.subtotal));
    out.rows
        .push(blank("Tax", inv.tax_amount.add(inv.tax2_amount)?));
    out.rows.push(blank("Total", inv.total_amount));
    Ok(out)
}
