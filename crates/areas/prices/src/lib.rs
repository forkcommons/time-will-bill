//! Area `prices`. Not built yet: see crates/areas/README.md.

use twb_core::{Area, Date, Dec4, Error, Result};

pub fn area() -> Area {
    Area::new("prices")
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

/// The price of one hour that the client pays. FIXED SIGNATURE; the rules are not built yet, it returns an error.
pub fn price_for(_c: &rusqlite::Connection, _q: &PriceQuery) -> Result<Price> {
    Err(Error::internal("twb_prices::price_for is not built yet"))
}

/// What one hour of this person costs the office. FIXED SIGNATURE; not built yet, it returns an error.
pub fn cost_for(_c: &rusqlite::Connection, _user_id: i64, _day: Date) -> Result<Option<Dec4>> {
    Err(Error::internal("twb_prices::cost_for is not built yet"))
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_area_has_its_name() {
        assert_eq!(super::area().name, "prices");
    }
}
