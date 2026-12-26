//! Suppliers and the links between a supplier and a stock item (`suppliers`, `supplier_stock_items`).

use twb_core::rusqlite::{OptionalExtension, Row, params};
use twb_core::{
    Change, Dec4, Error, Filter, Instant, ListQuery, ListSpec, Page, Reader, Result, Tx, User,
};

use crate::items::StockItem;
use crate::util::{announce, clean};

#[derive(Debug, Clone, serde::Serialize, ts_rs::TS)]
pub struct Supplier {
    pub id: i64,
    pub code: String,
    pub name: String,
    pub description: Option<String>,
    pub contact_person: Option<String>,
    pub email: Option<String>,
    pub phone: Option<String>,
    pub address: Option<String>,
    pub website: Option<String>,
    pub tax_id: Option<String>,
    pub payment_terms: Option<String>,
    pub currency_code: String,
    pub is_active: bool,
    pub notes: Option<String>,
    pub created_at: Instant,
    pub updated_at: Instant,
    pub created_by: i64,
}

const COLUMNS: &str = "id, code, name, description, contact_person, email, phone, address, website, tax_id, payment_terms, currency_code, is_active, notes, created_at, updated_at, created_by";

fn read(row: &Row) -> twb_core::rusqlite::Result<Supplier> {
    Ok(Supplier {
        id: row.get(0)?,
        code: row.get(1)?,
        name: row.get(2)?,
        description: row.get(3)?,
        contact_person: row.get(4)?,
        email: row.get(5)?,
        phone: row.get(6)?,
        address: row.get(7)?,
        website: row.get(8)?,
        tax_id: row.get(9)?,
        payment_terms: row.get(10)?,
        currency_code: row.get(11)?,
        is_active: row.get(12)?,
        notes: row.get(13)?,
        created_at: row.get(14)?,
        updated_at: row.get(15)?,
        created_by: row.get(16)?,
    })
}

pub fn find(r: &Reader, id: i64) -> Result<Option<Supplier>> {
    Ok(r.query_row(
        &format!("SELECT {COLUMNS} FROM suppliers WHERE id = ?1"),
        [id],
        read,
    )
    .optional()?)
}

pub fn get(r: &Reader, id: i64) -> Result<Supplier> {
    find(r, id)?.ok_or_else(|| Error::not_found("Supplier not found"))
}

fn name_of(r: &Reader, id: i64) -> Result<String> {
    get(r, id).map(|s| s.name)
}

pub fn page(
    r: &Reader,
    _user: &User,
    search: Option<&str>,
    active_only: bool,
    query: &ListQuery,
) -> Result<Page<Supplier>> {
    const SPEC: ListSpec = ListSpec {
        select: COLUMNS,
        from: "suppliers",
        sort: &[
            ("name", "name"),
            ("code", "code"),
            ("created_at", "created_at"),
        ],
        default_sort: "name",
        ..ListSpec::DEFAULT
    };
    let mut filter = Filter::new();
    if active_only {
        filter.and("is_active = 1");
    }
    let mut q = query.clone();
    if q.q.is_none() {
        q.q = search.map(str::to_owned);
    }
    let spec = ListSpec {
        search: &["code", "name", "email"],
        ..SPEC
    };
    twb_core::list(r, _user, &spec, &q, filter, read)
}

pub struct NewSupplier {
    pub code: String,
    pub name: String,
    pub description: Option<String>,
    pub contact_person: Option<String>,
    pub email: Option<String>,
    pub phone: Option<String>,
    pub address: Option<String>,
    pub website: Option<String>,
    pub tax_id: Option<String>,
    pub payment_terms: Option<String>,
    pub currency_code: String,
    pub is_active: bool,
    pub notes: Option<String>,
}

pub fn create(tx: &Tx, user: &User, new: NewSupplier) -> Result<Supplier> {
    let code = new.code.trim().to_ascii_uppercase();
    if code.is_empty() {
        return Err(Error::field("code", "This field is required."));
    }
    let name = new.name.trim().to_owned();
    if name.is_empty() {
        return Err(Error::field("name", "This field is required."));
    }
    let taken: Option<i64> = tx
        .query_row("SELECT id FROM suppliers WHERE code = ?1", [&code], |x| {
            x.get(0)
        })
        .optional()?;
    if taken.is_some() {
        return Err(Error::invalid(format!(
            "Supplier with code '{code}' already exists"
        )));
    }
    let currency_code = match new.currency_code.trim() {
        "" => "EUR".to_owned(),
        code => code.to_ascii_uppercase(),
    };
    let now = tx.now();
    tx.execute(
        "INSERT INTO suppliers (code, name, description, contact_person, email, phone, address, website, tax_id,
             payment_terms, currency_code, is_active, notes, created_at, updated_at, created_by)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?14, ?15)",
        params![
            code,
            name,
            new.description,
            new.contact_person,
            new.email,
            new.phone,
            new.address,
            new.website,
            new.tax_id,
            new.payment_terms,
            currency_code,
            new.is_active,
            new.notes,
            now,
            user.id
        ],
    )?;
    let supplier = get(tx, tx.last_insert_rowid())?;
    tx.log(Change::created("supplier", supplier.id, &supplier.name).after(&supplier))?;
    announce(tx, "supplier.created", supplier.id)?;
    Ok(supplier)
}

