//! Area `taxes`: tax rules, which rate applies, and the tax sums of every kind of bill.
//!
//! Other areas use `math::totals` for the sums, `store::rule_rate` and `store::default_rate` for the
//! rate, and `words` for rates typed by people, VAT letters and "Tax" or "VAT".

pub mod api;
pub mod math;
pub mod store;
pub mod words;

use twb_core::{Area, Need};

const ADMIN: Need = Need::admin().token("admin:all");

pub fn area() -> Area {
    Area::new("taxes").routes(|r| {
        r.get("/api/v1/tax-rules", ADMIN, api::list)
            .post("/api/v1/tax-rules", ADMIN, api::create)
            .get("/api/v1/tax-rules/choices", Need::admin(), api::choices)
            .get("/api/v1/tax-rules/{id}", ADMIN, api::get)
            .put("/api/v1/tax-rules/{id}", ADMIN, api::update)
            .patch("/api/v1/tax-rules/{id}", ADMIN, api::update)
            .delete("/api/v1/tax-rules/{id}", ADMIN, api::delete)
    })
}

twb_core::export_types!(
    "taxes",
    store::TaxRule,
    store::Choice,
    api::Choices,
    math::TaxLine,
    math::TaxRow,
    math::Totals,
    math::BreakdownRow,
    words::VatChoice,
    twb_core::Page<store::TaxRule>,
    twb_core::ListQuery,
);

#[cfg(test)]
mod tests {
    #[test]
    fn the_area_has_its_name() {
        assert_eq!(super::area().name, "taxes");
    }
}
