//! Project costs on draft bills. This module keeps the cost side (`project_costs`) and works out
//! what the lines of a bill say; the bill area writes the lines themselves with these answers.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use twb_core::rusqlite::params;
use twb_core::{Date, Dec4, Error, Reader, Result, Tx};

use crate::projectcosts::{self, CostInput, ProjectCost, issued_bill};

const ONE_LINE_DESCRIPTION: &str = "Project costs";
const NO_CATEGORY: &str = "Other";

/// How costs are shown on a bill.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum Layout {
    ByCost,
    ByCategory,
    OneLine,
}

impl Layout {
    /// The stored word, or `None`.
    pub fn parse(text: &str) -> Option<Layout> {
        match text.trim().to_ascii_lowercase().as_str() {
            "by_cost" => Some(Layout::ByCost),
            "by_category" => Some(Layout::ByCategory),
            "one_line" => Some(Layout::OneLine),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Layout::ByCost => "by_cost",
            Layout::ByCategory => "by_category",
            Layout::OneLine => "one_line",
        }
    }
}

/// "<description> (<category>)".
pub fn cost_description(cost: &ProjectCost) -> String {
    if cost.category_name.is_empty() {
        cost.description.clone()
    } else {
        format!("{} ({})", cost.description, cost.category_name)
    }
}

/// The text of a line that bills these costs.
pub fn describe(costs: &[&ProjectCost], layout: Layout) -> String {
    match layout {
        Layout::OneLine => ONE_LINE_DESCRIPTION.into(),
        Layout::ByCategory => costs
            .first()
            .map(|c| c.category_name.clone())
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| NO_CATEGORY.into()),
        Layout::ByCost => match costs {
            [one] => cost_description(one),
            _ => ONE_LINE_DESCRIPTION.into(),
        },
    }
}

/// A new line of costs: quantity 1, the price is their sum.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
pub struct PlannedLine {
    pub description: String,
    pub unit_price: Dec4,
    pub cost_ids: Vec<i64>,
}

fn amount(cost: &ProjectCost) -> Result<Dec4> {
    cost.amount.round_to(2)
}

fn sum(costs: &[&ProjectCost]) -> Result<Dec4> {
    costs.iter().try_fold(Dec4::ZERO, |s, c| s.add(amount(c)?))
}

/// The lines the costs become, oldest cost first.
pub fn plan_lines(costs: &[ProjectCost], layout: Layout) -> Result<Vec<PlannedLine>> {
    let mut ordered: Vec<&ProjectCost> = costs.iter().collect();
    ordered.sort_by_key(|c| (c.cost_date, c.id));
    let groups: Vec<Vec<&ProjectCost>> = match layout {
        _ if ordered.is_empty() => Vec::new(),
        Layout::OneLine => vec![ordered],
        Layout::ByCost => ordered.into_iter().map(|c| vec![c]).collect(),
        Layout::ByCategory => {
            let mut keys = Vec::new();
            let mut groups = BTreeMap::<(Option<i64>, String), Vec<&ProjectCost>>::new();
            for cost in ordered {
                let key = match cost.category_id {
                    Some(id) => (Some(id), String::new()),
                    None => (None, cost.category.trim().to_lowercase()),
                };
                if !groups.contains_key(&key) {
                    keys.push(key.clone());
                }
                groups.entry(key).or_default().push(cost);
            }
            keys.iter().filter_map(|k| groups.remove(k)).collect()
        }
    };
    groups
        .into_iter()
        .map(|group| {
            Ok(PlannedLine {
                description: describe(&group, layout),
                unit_price: sum(&group)?,
                cost_ids: group.iter().map(|c| c.id).collect(),
            })
        })
        .collect()
}

/// What a cost line of a draft says now.
#[derive(Debug, Clone, PartialEq)]
pub struct LineState {
    pub description: String,
    pub quantity: Dec4,
    pub unit_price: Dec4,
    pub description_edited: bool,
    pub quantity_edited: bool,
    pub price_edited: bool,
}

