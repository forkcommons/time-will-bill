//! Time on bills: which hours a bill may take, the lines made of them, the links that mark them as
//! billed, and giving them back (old `app/services/invoice_time_service.py`).

use std::collections::{BTreeMap, BTreeSet, HashMap};

use serde::Serialize;
use ts_rs::TS;
use twb_core::rusqlite::{OptionalExtension, params};
use twb_core::{Date, Dec4, Error, Instant, Reader, Result, Tx, User};
use twb_prices::PriceQuery;

use crate::lines::{self, EntryText};
use crate::math::{self, Layout, Named};
use crate::store::{self, Invoice, Item};

/// One time entry as a bill reads it.
#[derive(Debug, Clone, Serialize, TS)]
pub struct BillEntry {
    pub id: i64,
    pub user_id: i64,
    pub person: String,
    pub project_id: Option<i64>,
    pub project: Option<String>,
    pub task_id: Option<i64>,
    pub task: Option<String>,
    pub client_id: Option<i64>,
    pub date: Date,
    pub start_time: Instant,
    pub notes: Option<String>,
    pub duration_seconds: i64,
    #[serde(skip)]
    #[ts(skip)]
    pub saved_rate: Option<Dec4>,
}

const ENTRY_SELECT: &str =
    "SELECT t.id, t.user_id, coalesce(nullif(trim(u.full_name), ''), u.username),
    t.project_id, p.name, t.task_id, k.name, coalesce(t.client_id, p.client_id), t.work_date,
    t.start_time, t.notes, coalesce(t.duration_seconds, 0), t.billable_rate
  FROM time_entries t JOIN users u ON u.id = t.user_id
  LEFT JOIN projects p ON p.id = t.project_id LEFT JOIN tasks k ON k.id = t.task_id";

/// Billable, finished, not marked paid, on no bill, not on a fixed fee project.
const UNBILLED: &str = "t.billable = 1 AND t.end_time IS NOT NULL AND coalesce(t.paid, 0) = 0
  AND NOT EXISTS (SELECT 1 FROM invoice_time_links l WHERE l.time_entry_id = t.id AND l.released_at IS NULL)
  AND NOT EXISTS (SELECT 1 FROM projects f WHERE f.id = t.project_id AND f.is_fixed_fee = 1)";

fn read_entry(x: &twb_core::rusqlite::Row) -> twb_core::rusqlite::Result<BillEntry> {
    Ok(BillEntry {
        id: x.get(0)?,
        user_id: x.get(1)?,
        person: x.get(2)?,
        project_id: x.get(3)?,
        project: x.get(4)?,
        task_id: x.get(5)?,
        task: x.get(6)?,
        client_id: x.get(7)?,
        date: x.get(8)?,
        start_time: x.get(9)?,
        notes: x.get(10)?,
        duration_seconds: x.get(11)?,
        saved_rate: x.get(12)?,
    })
}

