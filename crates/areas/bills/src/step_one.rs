//! Step 1 of a draft bill: its period, projects, hours layout, template and header, and the
//! warnings that come before a bill is made.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use twb_core::rusqlite::{OptionalExtension, params};
use twb_core::{Date, Dec4, Error, Reader, Result, Tx, User};

use crate::draft::{self, HeaderChange};
use crate::extras;
use crate::hours;
use crate::math::{self, Layout};
use crate::store::{self, Invoice};

/// One warning shown before the bill is made.
#[derive(Debug, Clone, Serialize, TS)]
pub struct Warning {
    pub kind: String,
    pub text: String,
}

/// A line added by hand that step 1 keeps unless it is removed.
#[derive(Debug, Clone, Serialize, TS)]
pub struct ManualLine {
    pub id: i64,
    pub description: String,
    pub amount: Dec4,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct ProjectChoice {
    pub id: i64,
    pub name: String,
}

/// What the form of a draft's step 1 starts with.
#[derive(Debug, Clone, Serialize, TS)]
pub struct StepOneView {
    pub invoice_id: i64,
    pub client_id: i64,
    pub client_name: String,
    pub projects: Vec<ProjectChoice>,
    pub project_ids: Vec<i64>,
    pub client_entries: bool,
    pub no_project: bool,
    pub from: Option<Date>,
    pub to: Option<Date>,
    pub issue_date: Date,
    pub due_date: Date,
    pub hours_layout: String,
    pub line_template: Option<String>,
    pub costs_layout: String,
    pub currency_code: String,
    pub buyer_reference: Option<String>,
    pub vat_category: Option<String>,
    pub vat_exemption_reason: Option<String>,
    pub vat_exemption_code: Option<String>,
    pub cig: Option<String>,
    pub cup: Option<String>,
    pub tax_rate: Dec4,
    pub tax2_rate: Option<Dec4>,
    pub tax2_compound: bool,
    pub notes: Option<String>,
    pub terms: Option<String>,
    pub placeholder: bool,
    pub series: bool,
    pub number: String,
    pub printed: Option<String>,
    pub printed_edited: bool,
    pub gap_warning: Option<String>,
    pub manual_lines: Vec<ManualLine>,
    pub warnings: Vec<Warning>,
}

/// The hours part of the step 1 form of a draft.
#[derive(Debug, Clone, Default, Deserialize, TS)]
#[serde(default)]
pub struct StepOneInput {
    #[serde(flatten)]
    #[ts(flatten)]
    pub header: HeaderChange,
    pub project_ids: Option<Vec<i64>>,
    pub no_project: bool,
    pub client_entries: bool,
    pub from: Option<Date>,
    pub to: Option<Date>,
    pub hours_layout: Option<String>,
    pub line_template: Option<String>,
    pub costs_layout: Option<String>,
    pub remove_line_ids: Vec<i64>,
    /// Costs, expenses and fees to bill after Save. Left out: keep the draft's own when the
    /// period and projects did not change, else everything offered.
    pub cost_ids: Option<Vec<i64>>,
    pub expense_ids: Option<Vec<i64>>,
    pub fee_ids: Option<Vec<i64>>,
    /// The draft whose step 1 this is (for the summary without saving).
    pub invoice_id: Option<i64>,
    /// Hand the draft's number back to its series (assigned when issued).
    pub number_from_series: bool,
    /// Set the draft's number by hand now.
    pub number_set_now: bool,
}

fn normalized_layout(inv: &Invoice, r: &Reader) -> (Layout, String) {
    let layout = inv
        .hours_layout
        .as_deref()
        .and_then(Layout::parse)
        .or_else(|| {
            inv.hours_layout
                .as_deref()
                .filter(|h| *h == "none")
                .map(|_| Layout::None)
        });
    match layout {
        Some(layout) => {
            let template = inv
                .line_template
                .clone()
                .unwrap_or_else(|| crate::lines::default_template(layout).to_owned());
            (layout, template)
        }
        None => {
            let (layout, template) = hours::layout_for(r, inv.project_id, None, None).unwrap_or((
                Layout::Task,
                crate::lines::default_template(Layout::Task).to_owned(),
            ));
            (layout, template)
        }
    }
}

/// The draft's period, projects, client time, "no project", layout and line text.
type DraftSelection = (
    Option<Date>,
    Option<Date>,
    Vec<i64>,
    bool,
    bool,
    Layout,
    String,
);

fn draft_selection(r: &Reader, inv: &Invoice) -> Result<DraftSelection> {
    let project_ids = extras::draft_projects(r, inv)?;
    let client_entries: bool = r.query_row(
        "SELECT EXISTS (SELECT 1 FROM invoice_time_links l JOIN time_entries t ON t.id = l.time_entry_id
         WHERE l.invoice_id = ?1 AND l.released_at IS NULL AND t.project_id IS NULL)",
        [inv.id],
        |x| x.get(0),
    )?;
    let (layout, template) = normalized_layout(inv, r);
    let (from, to) = match (inv.period_start, inv.period_end) {
        (Some(a), Some(b)) => (Some(a), Some(b)),
        _ => {
            let span: (Option<Date>, Option<Date>) = r
                .query_row(
                    "SELECT min(t.work_date), max(t.work_date) FROM invoice_time_links l
                     JOIN time_entries t ON t.id = l.time_entry_id
                     WHERE l.invoice_id = ?1 AND l.released_at IS NULL",
                    [inv.id],
                    |x| Ok((x.get(0)?, x.get(1)?)),
                )
                .optional()?
                .unwrap_or((None, None));
            match span {
                (Some(a), Some(b)) => (Some(a), Some(b)),
                _ => {
                    let today = r.today()?;
                    let first = Date::new(today.year(), today.month(), 1)?;
                    let prev_last = first.add_days(-1);
                    let prev_first = Date::new(prev_last.year(), prev_last.month(), 1)?;
                    (Some(prev_first), Some(prev_last))
                }
            }
        }
    };
    Ok((
        from,
        to,
        project_ids,
        client_entries,
        inv.project_id.is_none(),
        layout,
        template,
    ))
}

