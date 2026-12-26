//! Goods sold besides hours (`extra_goods`): of a project, or of one bill only.

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use twb_core::rusqlite::{OptionalExtension, Row, params};
use twb_core::{Change, Dec4, Error, Instant, Reader, Result, Tx};

pub const CATEGORIES: [&str; 4] = ["product", "service", "material", "license"];

#[derive(Debug, Clone, Serialize, TS)]
pub struct Good {
    pub id: i64,
    pub project_id: Option<i64>,
    pub invoice_id: Option<i64>,
    pub name: String,
    pub description: Option<String>,
    pub category: String,
    pub quantity: Dec4,
    pub unit_price: Dec4,
    pub total_amount: Dec4,
    pub currency_code: String,
    pub billable: bool,
    pub sku: Option<String>,
    pub stock_item_id: Option<i64>,
    pub created_by: i64,
    pub created_at: Instant,
    pub updated_at: Instant,
    pub creator: Option<String>,
}

/// A field that is `None` is not sent.
#[derive(Debug, Clone, Default, Deserialize, TS)]
pub struct GoodInput {
    #[serde(default)]
    #[ts(optional)]
    pub name: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub description: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub category: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub quantity: Option<Dec4>,
    #[serde(default)]
    #[ts(optional)]
    pub unit_price: Option<Dec4>,
    #[serde(default)]
    #[ts(optional)]
    pub sku: Option<String>,
    #[serde(default)]
    #[ts(optional)]
    pub billable: Option<bool>,
}

/// Where a new good lives.
#[derive(Debug, Clone, Default)]
pub struct Place {
    pub project_id: Option<i64>,
    pub invoice_id: Option<i64>,
    pub currency_code: String,
    pub created_by: i64,
    pub stock_item_id: Option<i64>,
}

const SELECT: &str = "SELECT g.id, g.project_id, g.invoice_id, g.name, g.description, g.category, g.quantity,
    g.unit_price, g.total_amount, g.currency_code, g.billable, g.sku, g.stock_item_id, g.created_by, g.created_at,
    g.updated_at, u.username FROM extra_goods g LEFT JOIN users u ON u.id = g.created_by";

fn read(x: &Row) -> twb_core::rusqlite::Result<Good> {
    Ok(Good {
        id: x.get(0)?,
        project_id: x.get(1)?,
        invoice_id: x.get(2)?,
        name: x.get(3)?,
        description: x.get(4)?,
        category: x.get(5)?,
        quantity: x.get(6)?,
        unit_price: x.get(7)?,
        total_amount: x.get(8)?,
        currency_code: x.get(9)?,
        billable: x.get(10)?,
        sku: x.get(11)?,
        stock_item_id: x.get(12)?,
        created_by: x.get(13)?,
        created_at: x.get(14)?,
        updated_at: x.get(15)?,
        creator: x.get(16)?,
    })
}

pub fn get(r: &Reader, id: i64) -> Result<Good> {
    r.query_row(&format!("{SELECT} WHERE g.id = ?1"), [id], read)
        .optional()?
        .ok_or_else(|| Error::not_found("Good not found"))
}