/// The entries of `ids`, oldest first.
pub fn entries(r: &Reader, ids: &[i64]) -> Result<Vec<BillEntry>> {
    let mut q = r.prepare(&format!(
        "{ENTRY_SELECT} WHERE t.id IN (SELECT value FROM json_each(?1)) ORDER BY t.start_time, t.id"
    ))?;
    let rows = q.query_map([twb_core::serde_json::to_string(ids)?], read_entry)?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

/// The entries a line shows now: its links that were not given back (a cancelled bill gave all of
/// them back, so it shows none).
pub fn line_entries(r: &Reader, item_id: i64) -> Result<Vec<BillEntry>> {
    let mut q = r.prepare(
        "SELECT time_entry_id FROM invoice_time_links
         WHERE invoice_item_id = ?1 AND released_at IS NULL ORDER BY id",
    )?;
    let ids: Vec<i64> = q
        .query_map([item_id], |x| x.get(0))?
        .collect::<twb_core::rusqlite::Result<_>>()?;
    entries(r, &ids)
}

/// Where the hours of a bill may come from.
#[derive(Debug, Clone, Default)]
pub struct Reach {
    pub project_ids: Vec<i64>,
    /// Hours logged on this client without a project.
    pub client_entries: Option<i64>,
    pub from: Option<Date>,
    pub to: Option<Date>,
}

/// The unbilled hours in reach, oldest first.
pub fn unbilled(r: &Reader, reach: &Reach) -> Result<Vec<BillEntry>> {
    let mut q = r.prepare(&format!(
        "{ENTRY_SELECT} WHERE {UNBILLED}
           AND (t.project_id IN (SELECT value FROM json_each(?1))
                OR (?2 IS NOT NULL AND t.project_id IS NULL AND t.client_id = ?2))
           AND (?3 IS NULL OR t.work_date >= ?3) AND (?4 IS NULL OR t.work_date <= ?4)
         ORDER BY t.start_time, t.id"
    ))?;
    let rows = q.query_map(
        params![
            twb_core::serde_json::to_string(&reach.project_ids)?,
            reach.client_entries,
            reach.from,
            reach.to
        ],
        read_entry,
    )?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

/// The projects of a client that this person may bill.
pub fn client_project_ids(r: &Reader, user: &User, client: i64) -> Result<Vec<i64>> {
    let scope = user.scope(r)?;
    let mut q = r.prepare("SELECT id FROM projects WHERE client_id = ?1 ORDER BY id")?;
    let ids: Vec<i64> = q
        .query_map([client], |x| x.get(0))?
        .collect::<twb_core::rusqlite::Result<_>>()?;
    Ok(ids
        .into_iter()
        .filter(|id| scope.allows_project(*id))
        .collect())
}

/// Time without a project is not for a person who is limited to some projects.
pub fn may_bill_client_time(r: &Reader, user: &User) -> Result<bool> {
    Ok(user.scope(r)?.projects.is_none())
}

/// What a bill may take: its client's projects and hours; a bill without a project only the hours
/// logged straight on its client.
pub fn reach_of(r: &Reader, user: &User, inv: &Invoice) -> Result<Reach> {
    let client_entries = may_bill_client_time(r, user)?.then_some(inv.client_id);
    let project_ids = match inv.project_id {
        None => Vec::new(),
        Some(project) => {
            let mut ids = client_project_ids(r, user, inv.client_id)?;
            if !ids.contains(&project) && user.scope(r)?.allows_project(project) {
                ids.push(project);
            }
            ids
        }
    };
    Ok(Reach {
        project_ids,
        client_entries,
        from: None,
        to: None,
    })
}

/// Why this hour cannot go on the bill, in a few words.
fn why_not(r: &Reader, id: i64) -> Result<String> {
    let row: Option<(bool, bool, bool, Option<String>)> = r
        .query_row(
            "SELECT t.end_time IS NULL, coalesce(t.paid, 0), t.billable,
               (SELECT i.invoice_number FROM invoice_time_links l JOIN invoices i ON i.id = l.invoice_id
                 WHERE l.time_entry_id = t.id AND l.released_at IS NULL LIMIT 1)
             FROM time_entries t WHERE t.id = ?1",
            [id],
            |x| Ok((x.get(0)?, x.get(1)?, x.get(2)?, x.get(3)?)),
        )
        .optional()?;
    Ok(match row {
        None => "not found".into(),
        Some((true, ..)) => "timer running".into(),
        Some((_, _, _, Some(number))) => format!("on invoice {number}"),
        Some((_, true, ..)) => "marked paid outside an invoice".into(),
        Some((_, _, false, _)) => "non-billable".into(),
        Some(_) => "not on this invoice's project or client".into(),
    })
}

pub(crate) fn refused(r: &Reader, ids: &[i64]) -> Result<Error> {
    let mut reasons = Vec::new();
    for id in ids.iter().take(5) {
        reasons.push(format!("entry {id}: {}", why_not(r, *id)?));
    }
    Ok(Error::conflict(format!(
        "These time entries cannot be billed: {}",
        reasons.join("; ")
    )))
}

/// The hourly price of an hour as a bill line keeps it; `None`: nobody has one.
pub fn rate_of(r: &Reader, e: &BillEntry) -> Result<Option<Dec4>> {
    let q = PriceQuery {
        user_id: e.user_id,
        project_id: e.project_id,
        client_id: e.client_id,
        task_id: e.task_id,
        work_date: e.date,
    };
    match twb_prices::entry_rate(r, e.saved_rate, &q)? {
        Some(rate) => Ok(Some(twb_prices::bill_rate(rate)?)),
        None => Ok(None),
    }
}

fn text_of(e: &BillEntry) -> EntryText {
    EntryText {
        id: e.id,
        date: Some(e.date),
        start: Some(e.start_time),
        project: e.project.clone(),
        task: e.task.clone(),
        person: Some(e.person.clone()),
        note: e.notes.clone(),
    }
}

/// The group of an entry in a layout, without its rate.
fn group_of(layout: Layout, e: &BillEntry) -> (Option<i64>, Option<i64>, Option<i64>, Option<i64>) {
    let task = (
        e.task_id,
        if e.task_id.is_none() {
            e.project_id
        } else {
            None
        },
    );
    match layout {
        Layout::Detailed => (Some(e.id), None, None, None),
        Layout::Person => (None, None, None, Some(e.user_id)),
        Layout::TaskPerson => (None, task.0, task.1, Some(e.user_id)),
        Layout::Project => (None, None, e.project_id, None),
        Layout::Task | Layout::None => (None, task.0, task.1, None),
    }
}

fn name_of(r: &Reader, project: Option<i64>) -> Result<Option<String>> {
    let Some(id) = project else { return Ok(None) };
    Ok(
        r.query_row("SELECT name FROM projects WHERE id = ?1", [id], |x| {
            x.get(0)
        })
        .optional()?,
    )
}

/// The layout and template for new lines: the ones asked for, else the last ones of the project,
/// else the office setting.
pub fn layout_for(
    r: &Reader,
    project: Option<i64>,
    layout: Option<&str>,
    template: Option<&str>,
) -> Result<(Layout, String)> {
    if lines::template_problem(template).is_some() {
        return Err(Error::field(
            "line_template",
            "The line text has an unknown placeholder. Use {date}, {project}, {task}, {person} or {note}.",
        ));
    }
    let asked = match layout.map(str::trim).filter(|s| !s.is_empty()) {
        Some(text) => Some(
            Layout::parse(text).ok_or_else(|| Error::field("hours_layout", "Unknown layout."))?,
        ),
        None => None,
    };
    // What the project's last bill used; before that, what the old program kept on the project.
    let mut last: Option<(Option<String>, Option<String>)> = None;
    if let Some(id) = project {
        last = r
            .query_row(
                "SELECT hours_layout, line_template FROM invoices WHERE project_id = ?1
                   AND hours_layout IS NOT NULL AND hours_layout <> 'none' ORDER BY id DESC LIMIT 1",
                [id],
                |x| Ok((x.get(0)?, x.get(1)?)),
            )
            .optional()?;
        if last.is_none() {
            last = r
                .query_row(
                    "SELECT last_hours_layout, last_line_template FROM projects WHERE id = ?1",
                    [id],
                    |x| Ok((x.get(0)?, x.get(1)?)),
                )
                .optional()?;
        }
    }
    let (last_layout, last_template) = last.unwrap_or_default();
    let last_layout = last_layout
        .as_deref()
        .and_then(Layout::parse)
        .filter(|l| *l != Layout::None);
    let chosen = match asked.or(last_layout) {
        Some(l) => l,
        None if r.setting::<bool>("invoice_group_time_entries")? => Layout::Task,
        None => Layout::Detailed,
    };
    let text = lines::normalize_template(template)
        .or_else(|| {
            (last_layout == Some(chosen))
                .then(|| lines::normalize_template(last_template.as_deref()))
                .flatten()
        })
        .unwrap_or_else(|| lines::default_template(chosen).to_owned());
    Ok((chosen, text))
}

/// Whether an earlier bill of the project, or the project itself, says how its hours are grouped.
pub fn has_last_layout(r: &Reader, project: Option<i64>) -> Result<bool> {
    let Some(project) = project else {
        return Ok(false);
    };
    Ok(r.query_row(
        "SELECT EXISTS (SELECT 1 FROM invoices WHERE project_id = ?1
                          AND hours_layout IS NOT NULL AND hours_layout <> 'none')
             OR EXISTS (SELECT 1 FROM projects WHERE id = ?1
                          AND coalesce(last_hours_layout, '') NOT IN ('', 'none'))",
        [project],
        |x| x.get(0),
    )?)
}

/// A line made of hours, ready to store, with the hours each entry gave.
pub struct PlannedLine {
    pub item: Item,
    pub entries: Vec<BillEntry>,
    pub hours: Vec<Dec4>,
}

pub struct Planned {
    pub lines: Vec<PlannedLine>,
    pub warnings: Vec<String>,
    /// Entries too short for a line: they stay unbilled.
    pub short: Vec<i64>,
}

/// Hours without a rate: `(project, person)` to (whom to name, hours, entries).
type NoRate = BTreeMap<(Option<i64>, i64), (String, Dec4, Vec<i64>)>;

/// The lines these entries become. `billed`: the hours billed of each entry (after prepaid hours).
pub fn plan(
    r: &Reader,
    inv: &Invoice,
    entries: &[BillEntry],
    billed: &HashMap<i64, Dec4>,
    layout: Layout,
    template: &str,
) -> Result<Planned> {
    let date_format: String = r.setting("date_format")?;
    let pattern = lines::date_pattern(&date_format);
    let project_name = name_of(r, inv.project_id)?;
    let mut rated = Vec::new();
    let mut without = NoRate::new();
    let mut by_id = HashMap::new();
    for e in entries {
        let hours = billed.get(&e.id).copied().unwrap_or(Dec4::ZERO);
        if hours <= Dec4::ZERO {
            continue;
        }
        let rate = rate_of(r, e)?;
        if rate.is_none() {
            let target = [
                e.project.as_deref().or(project_name.as_deref()),
                Some(e.person.as_str()),
            ]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" / ");
            let slot = without.entry((e.project_id, e.user_id)).or_insert((
                target,
                Dec4::ZERO,
                Vec::new(),
            ));
            slot.1 = slot.1.add(hours.round_to(2)?)?;
            slot.2.push(e.id);
        }
        by_id.insert(e.id, e);
        rated.push(math::Entry {
            id: e.id,
            hours,
            rate: rate.unwrap_or(Dec4::ZERO),
            task: e.task_id.map(|id| Named {
                id,
                name: e.task.clone().unwrap_or_default(),
            }),
            person: Named {
                id: e.user_id,
                name: e.person.clone(),
            },
            project: e.project_id.map(|id| Named {
                id,
                name: e.project.clone().unwrap_or_default(),
            }),
            start: Some(e.start_time),
        });
    }
    let grouped = math::group_hours(layout, &rated)?;
    let mut out = Vec::new();
    for (position, line) in grouped.lines.iter().enumerate() {
        let members: Vec<BillEntry> = line
            .entry_ids
            .iter()
            .filter_map(|id| by_id.get(id).map(|e| (*e).clone()))
            .collect();
        let texts: Vec<EntryText> = members.iter().map(text_of).collect();
        let refs: Vec<&EntryText> = texts.iter().collect();
        let suffix = if line.split_by_rate {
            lines::rate_suffix(line.unit_price, &inv.currency_code)
        } else {
            String::new()
        };
        let mut item = store::blank_item(inv.id, i64::try_from(position).unwrap_or(0));
        item.description = lines::describe(
            Some(template),
            layout,
            &refs,
            pattern,
            project_name.as_deref(),
            &suffix,
        );
        item.quantity = line.quantity;
        item.unit_price = line.unit_price;
        item.time_entry_ids = Some(ids_text(&line.entry_ids));
        item.kind = "time".into();
        let hours = members
            .iter()
            .map(|e| billed.get(&e.id).copied().unwrap_or(Dec4::ZERO).round_to(2))
            .collect::<Result<Vec<_>>>()?;
        out.push(PlannedLine {
            item,
            entries: members,
            hours,
        });
    }
    let warnings = without
        .into_values()
        .filter(|(_, _, ids)| !ids.iter().all(|id| grouped.left_out.contains(id)))
        .map(|(target, hours, _)| {
            format!(
                "{} h were added at 0: no hourly rate for {target}",
                hours.format(2).unwrap_or_else(|_| hours.to_string())
            )
        })
        .collect();
    Ok(Planned {
        lines: out,
        warnings,
        short: grouped.left_out,
    })
}