impl LineState {
    /// Something of it was changed by hand.
    pub fn edited(&self) -> bool {
        self.description_edited || self.quantity_edited || self.price_edited
    }
}

/// The line brought in step with the costs still on it after `removed` money came off; `None`: the
/// line is left without costs and goes. A line with a hand-made price or quantity goes down by
/// `removed`, never below 0: the price by removed / quantity, or, when that is not a whole cent and
/// the price was typed, the quantity by removed / price if that is exact.
pub fn refresh_line(
    line: &LineState,
    costs: &[ProjectCost],
    removed: Dec4,
    layout: Layout,
) -> Result<Option<LineState>> {
    if costs.is_empty() {
        return Ok(None);
    }
    let group: Vec<&ProjectCost> = costs.iter().collect();
    let mut new = line.clone();
    if line.price_edited || line.quantity_edited {
        let exact = |a: Dec4, b: Dec4| -> bool {
            // a / b is a whole number of cents.
            b.raw() > 0 && (a.raw() as i128 * 100) % (b.raw() as i128) == 0
        };
        let less_quantity = exact(removed, line.unit_price)
            .then(|| removed.div(line.unit_price))
            .transpose()?
            .filter(|less| *less <= line.quantity);
        match less_quantity {
            Some(less) if line.price_edited && !exact(removed, line.quantity) => {
                new.quantity = line.quantity.sub(less)?;
            }
            _ => {
                let step = if line.quantity > Dec4::ZERO {
                    removed.div(line.quantity)?
                } else {
                    Dec4::ZERO
                };
                new.unit_price = line.unit_price.sub(step)?.max(Dec4::ZERO).round_to(2)?;
            }
        }
    } else {
        new.quantity = Dec4::from_int(1)?;
        new.unit_price = sum(&group)?;
    }
    if !line.description_edited {
        new.description = describe(&group, layout);
    }
    Ok(Some(new))
}

/// What the draft page says next to a cost.
pub fn statuses(cost: &ProjectCost) -> Vec<&'static str> {
    let mut out = vec![if cost.recurring_cost_id.is_some() {
        "recurring"
    } else {
        "logged"
    }];
    if !cost.billable {
        out.push("non_billable");
    }
    out
}

fn draft_only(r: &Reader, invoice: i64) -> Result<()> {
    let status: String = r.query_row(
        "SELECT status FROM invoices WHERE id = ?1",
        [invoice],
        |x| x.get(0),
    )?;
    if status == "draft" {
        Ok(())
    } else {
        Err(Error::conflict("Only a draft bill can be changed."))
    }
}

fn not_on_bill() -> Error {
    Error {
        code: "cost_not_on_invoice",
        ..Error::conflict("This cost is not on this invoice.")
    }
}

fn outside(message: &str) -> Error {
    Error {
        code: "date_outside_period",
        ..Error::field("cost_date", message)
    }
}

/// A new cost logged on a draft: in the bill's money, billable, dated inside its period.
/// `projects` are the projects the draft bills. The bill area then puts it on a line
/// ([`plan_lines`], [`bill`]). `recurring_cost_id`: the repeating cost it is one of.
pub fn log_cost(
    tx: &Tx,
    invoice: i64,
    projects: &[i64],
    project_id: i64,
    user_id: i64,
    input: &CostInput,
    recurring_cost_id: Option<i64>,
) -> Result<ProjectCost> {
    draft_only(tx, invoice)?;
    if !projects.contains(&project_id) {
        return Err(Error {
            code: "project_not_on_invoice",
            ..Error::field("project_id", "This project is not one the invoice bills.")
        });
    }
    let (currency, start, end): (String, Option<Date>, Option<Date>) = tx.query_row(
        "SELECT currency_code, period_start, period_end FROM invoices WHERE id = ?1",
        [invoice],
        |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?)),
    )?;
    // A date that is not one is left to `create`, which says so at its field.
    if let Some(day) = input
        .cost_date
        .as_deref()
        .and_then(|d| Date::parse(d.trim()).ok())
    {
        if start.is_some_and(|d| day < d) {
            return Err(outside("This date is before the invoice's period."));
        }
        if end.is_some_and(|d| day > d) {
            return Err(outside("This date is after the invoice's period."));
        }
    }
    let input = CostInput {
        currency_code: Some(currency),
        billable: Some(true),
        ..input.clone()
    };
    let cost = projectcosts::create(tx, project_id, user_id, &input)?;
    tx.execute(
        "UPDATE project_costs SET recurring_cost_id = ?1
         WHERE id = ?2 AND EXISTS (SELECT 1 FROM recurring_project_costs WHERE id = ?1 AND project_id = ?3)",
        params![recurring_cost_id, cost.id, project_id],
    )?;
    projectcosts::get(tx, cost.id)
}