/// Lines typed on the draft that step 1 keeps unless they are removed.
pub fn manual_lines(r: &Reader, inv: &Invoice) -> Result<Vec<ManualLine>> {
    let d = inv.decimals();
    let mut out = Vec::new();
    for item in store::items(r, inv.id)? {
        if !matches!(item.kind.as_str(), "manual" | "manual_hours") {
            continue;
        }
        let fee: Option<i64> = r
            .query_row(
                "SELECT id FROM project_fees WHERE invoice_item_id = ?1 LIMIT 1",
                [item.id],
                |x| x.get(0),
            )
            .optional()?;
        if fee.is_some() {
            continue;
        }
        out.push(ManualLine {
            id: item.id,
            description: item.description.clone(),
            amount: math::line_amount(&item.math(), d)?,
        });
    }
    Ok(out)
}

fn hours_format(hours: Dec4) -> String {
    hours.format(2).unwrap_or_else(|_| hours.to_string())
}

/// The old warnings before a bill is made: running timers, hours outside the period, hours on
/// other projects, non-billable hours, a missing rate, prepaid hours, pending expenses, short
/// entries.
#[allow(clippy::too_many_arguments)]
pub fn warnings(
    r: &Reader,
    client_id: i64,
    project_ids: &[i64],
    from: Option<Date>,
    to: Option<Date>,
    client_entries: bool,
    no_project: bool,
    invoice: Option<i64>,
) -> Result<Vec<Warning>> {
    let mut out = Vec::new();
    let projects = if no_project {
        Vec::new()
    } else {
        project_ids.to_vec()
    };
    let scope = "((t.project_id IN (SELECT value FROM json_each(?1)))
        OR (?2 = 1 AND t.project_id IS NULL AND t.client_id = ?3))";
    let scope_ids = twb_core::serde_json::to_string(&projects)?;
    let client_time = client_entries || no_project;

    // Running timers in scope.
    {
        let mut q = r.prepare(&format!(
            "SELECT coalesce(nullif(trim(u.full_name), ''), u.username), p.name
             FROM time_entries t JOIN users u ON u.id = t.user_id
             LEFT JOIN projects p ON p.id = t.project_id
             WHERE t.end_time IS NULL AND {scope} ORDER BY t.start_time LIMIT 20"
        ))?;
        let rows: Vec<(String, Option<String>)> = q
            .query_map(params![scope_ids, client_time, client_id], |x| {
                Ok((x.get(0)?, x.get(1)?))
            })?
            .collect::<twb_core::rusqlite::Result<_>>()?;
        if !rows.is_empty() {
            let people: BTreeSet<String> = rows.iter().map(|(p, _)| p.clone()).collect();
            let text = if rows.len() == 1 {
                format!(
                    "A timer is running ({}): that entry is not included.",
                    people.into_iter().collect::<Vec<_>>().join(", ")
                )
            } else {
                format!(
                    "{} timers are running ({}): those entries are not included.",
                    rows.len(),
                    people.into_iter().collect::<Vec<_>>().join(", ")
                )
            };
            out.push(Warning {
                kind: "timer_running".into(),
                text,
            });
        }
    }

    let available = "t.billable = 1 AND t.end_time IS NOT NULL AND coalesce(t.paid, 0) = 0
        AND NOT EXISTS (SELECT 1 FROM invoice_time_links l WHERE l.time_entry_id = t.id
            AND l.released_at IS NULL AND (?4 IS NULL OR l.invoice_id <> ?4))";

    // Hours before the period.
    if let Some(start) = from {
        let row: Option<(i64, i64, Option<Date>)> = r
            .query_row(
                &format!(
                    "SELECT count(*), coalesce(sum(coalesce(t.duration_seconds, 0)), 0), min(t.work_date)
                     FROM time_entries t WHERE {available} AND {scope} AND t.work_date < ?5"
                ),
                params![scope_ids, client_time, client_id, invoice, start],
                |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?)),
            )
            .optional()?;
        if let Some((count, seconds, since)) = row
            && count > 0
        {
            let h = math::hours_of_seconds(seconds)?;
            out.push(Warning {
                kind: "before_period".into(),
                text: format!(
                    "{} h unbilled before the period, since {}.",
                    hours_format(h),
                    since.map(|d| d.to_string()).unwrap_or_default()
                ),
            });
        }
    }

    // Hours after the period.
    if let Some(end) = to {
        let row: Option<(i64, i64, Option<Date>)> = r
            .query_row(
                &format!(
                    "SELECT count(*), coalesce(sum(coalesce(t.duration_seconds, 0)), 0), max(t.work_date)
                     FROM time_entries t WHERE {available} AND {scope} AND t.work_date > ?5"
                ),
                params![scope_ids, client_time, client_id, invoice, end],
                |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?)),
            )
            .optional()?;
        if let Some((count, seconds, until)) = row
            && count > 0
        {
            let h = math::hours_of_seconds(seconds)?;
            let text = if count == 1 {
                format!(
                    "1 entry ({} h) after the period, until {}.",
                    hours_format(h),
                    until.map(|d| d.to_string()).unwrap_or_default()
                )
            } else {
                format!(
                    "{count} entries ({} h) after the period, until {}.",
                    hours_format(h),
                    until.map(|d| d.to_string()).unwrap_or_default()
                )
            };
            out.push(Warning {
                kind: "after_period".into(),
                text,
            });
        }
    }

    // Hours in this period on projects that are not selected.
    {
        let mut q = r.prepare(&format!(
            "SELECT coalesce(t.project_id, 0), p.name, coalesce(sum(coalesce(t.duration_seconds, 0)), 0)
             FROM time_entries t LEFT JOIN projects p ON p.id = t.project_id
             WHERE {available} AND t.client_id = ?1
               AND (?2 IS NULL OR t.work_date >= ?2) AND (?3 IS NULL OR t.work_date <= ?3)
               AND NOT ((t.project_id IN (SELECT value FROM json_each(?4)))
                 OR (?5 = 1 AND t.project_id IS NULL))
             GROUP BY t.project_id ORDER BY t.project_id"
        ))?;
        let rows: Vec<(i64, Option<String>, i64)> = q
            .query_map(
                params![
                    client_id,
                    from,
                    to,
                    twb_core::serde_json::to_string(&projects)?,
                    client_time
                ],
                |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?)),
            )?
            .collect::<twb_core::rusqlite::Result<_>>()?;
        if !rows.is_empty() {
            let mut names = Vec::new();
            let mut seconds = 0i64;
            for (_, name, secs) in rows {
                seconds += secs;
                names.push(name.unwrap_or_else(|| "time logged on the client".into()));
            }
            let h = math::hours_of_seconds(seconds)?;
            out.push(Warning {
                kind: "other_projects".into(),
                text: format!(
                    "{} h in this period on what is not selected: {}.",
                    hours_format(h),
                    names.join(", ")
                ),
            });
        }
    }

    // Non-billable hours in the period.
    {
        let row: Option<(i64, i64)> = r
            .query_row(
                &format!(
                    "SELECT count(*), coalesce(sum(coalesce(t.duration_seconds, 0)), 0)
                     FROM time_entries t WHERE t.billable = 0 AND t.end_time IS NOT NULL
                       AND coalesce(t.paid, 0) = 0
                       AND NOT EXISTS (SELECT 1 FROM invoice_time_links l WHERE l.time_entry_id = t.id AND l.released_at IS NULL)
                       AND {scope} AND (?4 IS NULL OR t.work_date >= ?4) AND (?5 IS NULL OR t.work_date <= ?5)"
                ),
                params![scope_ids, client_time, client_id, from, to],
                |x| Ok((x.get(0)?, x.get(1)?)),
            )
            .optional()?;
        if let Some((count, seconds)) = row
            && count > 0
        {
            let h = math::hours_of_seconds(seconds)?;
            let text = if count == 1 {
                format!(
                    "1 non-billable entry ({} h) in this period stays off the invoice.",
                    hours_format(h)
                )
            } else {
                format!(
                    "{count} non-billable entries ({} h) in this period stay off the invoice.",
                    hours_format(h)
                )
            };
            out.push(Warning {
                kind: "non_billable".into(),
                text,
            });
        }
    }

    // The unbilled hours the selection would bill: no rate, very short, prepaid.
    let reach = hours::Reach {
        project_ids: projects.clone(),
        client_entries: client_time.then_some(client_id),
        from,
        to,
    };
    let offered = hours::unbilled(r, &reach)?;
    let mut short = 0usize;
    let mut no_rate: Vec<(String, Dec4)> = Vec::new();
    for entry in &offered {
        let h = math::hours_of_seconds(entry.duration_seconds)?;
        if h.round_to(2)?.is_zero() {
            short += 1;
            continue;
        }
        if hours::rate_of(r, entry)?.is_none() {
            let target = [entry.project.as_deref(), Some(entry.person.as_str())]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(" / ");
            match no_rate.iter_mut().find(|(name, _)| *name == target) {
                Some((_, hours)) => *hours = hours.add(h)?,
                None => no_rate.push((target, h)),
            }
        }
    }
    for (target, hours) in no_rate {
        let label = if target.is_empty() {
            "time logged on the client".to_owned()
        } else {
            target
        };
        out.push(Warning {
            kind: "no_rate".into(),
            text: format!(
                "No hourly rate for {label}: {} h will be billed at 0.",
                hours_format(hours)
            ),
        });
    }
    if short > 0 {
        let text = if short == 1 {
            "1 very short entry (under a minute) was left out: it stays unbilled.".to_owned()
        } else {
            format!(
                "{short} very short entries (under a minute) were left out: they stay unbilled."
            )
        };
        out.push(Warning {
            kind: "short_entries".into(),
            text,
        });
    }
    if !offered.is_empty() {
        let ids: Vec<i64> = offered.iter().map(|e| e.id).collect();
        let processed = twb_prices::prepaid::preview(r, client_id, &ids, invoice)?;
        let covers = Dec4::sum(processed.iter().map(|p| p.prepaid_hours))?;
        if covers > Dec4::ZERO {
            out.push(Warning {
                kind: "prepaid_left".into(),
                text: format!(
                    "Prepaid plan: {} h of these hours go to it first.",
                    hours_format(covers)
                ),
            });
        } else {
            let plan = twb_prices::prepaid::plan(r, client_id)?;
            if plan.enabled() {
                let mut months = BTreeSet::new();
                for e in &offered {
                    months.insert(plan.period_start(e.date)?);
                }
                let days: Vec<Date> = months.into_iter().collect();
                let summary = twb_prices::prepaid::summary(r, client_id, &days)?;
                if !summary.is_empty() && summary.iter().all(|p| p.remaining_hours.is_zero()) {
                    out.push(Warning {
                        kind: "prepaid_used_up".into(),
                        text: "Prepaid plan used up: these hours are billed at the rate.".into(),
                    });
                }
            }
        }
    }

    // Expenses waiting for approval.
    {
        let mut q = r.prepare(
            "SELECT e.id, e.title, e.amount FROM expenses e
             WHERE e.status = 'pending' AND (e.invoice_id IS NULL OR e.invoice_id = ?4)
               AND (e.project_id IN (SELECT value FROM json_each(?1))
                    OR (?2 = 1 AND e.project_id IS NULL AND e.client_id = ?3))
               AND (?5 IS NULL OR e.expense_date >= ?5) AND (?6 IS NULL OR e.expense_date <= ?6)
             ORDER BY e.expense_date, e.id",
        )?;
        let rows: Vec<(i64, String, Dec4)> = q
            .query_map(
                params![scope_ids, client_time, client_id, invoice, from, to],
                |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?)),
            )?
            .collect::<twb_core::rusqlite::Result<_>>()?;
        if !rows.is_empty() {
            let text = if rows.len() == 1 {
                "1 expense is waiting for approval.".to_owned()
            } else {
                format!("{} expenses are waiting for approval.", rows.len())
            };
            out.push(Warning {
                kind: "expenses_pending".into(),
                text,
            });
        }
    }
    Ok(out)
}

