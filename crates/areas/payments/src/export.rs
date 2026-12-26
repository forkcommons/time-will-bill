//! The payments list as a spreadsheet (old `create_payments_list_excel`).

use std::collections::BTreeMap;

use twb_core::table::{Cell, Column, Table};
use twb_core::{Reader, Result, User};

use crate::store;

/// The payments that match the filters, as an Excel-ready table.
pub fn table(r: &Reader, user: &User, filter: &store::ListFilter) -> Result<Table> {
    let mut out = Table::new(
        "Payments",
        vec![
            Column::new("id", "Payment ID"),
            Column::new("invoice_number", "Invoice Number"),
            Column::new("client_name", "Client Name"),
            Column::new("amount", "Amount").price(),
            Column::new("currency", "Currency"),
            Column::new("gateway_fee", "Gateway Fee").price(),
            Column::new("net_amount", "Net Amount").price(),
            Column::new("payment_date", "Payment Date"),
            Column::new("method", "Method"),
            Column::new("reference", "Reference"),
            Column::new("status", "Status"),
            Column::new("received_by", "Received By"),
            Column::new("gateway_transaction_id", "Gateway Transaction ID"),
            Column::new("notes", "Notes"),
            Column::new("created_at", "Created At"),
        ],
    );
    let mut names: BTreeMap<i64, String> = BTreeMap::new();
    {
        let mut q = r.prepare("SELECT id, username FROM users")?;
        for row in q.query_map([], |x| Ok((x.get::<_, i64>(0)?, x.get::<_, String>(1)?)))? {
            let (id, name) = row?;
            names.insert(id, name);
        }
    }
    let mut query = twb_core::ListQuery {
        page: Some(1),
        per_page: Some(twb_core::list::MAX_PER_PAGE),
        sort: None,
        q: None,
    };
    loop {
        let found = store::page(r, user, &query, filter)?;
        let last = found.items.is_empty()
            || i64::from(found.page) * i64::from(found.per_page) >= found.total;
        for p in found.items {
            out.rows.push(vec![
                Cell::Int(p.id),
                Cell::Text(p.invoice_number),
                Cell::Text(p.client_name),
                Cell::Number(p.amount),
                Cell::Text(p.currency.unwrap_or_default()),
                p.gateway_fee.map_or(Cell::Empty, Cell::Number),
                p.net_amount.map_or(Cell::Empty, Cell::Number),
                Cell::Text(p.payment_date.to_string()),
                Cell::Text(p.method.unwrap_or_default()),
                Cell::Text(p.reference.unwrap_or_default()),
                Cell::Text(p.status),
                Cell::Text(
                    p.received_by
                        .and_then(|id| names.get(&id).cloned())
                        .unwrap_or_default(),
                ),
                Cell::Text(p.gateway_transaction_id.unwrap_or_default()),
                Cell::Text(p.notes.unwrap_or_default()),
                Cell::Text(p.created_at.to_string()),
            ]);
        }
        if last {
            return Ok(out);
        }
        query.page = query.page.map(|p| p + 1);
    }
}
