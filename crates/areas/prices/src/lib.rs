//! Area `prices`: what an hour costs the client and the office, the money it is in, prepaid hours,
//! project costs, fixed fees and goods.

pub mod costs;
pub mod lines;
pub mod money;
pub mod prepaid;
pub mod rules;
pub mod snapshot;

use twb_core::{Area, Date, Dec4, Result};

pub use rules::{
    bill_rate, currency_for, default_currency_for_client, entry_rate, office_currency,
};

pub fn area() -> Area {
    Area::new("prices").events(&["price.changed", "cost.changed"])
}

/// What is needed to find the price of one hour of work.
#[derive(Debug, Clone, Copy)]
pub struct PriceQuery {
    pub user_id: i64,
    pub project_id: Option<i64>,
    pub client_id: Option<i64>,
    pub task_id: Option<i64>,
    pub work_date: Date,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Price {
    /// None = no price is set.
    pub rate: Option<Dec4>,
    pub currency: String,
    /// Which rule gave the price, for the "why this price" text.
    pub source: &'static str,
}

/// The price of one hour that the client pays. The order of the rules: see [`rules`].
/// The price is as stored; [`bill_rate`] rounds it the way a bill line keeps it.
pub fn price_for(c: &rusqlite::Connection, q: &PriceQuery) -> Result<Price> {
    rules::price_for(c, q)
}

/// What one hour of this person costs the office on that day: the latest row that has begun, else
/// the row without a date, else unknown (`None`, never 0).
pub fn cost_for(c: &rusqlite::Connection, user_id: i64, day: Date) -> Result<Option<Dec4>> {
    rules::cost_for(c, user_id, day)
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_area_has_its_name() {
        assert_eq!(super::area().name, "prices");
    }
}