/// What the form of a draft's step 1 shows.
pub fn view(r: &Reader, user: &User, id: i64) -> Result<StepOneView> {
    let inv = store::visible(r, user, id)?;
    if !inv.is_draft() {
        return Err(
            Error::conflict("Only a draft goes back to step 1.").with("reason", "not_a_draft")
        );
    }
    let offered = hours::client_project_ids(r, user, inv.client_id)?;
    let (from, to, project_ids, client_entries, no_project, layout, template) =
        draft_selection(r, &inv)?;
    let selected: Vec<i64> = project_ids
        .into_iter()
        .filter(|p| offered.contains(p))
        .collect();
    let choices = {
        let mut out = Vec::new();
        let mut q =
            r.prepare("SELECT id, name FROM projects WHERE client_id = ?1 ORDER BY name, id")?;
        let rows = q.query_map([inv.client_id], |x| {
            Ok((x.get::<_, i64>(0)?, x.get::<_, String>(1)?))
        })?;
        for row in rows {
            let (id, name) = row?;
            if offered.contains(&id) {
                out.push(ProjectChoice { id, name });
            }
        }
        out
    };
    let manual = manual_lines(r, &inv)?;
    let mut warns = warnings(
        r,
        inv.client_id,
        &selected,
        from,
        to,
        client_entries || no_project,
        no_project,
        Some(inv.id),
    )?;
    if !manual.is_empty() {
        let n = manual.len();
        warns.push(Warning {
            kind: "manual_lines".into(),
            text: if n == 1 {
                "1 line added by hand. Saving step 1 keeps it unless you remove it.".into()
            } else {
                format!("{n} lines added by hand. Saving step 1 keeps them unless you remove them.")
            },
        });
    }
    let number = crate::create::number_of(&inv);
    let by_series = inv.billing_entity_id.is_some()
        && twb_entities::numbering::numbers_by_series(r, inv.billing_entity_id)?;
    let gap_warning = twb_entities::numbering::gap_warning(r, &number)?;
    let placeholder = twb_entities::numbering::is_draft_placeholder(&inv.invoice_number);
    let series_preview = match (by_series, inv.billing_entity_id) {
        (true, Some(entity)) => twb_entities::numbering::series_for_invoice(
            r,
            Some(entity),
            Some(inv.client_id),
            inv.client_entity_id,
        )?
        .and_then(|series| {
            twb_entities::numbering::series_preview(
                r,
                &series,
                Some(inv.issue_date),
                inv.period_end,
                Some(inv.id),
            )
            .ok()
            .map(|p| (series, p))
        }),
        _ => None,
    };
    let number_text = if placeholder {
        series_preview
            .as_ref()
            .map(|(_, preview)| preview.number.clone())
            .unwrap_or_else(|| inv.invoice_number.clone())
    } else {
        inv.invoice_number.clone()
    };
    let printed = inv.printed_number.clone().or_else(|| {
        series_preview
            .as_ref()
            .map(|(_, preview)| preview.printed.clone())
            .filter(|p| !p.is_empty())
    });
    Ok(StepOneView {
        invoice_id: inv.id,
        client_id: inv.client_id,
        client_name: inv.client_name.clone(),
        projects: choices,
        project_ids: selected,
        client_entries,
        no_project,
        from,
        to,
        issue_date: inv.issue_date,
        due_date: inv.due_date,
        hours_layout: layout.name().to_owned(),
        line_template: inv.line_template.clone().or(Some(template)),
        costs_layout: inv
            .costs_layout
            .clone()
            .unwrap_or_else(|| "cost".to_owned()),
        currency_code: inv.currency_code.clone(),
        buyer_reference: inv.buyer_reference.clone(),
        vat_category: inv.vat_category.clone(),
        vat_exemption_reason: inv.vat_exemption_reason.clone(),
        vat_exemption_code: inv.vat_exemption_code.clone(),
        cig: inv.cig.clone(),
        cup: inv.cup.clone(),
        tax_rate: inv.tax_rate,
        tax2_rate: inv.tax2_rate,
        tax2_compound: inv.tax2_compound,
        notes: inv.notes.clone(),
        terms: inv.terms.clone(),
        placeholder,
        series: by_series,
        number: number_text,
        printed,
        printed_edited: inv.printed_number_edited,
        gap_warning,
        manual_lines: manual,
        warnings: warns,
    })
}