/// The goods of a project and/or of a bill, newest first.
pub fn list(
    r: &Reader,
    project_id: Option<i64>,
    invoice_id: Option<i64>,
    billable_only: bool,
) -> Result<Vec<Good>> {
    let mut q = r.prepare(&format!(
        "{SELECT} WHERE (?1 IS NULL OR g.project_id = ?1) AND (?2 IS NULL OR g.invoice_id = ?2)
           AND (?3 = 0 OR g.billable = 1) ORDER BY g.created_at DESC, g.id DESC"
    ))?;
    let rows = q.query_map(params![project_id, invoice_id, billable_only], read)?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

pub fn total(goods: &[Good]) -> Result<Dec4> {
    Dec4::sum(goods.iter().map(|g| g.total_amount))
}

/// Total and number per category.
pub fn by_category(goods: &[Good]) -> Result<Vec<(String, Dec4, i64)>> {
    let mut out: Vec<(String, Dec4, i64)> = Vec::new();
    for g in goods {
        match out.iter_mut().find(|(c, ..)| *c == g.category) {
            Some(entry) => {
                entry.1 = entry.1.add(g.total_amount)?;
                entry.2 += 1;
            }
            None => out.push((g.category.clone(), g.total_amount, 1)),
        }
    }
    out.sort();
    Ok(out)
}

struct Values {
    name: String,
    description: Option<String>,
    category: String,
    quantity: Dec4,
    unit_price: Dec4,
    total: Dec4,
    sku: Option<String>,
    billable: bool,
}

fn text(value: &str, max: usize) -> Option<String> {
    Some(value.trim().chars().take(max).collect::<String>()).filter(|t| !t.is_empty())
}

/// The good's fields, checked; a field not sent keeps the old value.
fn values(input: &GoodInput, old: Option<&Good>) -> Result<Values> {
    let name = match (&input.name, old) {
        (Some(n), _) => text(n, 200),
        (None, Some(o)) => Some(o.name.clone()),
        (None, None) => None,
    }
    .ok_or_else(|| Error::field("name", "This field is required."))?;
    let category = match &input.category {
        Some(c) => {
            let c = c.trim().to_ascii_lowercase();
            if !CATEGORIES.contains(&c.as_str()) {
                return Err(Error::field(
                    "category",
                    "Please choose one of the categories.",
                ));
            }
            c
        }
        None => old.map_or_else(|| "product".into(), |o| o.category.clone()),
    };
    let number = |new: Option<Dec4>, old: Option<Dec4>, field: &str| -> Result<Dec4> {
        let value = new
            .or(old)
            .ok_or_else(|| Error::field(field, "This field is required."))?;
        if value.is_negative() {
            return Err(Error::field(field, "Enter zero or more."));
        }
        value.round_to(2)
    };
    let quantity = number(
        input.quantity,
        Some(old.map_or(Dec4::from_int(1)?, |o| o.quantity)),
        "quantity",
    )?;
    let unit_price = number(input.unit_price, old.map(|o| o.unit_price), "unit_price")?;
    Ok(Values {
        name,
        description: match &input.description {
            Some(d) => text(d, 2000),
            None => old.and_then(|o| o.description.clone()),
        },
        category,
        quantity,
        unit_price,
        total: quantity.mul_round(unit_price, 2)?,
        sku: match &input.sku {
            Some(s) => text(s, 100),
            None => old.and_then(|o| o.sku.clone()),
        },
        billable: input
            .billable
            .unwrap_or_else(|| old.is_none_or(|o| o.billable)),
    })
}

fn insert(tx: &Tx, v: &Values, place: &Place) -> Result<Good> {
    tx.execute(
        "INSERT INTO extra_goods (project_id, invoice_id, name, description, category, quantity, unit_price,
            total_amount, currency_code, billable, sku, stock_item_id, created_by, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?14)",
        params![
            place.project_id,
            place.invoice_id,
            v.name,
            v.description,
            v.category,
            v.quantity,
            v.unit_price,
            v.total,
            place.currency_code,
            v.billable,
            v.sku,
            place.stock_item_id,
            place.created_by,
            tx.now()
        ],
    )?;
    let good = get(tx, tx.last_insert_rowid())?;
    tx.log(Change::created("extra_good", good.id, &good.name).after(&good))?;
    Ok(good)
}

pub fn create(tx: &Tx, input: &GoodInput, place: &Place) -> Result<Good> {
    insert(tx, &values(input, None)?, place)
}

pub fn update(tx: &Tx, id: i64, input: &GoodInput) -> Result<Good> {
    let old = get(tx, id)?;
    let v = values(input, Some(&old))?;
    tx.execute(
        "UPDATE extra_goods SET name = ?1, description = ?2, category = ?3, quantity = ?4, unit_price = ?5,
            total_amount = ?6, sku = ?7, billable = ?8, updated_at = ?9 WHERE id = ?10",
        params![v.name, v.description, v.category, v.quantity, v.unit_price, v.total, v.sku, v.billable, tx.now(), id],
    )?;
    let good = get(tx, id)?;
    tx.log(
        Change::updated("extra_good", id, &good.name)
            .before(&old)
            .after(&good),
    )?;
    Ok(good)
}