#[derive(Default)]
pub struct SupplierEdit {
    pub code: Option<String>,
    pub name: Option<String>,
    pub description: Option<Option<String>>,
    pub contact_person: Option<Option<String>>,
    pub email: Option<Option<String>>,
    pub phone: Option<Option<String>>,
    pub address: Option<Option<String>>,
    pub website: Option<Option<String>>,
    pub tax_id: Option<Option<String>>,
    pub payment_terms: Option<Option<String>>,
    pub currency_code: Option<String>,
    pub is_active: Option<bool>,
    pub notes: Option<Option<String>>,
}

pub fn update(tx: &Tx, id: i64, edit: SupplierEdit) -> Result<Supplier> {
    let old = get(tx, id)?;
    let code = match edit.code {
        Some(code) => {
            let code = code.trim().to_ascii_uppercase();
            if code.is_empty() {
                return Err(Error::field("code", "This field is required."));
            }
            if code != old.code {
                let taken: Option<i64> = tx
                    .query_row(
                        "SELECT id FROM suppliers WHERE code = ?1 AND id <> ?2",
                        params![code, id],
                        |x| x.get(0),
                    )
                    .optional()?;
                if taken.is_some() {
                    return Err(Error::invalid(format!(
                        "Supplier with code '{code}' already exists"
                    )));
                }
            }
            code
        }
        None => old.code.clone(),
    };
    let name = match edit.name {
        Some(name) => {
            let name = name.trim().to_owned();
            if name.is_empty() {
                return Err(Error::field("name", "This field is required."));
            }
            name
        }
        None => old.name.clone(),
    };
    let taken = |value: Option<Option<String>>, old: &Option<String>| match value {
        Some(v) => clean(v.as_deref()),
        None => old.clone(),
    };
    let currency_code = match edit.currency_code {
        Some(code) if !code.trim().is_empty() => code.trim().to_ascii_uppercase(),
        _ => old.currency_code.clone(),
    };
    let currency_code = if currency_code.is_empty() {
        "EUR".to_owned()
    } else {
        currency_code
    };
    tx.execute(
        "UPDATE suppliers SET code = ?1, name = ?2, description = ?3, contact_person = ?4, email = ?5, phone = ?6,
             address = ?7, website = ?8, tax_id = ?9, payment_terms = ?10, currency_code = ?11, is_active = ?12,
             notes = ?13, updated_at = ?14 WHERE id = ?15",
        params![
            code,
            name,
            taken(edit.description, &old.description),
            taken(edit.contact_person, &old.contact_person),
            taken(edit.email, &old.email),
            taken(edit.phone, &old.phone),
            taken(edit.address, &old.address),
            taken(edit.website, &old.website),
            taken(edit.tax_id, &old.tax_id),
            taken(edit.payment_terms, &old.payment_terms),
            currency_code,
            edit.is_active.unwrap_or(old.is_active),
            taken(edit.notes, &old.notes),
            tx.now(),
            id
        ],
    )?;
    let supplier = get(tx, id)?;
    tx.log(
        Change::updated("supplier", id, &supplier.name)
            .before(&old)
            .after(&supplier),
    )?;
    announce(tx, "supplier.updated", id)?;
    Ok(supplier)
}

pub fn deactivate(tx: &Tx, id: i64) -> Result<Supplier> {
    let old = get(tx, id)?;
    tx.execute(
        "UPDATE suppliers SET is_active = 0, updated_at = ?1 WHERE id = ?2",
        params![tx.now(), id],
    )?;
    let supplier = get(tx, id)?;
    tx.log(
        Change::updated("supplier", id, &name_of(tx, id)?)
            .before(&old)
            .after(&supplier),
    )?;
    announce(tx, "supplier.updated", id)?;
    Ok(supplier)
}