/// The projects step 1 would collect hours from, after a change.
struct Selection {
    project_ids: Vec<i64>,
    from: Option<Date>,
    to: Option<Date>,
    client_entries: bool,
    no_project: bool,
    layout: Layout,
    template: String,
}

fn release_draft_hours(tx: &Tx, invoice: i64) -> Result<()> {
    twb_prices::prepaid::release_invoice(tx, invoice)?;
    tx.execute(
        "DELETE FROM invoice_time_links WHERE invoice_id = ?1 AND released_at IS NULL",
        [invoice],
    )?;
    for item in store::items(tx, invoice)? {
        if item.kind == "time" {
            tx.execute("DELETE FROM invoice_items WHERE id = ?1", [item.id])?;
        }
    }
    Ok(())
}

fn same_scope(
    before: &(Option<Date>, Option<Date>, Vec<i64>, bool, bool),
    after: &Selection,
) -> bool {
    let mut before_ids: Vec<i64> = if before.4 {
        Vec::new()
    } else {
        before.2.clone()
    };
    before_ids.sort_unstable();
    before_ids.dedup();
    let mut after_ids = after.project_ids.clone();
    after_ids.sort_unstable();
    after_ids.dedup();
    before.0 == after.from
        && before.1 == after.to
        && before_ids == after_ids
        && before.3 == after.client_entries
        && before.4 == after.no_project
}