pub(crate) fn ids_text(ids: &[i64]) -> String {
    ids.iter().map(i64::to_string).collect::<Vec<_>>().join(",")
}

/// Marks an hour as billed on this bill (and this line; `None`: covered by prepaid hours).
pub(crate) fn link(
    tx: &Tx,
    invoice: i64,
    item: Option<i64>,
    entry: i64,
    hours: Dec4,
    user: i64,
) -> Result<()> {
    tx.execute(
        "INSERT INTO invoice_time_links (time_entry_id, invoice_id, invoice_item_id, hours, created_at, created_by)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![entry, invoice, item, hours, tx.now(), user],
    )?;
    Ok(())
}

/// The entries a bill holds now; `with_line`: not those that only prepaid hours cover.
pub fn linked(r: &Reader, invoice: i64, with_line: bool) -> Result<Vec<i64>> {
    let mut q = r.prepare(
        "SELECT time_entry_id FROM invoice_time_links WHERE invoice_id = ?1 AND released_at IS NULL
           AND (?2 = 0 OR invoice_item_id IS NOT NULL) ORDER BY id",
    )?;
    let ids: Vec<i64> = q
        .query_map(params![invoice, with_line], |x| x.get(0))?
        .collect::<twb_core::rusqlite::Result<_>>()?;
    let mut seen = BTreeSet::new();
    Ok(ids.into_iter().filter(|id| seen.insert(*id)).collect())
}