/// A link between a supplier and a stock item, with the supplier's price and terms.
#[derive(Debug, Clone, serde::Serialize, ts_rs::TS)]
pub struct SupplierStockItem {
    pub id: i64,
    pub supplier_id: i64,
    pub stock_item_id: i64,
    pub supplier_sku: Option<String>,
    pub supplier_name: Option<String>,
    pub unit_cost: Option<Dec4>,
    pub currency_code: String,
    pub minimum_order_quantity: Option<Dec4>,
    pub lead_time_days: Option<i64>,
    pub is_preferred: bool,
    pub is_active: bool,
    pub notes: Option<String>,
    pub created_at: Instant,
    pub updated_at: Instant,
    pub supplier_code: Option<String>,
    pub supplier_company: Option<String>,
    pub stock_item: Option<StockItem>,
}

const LINK_COLUMNS: &str = "l.id, l.supplier_id, l.stock_item_id, l.supplier_sku, l.supplier_name, l.unit_cost,
    l.currency_code, l.minimum_order_quantity, l.lead_time_days, l.is_preferred, l.is_active, l.notes,
    l.created_at, l.updated_at, s.code, s.name";

fn read_link(row: &Row) -> twb_core::rusqlite::Result<SupplierStockItem> {
    Ok(SupplierStockItem {
        id: row.get(0)?,
        supplier_id: row.get(1)?,
        stock_item_id: row.get(2)?,
        supplier_sku: row.get(3)?,
        supplier_name: row.get(4)?,
        unit_cost: row.get(5)?,
        currency_code: row.get(6)?,
        minimum_order_quantity: row.get(7)?,
        lead_time_days: row.get(8)?,
        is_preferred: row.get(9)?,
        is_active: row.get(10)?,
        notes: row.get(11)?,
        created_at: row.get(12)?,
        updated_at: row.get(13)?,
        supplier_code: row.get(14)?,
        supplier_company: row.get(15)?,
        stock_item: None,
    })
}

/// The active links of one stock item.
pub fn links_of_item(r: &Reader, item_id: i64) -> Result<Vec<SupplierStockItem>> {
    let mut q = r.prepare(&format!(
        "SELECT {LINK_COLUMNS} FROM supplier_stock_items l JOIN suppliers s ON s.id = l.supplier_id
         WHERE l.stock_item_id = ?1 AND l.is_active = 1 ORDER BY l.is_preferred DESC, l.id"
    ))?;
    let rows = q.query_map([item_id], read_link)?;
    Ok(rows.collect::<twb_core::rusqlite::Result<_>>()?)
}

/// The active links of one supplier, preferred first, with the stock item.
pub fn links_of_supplier(r: &Reader, supplier_id: i64) -> Result<Vec<SupplierStockItem>> {
    let mut q = r.prepare(&format!(
        "SELECT {LINK_COLUMNS} FROM supplier_stock_items l JOIN suppliers s ON s.id = l.supplier_id
         WHERE l.supplier_id = ?1 AND l.is_active = 1"
    ))?;
    let ids: Vec<i64> = q
        .query_map([supplier_id], |row| row.get(0))?
        .collect::<twb_core::rusqlite::Result<_>>()?;
    let mut links = Vec::new();
    for id in ids {
        let mut link = r.query_row(
            &format!(
                "SELECT {LINK_COLUMNS} FROM supplier_stock_items l JOIN suppliers s ON s.id = l.supplier_id WHERE l.id = ?1"
            ),
            [id],
            read_link,
        )?;
        link.stock_item = crate::items::find(r, link.stock_item_id)?;
        links.push(link);
    }
    links.sort_by(|a, b| {
        b.is_preferred
            .cmp(&a.is_preferred)
            .then_with(|| {
                let an = a
                    .stock_item
                    .as_ref()
                    .map_or("", |i| i.name.as_str())
                    .to_owned();
                let bn = b
                    .stock_item
                    .as_ref()
                    .map_or("", |i| i.name.as_str())
                    .to_owned();
                an.cmp(&bn)
            })
            .then(a.id.cmp(&b.id))
    });
    Ok(links)
}

/// One link as the form sends it.
#[derive(Debug, Clone, Default)]
pub struct LinkInput {
    pub id: Option<i64>,
    pub supplier_id: i64,
    pub supplier_sku: Option<String>,
    pub supplier_name: Option<String>,
    pub unit_cost: Option<Dec4>,
    pub minimum_order_quantity: Option<Dec4>,
    pub lead_time_days: Option<i64>,
    pub is_preferred: bool,
    pub notes: Option<String>,
}