/// Saves step 1 of a draft: its header, its selection, and the hours, costs, expenses and fees
/// that follow. Returns the bill after the change and what to tell the person.
pub fn update(
    tx: &Tx,
    user: &User,
    id: i64,
    input: &StepOneInput,
) -> Result<(Invoice, Vec<String>)> {
    let inv = store::visible(tx, user, id)?;
    store::require_draft(&inv)?;
    let offered = hours::client_project_ids(tx, user, inv.client_id)?;
    let client_time_allowed = hours::may_bill_client_time(tx, user)?;

    // The header.
    let mut header = input.header.clone();
    header.project_id = None;
    header.invoice_number = None;
    header.printed_number = None;
    let header_has_change = header.client_name.is_some()
        || header.client_email.is_some()
        || header.client_address.is_some()
        || header.buyer_reference.is_some()
        || header.notes.is_some()
        || header.terms.is_some()
        || header.due_date.is_some()
        || header.issue_date.is_some()
        || header.currency_code.is_some()
        || header.tax_rate.is_some()
        || header.tax2_rate.is_some()
        || header.tax2_none
        || header.tax2_compound.is_some()
        || header.discount_percent.is_some()
        || header.discount_amount.is_some()
        || header.vat_category.is_some()
        || header.vat_exemption_reason.is_some()
        || header.vat_exemption_code.is_some()
        || header.cig.is_some()
        || header.cup.is_some()
        || header.billing_entity_id.is_some()
        || header.payment_account_id.is_some()
        || header.client_entity_id.is_some();
    let mut inv = if header_has_change {
        // Billing entity and Bill to are resolved against the new issue date and currency.
        draft::update_header(tx, user, id, &header)?
    } else {
        inv
    };

    // The selection.
    let before = draft_selection(tx, &inv)?;
    let mut project_ids: Vec<i64> = match &input.project_ids {
        Some(list) => list
            .iter()
            .copied()
            .filter(|p| offered.contains(p))
            .collect(),
        None => before
            .2
            .iter()
            .copied()
            .filter(|p| offered.contains(p))
            .collect(),
    };
    let no_project = if input.no_project {
        true
    } else if input.project_ids.is_some() {
        false
    } else {
        before.4
    };
    let mut client_entries = input.client_entries || no_project || before.3;
    if no_project {
        project_ids.clear();
        client_entries = client_time_allowed;
    }
    let from = input.from.or(before.0);
    let to = input.to.or(before.1);
    if let (Some(a), Some(b)) = (from, to)
        && a > b
    {
        return Err(Error::field("from", "The period starts after it ends"));
    }
    let layout = input
        .hours_layout
        .as_deref()
        .filter(|h| *h != "none")
        .and_then(Layout::parse)
        .or_else(|| {
            input
                .hours_layout
                .as_deref()
                .filter(|h| *h == "none")
                .map(|_| Layout::None)
        })
        .unwrap_or(before.5);
    let template = input
        .line_template
        .as_deref()
        .and_then(|t| crate::lines::normalize_template(Some(t)))
        .unwrap_or_else(|| before.6.clone());
    let after = Selection {
        project_ids: project_ids.clone(),
        from,
        to,
        client_entries,
        no_project,
        layout,
        template: template.clone(),
    };
    let layout_changed = before.5 != after.layout;
    let template_changed = before.6 != after.template;
    let hours_changed = !same_scope(
        &(before.0, before.1, before.2.clone(), before.3, before.4),
        &after,
    ) || layout_changed
        || (after.layout != Layout::None && template_changed);
    let scope_changed = !same_scope(
        &(before.0, before.1, before.2.clone(), before.3, before.4),
        &after,
    );

    let mut warnings = Vec::new();
    // The bill's own project: the first selected, or none.
    let primary = if no_project {
        None
    } else {
        inv.project_id
            .filter(|p| project_ids.contains(p))
            .or_else(|| project_ids.first().copied())
    };
    let old_project = inv.project_id;

    // The number.
    let mut typed_number = input
        .header
        .invoice_number
        .as_deref()
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .map(str::to_owned);
    if input.number_set_now && typed_number.is_none() {
        typed_number = Some(inv.invoice_number.clone());
    }
    // Old header changes may come as `number_set_now` or `invoice_number`; `header.invoice_number`
    // was already applied above, so a refusal for a taken number happened there.
    if input.number_from_series {
        let mut number = crate::create::number_of(&inv);
        twb_entities::numbering::set_draft_placeholder(&mut number, &inv.invoice_number);
        if !inv.printed_number_edited {
            number.printed_number = None;
        }
        tx.execute(
            "UPDATE invoices SET invoice_number = ?1, printed_number = ?2, number_series_id = NULL WHERE id = ?3",
            params![number.invoice_number, number.printed_number, id],
        )?;
    } else if let Some(typed) = typed_number
        && typed != inv.invoice_number
    {
        let by_series = inv.billing_entity_id.is_some()
            && twb_entities::numbering::numbers_by_series(tx, inv.billing_entity_id)?;
        if by_series {
            let owner = twb_entities::numbering::number_owner(tx, &typed, Some(id))?;
            if let Some(owner) = owner {
                return Err(twb_entities::numbering::NumberTaken {
                    number: typed,
                    owner,
                    next_free: String::new(),
                }
                .into_error());
            }
            tx.execute(
                "UPDATE invoices SET invoice_number = ?1, number_series_id = NULL WHERE id = ?2",
                params![typed, id],
            )?;
        } else {
            let entity = match inv.billing_entity_id {
                Some(entity_id) => twb_entities::store::find_entity(tx, entity_id)?,
                None => None,
            };
            if let Err(taken) = twb_entities::numbering::check_number(
                tx,
                entity.as_ref(),
                &typed,
                Some(inv.issue_date),
                Some(id),
                inv.period_end,
            )? {
                return Err(taken.into_error());
            }
            if let Some(entity) = inv.billing_entity_id {
                twb_entities::numbering::claim_number(
                    tx,
                    entity,
                    &typed,
                    Some(inv.issue_date),
                    inv.period_end,
                )?;
            }
            tx.execute(
                "UPDATE invoices SET invoice_number = ?1 WHERE id = ?2",
                params![typed, id],
            )?;
        }
    }
    if let Some(printed) = input.header.printed_number.as_deref() {
        let mut number = crate::create::number_of(&store::get(tx, id)?);
        let shown = inv.display_number().to_owned();
        twb_entities::numbering::apply_printed_from_form(&mut number, Some(printed), Some(&shown));
        tx.execute(
            "UPDATE invoices SET printed_number = ?1, printed_number_edited = ?2 WHERE id = ?3",
            params![number.printed_number, number.printed_number_edited, id],
        )?;
    }

    // The period and the bill's own project.
    tx.execute(
        "UPDATE invoices SET period_start = ?1, period_end = ?2, project_id = ?3,
           hours_layout = ?4, line_template = ?5 WHERE id = ?6",
        params![
            from,
            to,
            primary,
            if layout == Layout::None {
                Some("none")
            } else {
                Some(layout.name())
            },
            if layout == Layout::None {
                None
            } else {
                Some(template.as_str())
            },
            id
        ],
    )?;
    // The bill's own project is written here so that `create::check_project` still applies.
    if let Some(project) = primary
        && Some(project) != old_project
    {
        crate::create::check_project(tx, user, inv.client_id, project)?;
    }
    inv = store::get(tx, id)?;

    // Hours again only when the selection changed.
    if hours_changed {
        release_draft_hours(tx, id)?;
        let reach = hours::Reach {
            project_ids: if no_project {
                Vec::new()
            } else {
                project_ids.clone()
            },
            client_entries: client_entries.then_some(inv.client_id),
            from,
            to,
        };
        let entries = hours::unbilled(tx, &reach)?;
        let ids: Vec<i64> = entries.iter().map(|e| e.id).collect();
        if !ids.is_empty() && layout != Layout::None {
            let added = hours::add_entries(
                tx,
                user,
                id,
                &ids,
                Some(layout.name()),
                Some(&template),
                false,
            )?;
            warnings.extend(added.warnings);
        }
    } else if layout_changed || template_changed {
        hours::apply_template(tx, id, Some(&template), true)?;
    }

    // Expenses, costs and fees.
    let desired_costs: Option<BTreeSet<i64>> = input
        .cost_ids
        .as_ref()
        .map(|ids| ids.iter().copied().collect());
    let desired_expenses: Option<BTreeSet<i64>> = input
        .expense_ids
        .as_ref()
        .map(|ids| ids.iter().copied().collect());
    let desired_fees: Option<BTreeSet<i64>> = input
        .fee_ids
        .as_ref()
        .map(|ids| ids.iter().copied().collect());
    let offered_projects: Vec<i64> = if no_project {
        Vec::new()
    } else {
        project_ids.clone()
    };
    let mut offered_costs = Vec::new();
    let mut offered_fees = Vec::new();
    if !no_project {
        for project in &offered_projects {
            offered_costs.extend(twb_prices::projectcosts::unbilled(tx, *project)?);
            offered_fees.extend(twb_prices::fees::unbilled(tx, &[*project], Some(id))?);
        }
        offered_fees.retain(|f| to.is_none_or(|end| f.fee_date <= end));
    }
    let offered_expenses = twb_expenses::invoice::expenses_query(
        tx,
        &twb_expenses::invoice::ExpenseQuery {
            project_ids: offered_projects.clone(),
            start: from,
            end: to,
            client_id: Some(inv.client_id),
            client_entries: client_entries || no_project,
            invoice_id: Some(id),
            keep_own: true,
        },
    )?
    .into_iter()
    .filter(|e| e.billable)
    .collect::<Vec<_>>();

    let default_on = scope_changed;
    // Expenses: remove those let go, add those ticked.
    let billed_expenses: BTreeSet<i64> = {
        let mut q = tx.prepare("SELECT id FROM expenses WHERE invoice_id = ?1")?;
        let rows = q.query_map([id], |x| x.get(0))?;
        rows.collect::<twb_core::rusqlite::Result<_>>()?
    };
    let wanted_expenses: BTreeSet<i64> = match &desired_expenses {
        Some(set) => set.clone(),
        None if default_on => offered_expenses
            .iter()
            .filter(|e| e.invoice_id.is_none())
            .map(|e| e.id)
            .collect(),
        None => billed_expenses.clone(),
    };
    for expense in &billed_expenses {
        if !wanted_expenses.contains(expense) {
            draft::remove_expense(tx, id, *expense)?;
        }
    }
    let to_add_expenses: Vec<i64> = wanted_expenses
        .iter()
        .copied()
        .filter(|e| !billed_expenses.contains(e))
        .filter(|e| offered_expenses.iter().any(|x| x.id == *e))
        .collect();
    if !to_add_expenses.is_empty() {
        draft::add_expenses(tx, user, id, &to_add_expenses)?;
    }

    // Project costs.
    let billed_costs: BTreeSet<i64> = {
        let mut q = tx.prepare("SELECT id FROM project_costs WHERE invoice_id = ?1")?;
        let rows = q.query_map([id], |x| x.get(0))?;
        rows.collect::<twb_core::rusqlite::Result<_>>()?
    };
    let wanted_costs: BTreeSet<i64> = match &desired_costs {
        Some(set) => set.clone(),
        None if default_on => offered_costs
            .iter()
            .filter(|c| c.invoice_id.is_none())
            .map(|c| c.id)
            .collect(),
        None => billed_costs.clone(),
    };
    let remove_costs: Vec<i64> = billed_costs
        .iter()
        .copied()
        .filter(|c| !wanted_costs.contains(c))
        .collect();
    if !remove_costs.is_empty() {
        draft::remove_costs(tx, id, &remove_costs)?;
    }
    let add_costs: Vec<i64> = wanted_costs
        .iter()
        .copied()
        .filter(|c| !billed_costs.contains(c))
        .filter(|c| offered_costs.iter().any(|x| x.id == *c))
        .collect();
    if !add_costs.is_empty() {
        let layout_choice = input
            .costs_layout
            .as_deref()
            .or(inv.costs_layout.as_deref());
        draft::add_costs(tx, user, id, &add_costs, layout_choice)?;
    } else if let Some(layout_choice) = input.costs_layout.as_deref() {
        draft::regroup_costs(tx, user, id, layout_choice, true)?;
    }

    // Fixed fees.
    let billed_fees: BTreeSet<i64> = {
        let mut q = tx.prepare("SELECT id FROM project_fees WHERE invoice_id = ?1")?;
        let rows = q.query_map([id], |x| x.get(0))?;
        rows.collect::<twb_core::rusqlite::Result<_>>()?
    };
    let wanted_fees: BTreeSet<i64> = match &desired_fees {
        Some(set) => set.clone(),
        None if default_on => offered_fees
            .iter()
            .filter(|f| f.invoice_id.is_none())
            .map(|f| f.id)
            .collect(),
        None => billed_fees.clone(),
    };
    for fee_id in &billed_fees {
        if !wanted_fees.contains(fee_id) {
            let fee = twb_prices::fees::get(tx, *fee_id)?;
            if let Some(line) = fee.invoice_item_id {
                twb_prices::fees::release_lines(tx, &[line])?;
                tx.execute(
                    "DELETE FROM invoice_items WHERE id = ?1 AND invoice_id = ?2",
                    params![line, id],
                )?;
            }
        }
    }
    let add_fees: Vec<i64> = wanted_fees
        .iter()
        .copied()
        .filter(|f| !billed_fees.contains(f))
        .filter(|f| offered_fees.iter().any(|x| x.id == *f))
        .collect();
    if !add_fees.is_empty() {
        draft::add_fees(tx, user, id, &add_fees)?;
    }

    // Lines typed by hand marked Remove.
    for line in &input.remove_line_ids {
        let item = match store::item(tx, id, *line) {
            Ok(item) => item,
            Err(_) => continue,
        };
        if matches!(item.kind.as_str(), "manual" | "manual_hours")
            && !item
                .time_entry_ids
                .as_deref()
                .map(|t| !t.is_empty())
                .unwrap_or(false)
        {
            twb_prices::fees::release_lines(tx, &[*line])?;
            tx.execute(
                "DELETE FROM invoice_items WHERE id = ?1 AND invoice_id = ?2",
                params![line, id],
            )?;
        }
    }

    let after_inv = crate::calc::recalculate(tx, id)?;
    if let Some(project) = primary
        && hours_changed
    {
        let _ = project;
    }
    Ok((after_inv, warnings))
}