pub fn delete(tx: &Tx, id: i64) -> Result<()> {
    let old = get(tx, id)?;
    tx.execute("DELETE FROM extra_goods WHERE id = ?1", [id])?;
    tx.log(Change::deleted("extra_good", id, &old.name).before(&old))
}

fn move_to(tx: &Tx, id: i64, invoice: Option<i64>) -> Result<()> {
    tx.execute(
        "UPDATE extra_goods SET invoice_id = ?1, updated_at = ?2 WHERE id = ?3",
        params![invoice, tx.now(), id],
    )?;
    Ok(())
}

/// Takes a good off a draft: a project's good goes back to its project (`true`), the bill's own is
/// deleted.
pub fn remove_from_bill(tx: &Tx, id: i64) -> Result<bool> {
    if get(tx, id)?.project_id.is_some() {
        move_to(tx, id, None)?;
        Ok(true)
    } else {
        delete(tx, id)?;
        Ok(false)
    }
}

/// Moves goods of the draft's projects onto it: billable, on no bill, in the bill's money. Others are
/// skipped. Returns (added, skipped).
pub fn add_to_bill(
    tx: &Tx,
    invoice: i64,
    project_ids: &[i64],
    good_ids: &[i64],
) -> Result<(usize, usize)> {
    let currency: String = tx.query_row(
        "SELECT currency_code FROM invoices WHERE id = ?1",
        [invoice],
        |x| x.get(0),
    )?;
    let mut wanted = good_ids.to_vec();
    wanted.sort_unstable();
    wanted.dedup();
    let mut added = 0;
    for &id in &wanted {
        added += tx.execute(
            "UPDATE extra_goods SET invoice_id = ?1, updated_at = ?2 WHERE id = ?3 AND invoice_id IS NULL
               AND billable = 1 AND upper(currency_code) = upper(?4)
               AND project_id IN (SELECT value FROM json_each(?5))",
            params![invoice, tx.now(), id, currency, serde_json::to_string(project_ids)?],
        )?;
    }
    Ok((added, wanted.len() - added))
}

/// The bill's own goods take its currency (after its currency changed). Returns how many changed.
pub fn sync_currency(tx: &Tx, invoice: i64) -> Result<usize> {
    Ok(tx.execute(
        "UPDATE extra_goods SET currency_code = (SELECT currency_code FROM invoices WHERE id = ?1)
         WHERE invoice_id = ?1 AND project_id IS NULL
           AND currency_code IS NOT (SELECT currency_code FROM invoices WHERE id = ?1)",
        [invoice],
    )?)
}

/// A bill is cancelled: it keeps its rows (a project's good without the project, so its lines do not
/// change), and each project gets a copy that is free again, or on `draft` when the bill is made again.
pub fn hand_back(tx: &Tx, invoice: i64, draft: Option<i64>) -> Result<usize> {
    let ids: Vec<i64> = {
        let mut q = tx.prepare("SELECT id FROM extra_goods WHERE invoice_id = ?1 ORDER BY id")?;
        let rows = q.query_map([invoice], |x| x.get(0))?;
        rows.collect::<twb_core::rusqlite::Result<_>>()?
    };
    let mut copies = 0;
    for id in ids {
        let g = get(tx, id)?;
        // A bill's own good is copied only when the bill is made again.
        if g.project_id.is_none() && draft.is_none() {
            continue;
        }
        copies += tx.execute(
            "INSERT INTO extra_goods (project_id, invoice_id, name, description, category, quantity, unit_price,
                total_amount, currency_code, billable, sku, stock_item_id, created_by, created_at, updated_at)
             SELECT project_id, ?2, name, description, category, quantity, unit_price, total_amount, currency_code,
                billable, sku, stock_item_id, created_by, ?3, ?3 FROM extra_goods WHERE id = ?1",
            params![id, draft, tx.now()],
        )?;
        tx.execute(
            "UPDATE extra_goods SET project_id = NULL WHERE id = ?1",
            [id],
        )?;
    }
    Ok(copies)
}