/// Saves the links of an item. A link that is sent again is changed; a link that is not in the list
/// is deactivated.
pub fn save_item_links(
    tx: &Tx,
    item_id: i64,
    currency_code: &str,
    links: &[LinkInput],
) -> Result<()> {
    let now = tx.now();
    let existing: Vec<(i64, i64)> = {
        let mut q = tx.prepare(
            "SELECT id, supplier_id FROM supplier_stock_items WHERE stock_item_id = ?1 AND is_active = 1",
        )?;
        let rows = q.query_map([item_id], |x| Ok((x.get(0)?, x.get(1)?)))?;
        rows.collect::<twb_core::rusqlite::Result<_>>()?
    };
    let mut processed: Vec<i64> = Vec::new();
    for link in links {
        let supplier_exists: Option<i64> = tx
            .query_row(
                "SELECT id FROM suppliers WHERE id = ?1",
                [link.supplier_id],
                |x| x.get(0),
            )
            .optional()?;
        if supplier_exists.is_none() {
            return Err(Error::field("suppliers", "Supplier not found"));
        }
        match link
            .id
            .filter(|id| existing.iter().any(|(eid, _)| eid == id))
        {
            Some(id) => {
                tx.execute(
                    "UPDATE supplier_stock_items SET supplier_id = ?1, supplier_sku = ?2, supplier_name = ?3,
                         unit_cost = ?4, currency_code = ?5, minimum_order_quantity = ?6, lead_time_days = ?7,
                         is_preferred = ?8, notes = ?9, updated_at = ?10 WHERE id = ?11",
                    params![
                        link.supplier_id,
                        link.supplier_sku,
                        link.supplier_name,
                        link.unit_cost,
                        currency_code,
                        link.minimum_order_quantity,
                        link.lead_time_days,
                        link.is_preferred,
                        link.notes,
                        now,
                        id
                    ],
                )?;
                processed.push(id);
            }
            None => {
                let already: Option<i64> = tx
                    .query_row(
                        "SELECT id FROM supplier_stock_items WHERE supplier_id = ?1 AND stock_item_id = ?2",
                        params![link.supplier_id, item_id],
                        |x| x.get(0),
                    )
                    .optional()?;
                if let Some(id) = already {
                    tx.execute(
                        "UPDATE supplier_stock_items SET supplier_sku = ?1, supplier_name = ?2, unit_cost = ?3,
                             currency_code = ?4, minimum_order_quantity = ?5, lead_time_days = ?6,
                             is_preferred = ?7, notes = ?8, is_active = 1, updated_at = ?9 WHERE id = ?10",
                        params![
                            link.supplier_sku,
                            link.supplier_name,
                            link.unit_cost,
                            currency_code,
                            link.minimum_order_quantity,
                            link.lead_time_days,
                            link.is_preferred,
                            link.notes,
                            now,
                            id
                        ],
                    )?;
                    processed.push(id);
                } else {
                    tx.execute(
                        "INSERT INTO supplier_stock_items (supplier_id, stock_item_id, supplier_sku, supplier_name,
                             unit_cost, currency_code, minimum_order_quantity, lead_time_days, is_preferred,
                             is_active, notes, created_at, updated_at)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 1, ?10, ?11, ?11)",
                        params![
                            link.supplier_id,
                            item_id,
                            link.supplier_sku,
                            link.supplier_name,
                            link.unit_cost,
                            currency_code,
                            link.minimum_order_quantity,
                            link.lead_time_days,
                            link.is_preferred,
                            link.notes,
                            now
                        ],
                    )?;
                    processed.push(tx.last_insert_rowid());
                }
            }
        }
    }
    for (id, _) in existing {
        if !processed.contains(&id) {
            tx.execute(
                "UPDATE supplier_stock_items SET is_active = 0, updated_at = ?1 WHERE id = ?2",
                params![now, id],
            )?;
        }
    }
    Ok(())
}

/// The preferred (or first) active link of an item, for a purchase order prefill.
pub fn preferred_link(r: &Reader, item_id: i64) -> Result<Option<SupplierStockItem>> {
    Ok(r.query_row(
        &format!(
            "SELECT {LINK_COLUMNS} FROM supplier_stock_items l JOIN suppliers s ON s.id = l.supplier_id
             WHERE l.stock_item_id = ?1 AND l.is_active = 1 ORDER BY l.is_preferred DESC, l.id LIMIT 1"
        ),
        [item_id],
        read_link,
    )
    .optional()?)
}