/// What [`add_entries`] did.
#[derive(Debug, Clone, Default, Serialize, TS)]
pub struct AddedHours {
    pub new_lines: usize,
    pub entries: usize,
    pub prepaid_hours: Dec4,
    pub warnings: Vec<String>,
}

/// Puts time entries on a draft: prepaid hours first, then lines (or, with `join`, into the
/// matching lines that are there), then the links that mark them as billed.
#[allow(clippy::too_many_arguments)]
pub fn add_entries(
    tx: &Tx,
    user: &User,
    invoice: i64,
    ids: &[i64],
    layout: Option<&str>,
    template: Option<&str>,
    join: bool,
) -> Result<AddedHours> {
    let inv = store::get(tx, invoice)?;
    store::require_draft(&inv)?;
    let mut wanted = ids.to_vec();
    wanted.sort_unstable();
    wanted.dedup();
    // Joining the lines that are there ("Add to matching lines") keeps the draft's own layout and
    // template; new lines for the rest use them too.
    let (layout, template) = if join && layout.is_none() && template.is_none() {
        let own_layout = inv.hours_layout.as_deref().filter(|l| *l != "none");
        layout_for(tx, inv.project_id, own_layout, inv.line_template.as_deref())?
    } else {
        layout_for(tx, inv.project_id, layout, template)?
    };
    let mut out = AddedHours::default();
    if wanted.is_empty() || layout == Layout::None {
        set_layout(tx, invoice, layout, &template)?;
        return Ok(out);
    }
    let allowed: BTreeSet<i64> = unbilled(tx, &reach_of(tx, user, &inv)?)?
        .into_iter()
        .map(|e| e.id)
        .collect();
    let refused_ids: Vec<i64> = wanted
        .iter()
        .copied()
        .filter(|id| !allowed.contains(id))
        .collect();
    if !refused_ids.is_empty() {
        return Err(refused(tx, &refused_ids)?);
    }
    let elsewhere = twb_prices::prepaid::used_elsewhere(tx, invoice, &wanted)?;
    if !elsewhere.is_empty() {
        wanted.retain(|id| !elsewhere.contains(id));
        out.warnings.push(format!(
            "{} time entries were left out: their prepaid hours are on another invoice.",
            elsewhere.len()
        ));
    }
    let keep = linked(tx, invoice, false)?;
    let processed = twb_prices::prepaid::process(tx, inv.client_id, &wanted, Some(invoice), &keep)?;
    let billed: HashMap<i64, Dec4> = processed
        .iter()
        .map(|p| (p.entry_id, p.billable_hours))
        .collect();
    out.prepaid_hours = Dec4::sum(processed.iter().map(|p| p.prepaid_hours))?;
    let found = entries(tx, &wanted)?;
    let planned = plan(tx, &inv, &found, &billed, layout, &template)?;
    let mut short = planned.short.clone();
    short.extend(
        processed
            .iter()
            .filter(|p| p.billable_hours.is_zero() && p.prepaid_hours.is_zero())
            .map(|p| p.entry_id),
    );
    out.warnings.extend(planned.warnings.clone());

    let d = inv.decimals();
    let existing = if join {
        store::items(tx, invoice)?
    } else {
        Vec::new()
    };
    let mut position = store::next_position(tx, invoice)?;
    for line in planned.lines {
        let first = &line.entries[0];
        let mut target: Option<Item> = None;
        for item in existing.iter().filter(|i| i.kind == "time") {
            if item.unit_price != line.item.unit_price {
                continue;
            }
            let members = entries(tx, &item.entry_ids())?;
            if members
                .first()
                .is_some_and(|m| group_of(layout, m) == group_of(layout, first))
            {
                target = Some(item.clone());
                break;
            }
        }
        let item_id = match target {
            Some(old) => {
                let mut item = store::item(tx, invoice, old.id)?;
                let mut all = item.entry_ids();
                all.extend(line.entries.iter().map(|e| e.id));
                item.time_entry_ids = Some(ids_text(&all));
                item.quantity = item.quantity.add(line.item.quantity)?;
                if !item.description_edited {
                    let members = entries(tx, &all)?;
                    let texts: Vec<EntryText> = members.iter().map(text_of).collect();
                    let refs: Vec<&EntryText> = texts.iter().collect();
                    let date_format: String = tx.setting("date_format")?;
                    item.description = lines::describe(
                        inv.line_template.as_deref().or(Some(&template)),
                        layout,
                        &refs,
                        lines::date_pattern(&date_format),
                        name_of(tx, inv.project_id)?.as_deref(),
                        "",
                    );
                }
                store::save_item(tx, &item, d)?;
                item.id
            }
            None => {
                let mut item = line.item.clone();
                item.position = position;
                position += 1;
                out.new_lines += 1;
                store::insert_item(tx, &item, d)?
            }
        };
        for (entry, hours) in line.entries.iter().zip(&line.hours) {
            link(tx, invoice, Some(item_id), entry.id, *hours, user.id)?;
            out.entries += 1;
        }
    }
    // Hours that prepaid hours cover in full: on the bill, on no line.
    for p in &processed {
        if p.billable_hours.is_zero() && !p.prepaid_hours.is_zero() && !short.contains(&p.entry_id)
        {
            link(tx, invoice, None, p.entry_id, p.prepaid_hours, user.id)?;
            out.entries += 1;
        }
    }
    if !short.is_empty() {
        out.warnings.push(lines::short_entries_message(short.len()));
    }
    set_layout(tx, invoice, layout, &template)?;
    Ok(out)
}