/// Marks the costs as billed on this line of a draft.
pub fn bill(tx: &Tx, invoice: i64, line: i64, cost_ids: &[i64]) -> Result<()> {
    draft_only(tx, invoice)?;
    for &id in cost_ids {
        let changed = tx.execute(
            "UPDATE project_costs SET invoiced = 1, invoice_id = ?1, invoice_item_id = ?2, updated_at = ?3
             WHERE id = ?4 AND (invoice_id IS NULL OR invoice_id = ?1)",
            params![invoice, line, tx.now(), id],
        )?;
        if changed == 0 {
            return Err(Error::conflict("This cost is already on another bill."));
        }
    }
    Ok(())
}

fn unbill(tx: &Tx, id: i64) -> Result<()> {
    tx.execute(
        "UPDATE project_costs SET invoiced = 0, invoice_id = NULL, invoice_item_id = NULL, updated_at = ?1 WHERE id = ?2",
        params![tx.now(), id],
    )?;
    Ok(())
}

fn ids(r: &Reader, filter: &str, value: i64) -> Result<Vec<i64>> {
    let mut q = r.prepare(&format!(
        "SELECT id FROM project_costs WHERE {filter} ORDER BY cost_date, id"
    ))?;
    let rows = q.query_map([value], |x| x.get(0))?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

fn costs(r: &Reader, ids: &[i64]) -> Result<Vec<ProjectCost>> {
    ids.iter().map(|id| projectcosts::get(r, *id)).collect()
}

/// The costs of a bill per line, oldest first.
pub fn by_line(r: &Reader, invoice: i64) -> Result<BTreeMap<i64, Vec<ProjectCost>>> {
    let mut out = BTreeMap::<i64, Vec<ProjectCost>>::new();
    for cost in costs(r, &ids(r, "invoice_id = ?1", invoice)?)? {
        if let Some(line) = cost.invoice_item_id {
            out.entry(line).or_default().push(cost);
        }
    }
    Ok(out)
}

/// Costs on the bill without a line: billed by a line typed in before cost lines existed.
pub fn without_line(r: &Reader, invoice: i64) -> Result<Vec<ProjectCost>> {
    let all = costs(r, &ids(r, "invoice_id = ?1", invoice)?)?;
    Ok(all
        .into_iter()
        .filter(|c| c.invoice_item_id.is_none())
        .collect())
}

/// Takes costs off a draft. Returns, per line that lost costs, the money that came off; the bill
/// area refreshes those lines with [`refresh_line`].
pub fn release(tx: &Tx, invoice: i64, cost_ids: &[i64]) -> Result<BTreeMap<i64, Dec4>> {
    draft_only(tx, invoice)?;
    let mut lines = BTreeMap::<i64, Dec4>::new();
    for &id in cost_ids {
        let cost = projectcosts::get(tx, id)?;
        if cost.invoice_id != Some(invoice) {
            return Err(not_on_bill());
        }
        if let Some(line) = cost.invoice_item_id {
            let total = lines.entry(line).or_default();
            *total = total.add(amount(&cost)?)?;
        }
        unbill(tx, id)?;
    }
    Ok(lines)
}

/// The line is being deleted: its costs are unbilled again. Returns how many.
pub fn release_line(tx: &Tx, line: i64) -> Result<usize> {
    let found = ids(tx, "invoice_item_id = ?1", line)?;
    for &id in &found {
        if issued_bill(tx, id)?.is_some() {
            return Err(Error::conflict("Only a draft bill can be changed."));
        }
        unbill(tx, id)?;
    }
    Ok(found.len())
}

/// Frees every cost of a bill that is deleted or cancelled.
pub fn release_invoice(tx: &Tx, invoice: i64) -> Result<usize> {
    let found = ids(tx, "invoice_id = ?1", invoice)?;
    for &id in &found {
        unbill(tx, id)?;
    }
    Ok(found.len())
}

/// Links costs without a line to the line that bills them (`(cost, line)`). Returns how many. The
/// bill area then marks the line's price and text as edited by hand, so they stay as they are.
pub fn link(tx: &Tx, invoice: i64, pairs: &[(i64, i64)]) -> Result<usize> {
    draft_only(tx, invoice)?;
    for &(cost, line) in pairs {
        let changed = tx.execute(
            "UPDATE project_costs SET invoice_item_id = ?1, updated_at = ?2
             WHERE id = ?3 AND invoice_id = ?4 AND invoice_item_id IS NULL",
            params![line, tx.now(), cost, invoice],
        )?;
        if changed == 0 {
            return Err(not_on_bill());
        }
    }
    Ok(pairs.len())
}

/// The cost ids per line, taken before a form replaces the lines of a draft.
pub fn snapshot(r: &Reader, invoice: i64) -> Result<BTreeMap<i64, Vec<i64>>> {
    Ok(by_line(r, invoice)?
        .into_iter()
        .map(|(line, costs)| (line, costs.iter().map(|c| c.id).collect()))
        .collect())
}

/// After the lines were replaced: `kept` maps an old line id to the new line that takes its place.
/// Costs of an old line that was not sent again are unbilled. Returns how many.
pub fn carry(
    tx: &Tx,
    before: &BTreeMap<i64, Vec<i64>>,
    kept: &BTreeMap<i64, i64>,
) -> Result<usize> {
    let mut released = 0;
    for (old, cost_ids) in before {
        for &id in cost_ids {
            match kept.get(old) {
                Some(new) => {
                    tx.execute(
                        "UPDATE project_costs SET invoice_item_id = ?1 WHERE id = ?2",
                        params![new, id],
                    )?;
                }
                None => {
                    unbill(tx, id)?;
                    released += 1;
                }
            }
        }
    }
    Ok(released)
}

/// Cancel and reissue: the costs of the old bill move to the new draft; `lines` maps old lines to
/// their copies.
pub fn move_to(tx: &Tx, old_invoice: i64, draft: i64, lines: &BTreeMap<i64, i64>) -> Result<usize> {
    let found = costs(tx, &ids(tx, "invoice_id = ?1", old_invoice)?)?;
    for cost in &found {
        let line = cost.invoice_item_id.and_then(|l| lines.get(&l)).copied();
        tx.execute(
            "UPDATE project_costs SET invoice_id = ?1, invoice_item_id = ?2, updated_at = ?3 WHERE id = ?4",
            params![draft, line, tx.now(), cost.id],
        )?;
    }
    Ok(found.len())
}

/// The lines of a draft, among `lines`, whose costs may be laid out again: with `keep_edited` a line
/// changed by hand stays as it is.
pub fn to_regroup(lines: &[(i64, LineState)], keep_edited: bool) -> BTreeSet<i64> {
    lines
        .iter()
        .filter(|(_, l)| !(keep_edited && l.edited()))
        .map(|(id, _)| *id)
        .collect()
}