pub(crate) fn set_layout(tx: &Tx, invoice: i64, layout: Layout, template: &str) -> Result<()> {
    tx.execute(
        "UPDATE invoices SET hours_layout = ?1, line_template = ?2 WHERE id = ?3",
        params![
            layout.name(),
            lines::normalize_template(Some(template)),
            invoice
        ],
    )?;
    Ok(())
}

/// Lets go of the links of these lines and returns their entries with the linked hours.
pub(crate) fn detach(tx: &Tx, invoice: i64, items: &[i64]) -> Result<BTreeMap<i64, Dec4>> {
    let list = twb_core::serde_json::to_string(items)?;
    let mut out = BTreeMap::new();
    {
        let mut q = tx.prepare(
            "SELECT time_entry_id, hours FROM invoice_time_links
             WHERE invoice_id = ?1 AND invoice_item_id IN (SELECT value FROM json_each(?2))
               AND released_at IS NULL ORDER BY id",
        )?;
        for row in q.query_map(params![invoice, list], |x| {
            Ok((x.get::<_, i64>(0)?, x.get::<_, Dec4>(1)?))
        })? {
            let (id, hours) = row?;
            out.insert(id, hours);
        }
    }
    tx.execute(
        "DELETE FROM invoice_time_links WHERE invoice_id = ?1
           AND invoice_item_id IN (SELECT value FROM json_each(?2))",
        params![invoice, list],
    )?;
    Ok(out)
}

/// Gives back the prepaid hours of entries that are on no line of the draft any more.
pub(crate) fn release_dropped(tx: &Tx, invoice: i64, ids: &[i64]) -> Result<Dec4> {
    let on_lines: BTreeSet<i64> = linked(tx, invoice, true)?.into_iter().collect();
    let dropped: Vec<i64> = ids
        .iter()
        .copied()
        .filter(|id| !on_lines.contains(id))
        .collect();
    if dropped.is_empty() {
        return Ok(Dec4::ZERO);
    }
    let list = twb_core::serde_json::to_string(&dropped)?;
    tx.execute(
        "DELETE FROM invoice_time_links WHERE invoice_id = ?1 AND invoice_item_id IS NULL
           AND time_entry_id IN (SELECT value FROM json_each(?2))",
        params![invoice, list],
    )?;
    twb_prices::prepaid::release(tx, invoice, &dropped)
}

/// Entries of the draft's period that were logged after the draft was made.
pub fn new_entries(r: &Reader, user: &User, inv: &Invoice) -> Result<Vec<BillEntry>> {
    let (Some(from), Some(to)) = (inv.period_start, inv.period_end) else {
        return Ok(Vec::new());
    };
    let mut reach = reach_of(r, user, inv)?;
    (reach.from, reach.to) = (Some(from), Some(to));
    let mut q = r.prepare("SELECT id FROM time_entries WHERE created_at > ?1")?;
    let newer: BTreeSet<i64> = q
        .query_map([inv.created_at], |x| x.get(0))?
        .collect::<twb_core::rusqlite::Result<_>>()?;
    Ok(unbilled(r, &reach)?
        .into_iter()
        .filter(|e| newer.contains(&e.id))
        .collect())
}

/// Builds the time lines of a draft again from the same entries and hours. With `keep_edited` a
/// line changed by hand stays as it is, with its entries.
pub fn regroup(
    tx: &Tx,
    user: &User,
    invoice: i64,
    layout: Option<&str>,
    template: Option<&str>,
    keep_edited: bool,
) -> Result<AddedHours> {
    let inv = store::get(tx, invoice)?;
    store::require_draft(&inv)?;
    let asked = layout.map(str::trim).filter(|s| !s.is_empty());
    let current = inv.hours_layout.as_deref().filter(|l| *l != "none");
    let chosen = asked.or(current);
    let template = template.map(str::to_owned).or_else(|| {
        (chosen == inv.hours_layout.as_deref())
            .then(|| inv.line_template.clone())
            .flatten()
    });
    let (layout, template) = layout_for(tx, inv.project_id, chosen, template.as_deref())?;
    if layout == Layout::None {
        return Err(Error::field(
            "hours_layout",
            "Choose how the hours are grouped.",
        ));
    }
    let items = store::items(tx, invoice)?;
    let rebuilt: Vec<&Item> = items
        .iter()
        .filter(|i| i.kind == "time" && !(keep_edited && i.edited()))
        .collect();
    let ids: Vec<i64> = rebuilt.iter().map(|i| i.id).collect();
    // Entries without the second tax stay without it.
    let mut no_second: BTreeSet<i64> = BTreeSet::new();
    for item in rebuilt.iter().filter(|i| !i.tax2_applies) {
        no_second.extend(item.entry_ids());
    }
    let hours = detach(tx, invoice, &ids)?;
    let entry_ids: Vec<i64> = hours.keys().copied().collect();
    let found = entries(tx, &entry_ids)?;
    let billed: HashMap<i64, Dec4> = hours.into_iter().collect();
    let first_position = rebuilt.first().map(|i| i.position);
    for id in &ids {
        tx.execute("DELETE FROM invoice_items WHERE id = ?1", [id])?;
    }
    // Two groups: with and without the second tax.
    let mut planned = Vec::new();
    let mut warnings = Vec::new();
    for applies in [true, false] {
        let subset: Vec<BillEntry> = found
            .iter()
            .filter(|e| no_second.contains(&e.id) != applies)
            .cloned()
            .collect();
        if subset.is_empty() {
            continue;
        }
        let part = plan(tx, &inv, &subset, &billed, layout, &template)?;
        warnings.extend(part.warnings);
        for mut line in part.lines {
            line.item.tax2_applies = applies;
            planned.push(line);
        }
    }
    let d = inv.decimals();
    let mut order: Vec<i64> = Vec::new();
    let mut new_ids = Vec::new();
    for line in &planned {
        let item_id = store::insert_item(tx, &line.item, d)?;
        new_ids.push(item_id);
        for (entry, hours) in line.entries.iter().zip(&line.hours) {
            link(tx, invoice, Some(item_id), entry.id, *hours, user.id)?;
        }
    }
    let mut placed = false;
    for item in &items {
        if ids.contains(&item.id) {
            if !placed && Some(item.position) == first_position {
                order.extend(&new_ids);
                placed = true;
            }
            continue;
        }
        order.push(item.id);
    }
    if !placed {
        order.extend(&new_ids);
    }
    for (position, id) in order.iter().enumerate() {
        tx.execute(
            "UPDATE invoice_items SET position = ?1 WHERE id = ?2",
            params![i64::try_from(position).unwrap_or(0), id],
        )?;
    }
    set_layout(tx, invoice, layout, &template)?;
    Ok(AddedHours {
        new_lines: planned.len(),
        entries: found.len(),
        prepaid_hours: Dec4::ZERO,
        warnings,
    })
}

/// Writes the descriptions of the time lines again from a template; lines stay as they are.
pub fn apply_template(
    tx: &Tx,
    invoice: i64,
    template: Option<&str>,
    keep_edited: bool,
) -> Result<usize> {
    let inv = store::get(tx, invoice)?;
    store::require_draft(&inv)?;
    let layout = inv
        .hours_layout
        .as_deref()
        .and_then(Layout::parse)
        .filter(|l| *l != Layout::None)
        .unwrap_or(Layout::Task);
    let (_, template) = layout_for(tx, inv.project_id, Some(layout.name()), template)?;
    let date_format: String = tx.setting("date_format")?;
    let pattern = lines::date_pattern(&date_format);
    let project = name_of(tx, inv.project_id)?;
    let mut with_entries = Vec::new();
    for item in store::items(tx, invoice)? {
        if item.kind != "time" {
            continue;
        }
        let members = entries(tx, &item.entry_ids())?;
        if !members.is_empty() {
            with_entries.push((item, members));
        }
    }
    let mut counts = HashMap::new();
    for (_, members) in &with_entries {
        *counts.entry(group_of(layout, &members[0])).or_insert(0) += 1;
    }
    let mut changed = 0;
    for (mut item, members) in with_entries {
        if keep_edited && item.description_edited {
            continue;
        }
        let texts: Vec<EntryText> = members.iter().map(text_of).collect();
        let refs: Vec<&EntryText> = texts.iter().collect();
        let suffix = if counts[&group_of(layout, &members[0])] > 1 {
            lines::rate_suffix(item.unit_price, &inv.currency_code)
        } else {
            String::new()
        };
        item.description = lines::describe(
            Some(&template),
            layout,
            &refs,
            pattern,
            project.as_deref(),
            &suffix,
        );
        item.description_edited = false;
        store::save_item(tx, &item, inv.decimals())?;
        changed += 1;
    }
    set_layout(tx, invoice, layout, &template)?;
    Ok(changed)
}

/// Takes one entry off a draft line: back to unbilled, or also marked non-billable. The line
/// follows: its hours, its text; without entries it goes, unless it was changed by hand.
pub fn remove_entry(
    tx: &Tx,
    invoice: i64,
    item_id: i64,
    entry: i64,
    non_billable: bool,
) -> Result<()> {
    let inv = store::get(tx, invoice)?;
    store::require_draft(&inv)?;
    let mut item = store::item(tx, invoice, item_id)?;
    let hours: Dec4 = tx
        .query_row(
            "SELECT hours FROM invoice_time_links WHERE invoice_id = ?1 AND invoice_item_id = ?2
               AND time_entry_id = ?3 AND released_at IS NULL",
            params![invoice, item_id, entry],
            |x| x.get(0),
        )
        .optional()?
        .ok_or_else(|| Error::not_found("This time entry is not on the line."))?;
    tx.execute(
        "DELETE FROM invoice_time_links WHERE invoice_id = ?1 AND invoice_item_id = ?2 AND time_entry_id = ?3",
        params![invoice, item_id, entry],
    )?;
    release_dropped(tx, invoice, &[entry])?;
    if non_billable {
        twb_time::billing::set_billable(tx, &[entry], false)?;
    }
    let left: Vec<i64> = item
        .entry_ids()
        .into_iter()
        .filter(|id| *id != entry)
        .collect();
    item.time_entry_ids = (!left.is_empty()).then(|| ids_text(&left));
    if item.quantity_edited {
        item.quantity = item.quantity.sub(hours.round_to(2)?)?.max(Dec4::ZERO);
    } else {
        let mut q = tx.prepare(
            "SELECT hours FROM invoice_time_links WHERE invoice_item_id = ?1 AND released_at IS NULL",
        )?;
        let rest: Vec<Dec4> = q
            .query_map([item_id], |x| x.get(0))?
            .collect::<twb_core::rusqlite::Result<_>>()?;
        item.quantity = Dec4::sum(rest)?;
    }
    if left.is_empty() {
        if !item.edited() {
            tx.execute("DELETE FROM invoice_items WHERE id = ?1", [item_id])?;
            return Ok(());
        }
        item.kind = "manual_hours".into();
    } else if !item.description_edited {
        let members = entries(tx, &left)?;
        let texts: Vec<EntryText> = members.iter().map(text_of).collect();
        let refs: Vec<&EntryText> = texts.iter().collect();
        let layout = inv
            .hours_layout
            .as_deref()
            .and_then(Layout::parse)
            .unwrap_or(Layout::Task);
        let date_format: String = tx.setting("date_format")?;
        item.description = lines::describe(
            inv.line_template.as_deref(),
            layout,
            &refs,
            lines::date_pattern(&date_format),
            name_of(tx, inv.project_id)?.as_deref(),
            "",
        );
    }
    store::save_item(tx, &item, inv.decimals())
}

/// Undoes "billed": everything this bill holds is free again. For a bill that is deleted (still a
/// draft) or cancelled (the bill stays: its goods are copied for their projects, and the time links
/// stay as history). Returns how many time links were released.
pub fn release_time(tx: &Tx, invoice: i64, reason: &str) -> Result<usize> {
    let inv = store::get(tx, invoice)?;
    let cancelled = !inv.is_draft();
    let ids = linked(tx, invoice, false)?;
    let released = tx.execute(
        "UPDATE invoice_time_links SET released_at = ?1, released_reason = ?2
         WHERE invoice_id = ?3 AND released_at IS NULL",
        params![tx.now(), reason, invoice],
    )?;
    twb_time::billing::release_paid(tx, &inv.invoice_number, &ids)?;
    twb_prices::costlines::release_invoice(tx, invoice)?;
    twb_prices::fees::release_invoice(tx, invoice)?;
    if cancelled {
        twb_prices::goods::hand_back(tx, invoice, None)?;
    } else {
        for good in twb_prices::goods::list(tx, None, Some(invoice), false)? {
            twb_prices::goods::remove_from_bill(tx, good.id)?;
        }
    }
    let mut q = tx.prepare("SELECT id FROM expenses WHERE invoice_id = ?1")?;
    let expenses: Vec<i64> = q
        .query_map([invoice], |x| x.get(0))?
        .collect::<twb_core::rusqlite::Result<_>>()?;
    for id in expenses {
        twb_expenses::invoice::unmark_as_invoiced(tx, id)?;
    }
    twb_prices::prepaid::release_invoice(tx, invoice)?;
    Ok(released)
}
