//! Area `prices`: what an hour costs the client and the office, the money it is in, prepaid hours,
//! project costs, fixed fees and goods.

pub mod access;
pub mod api;
pub mod costlines;
pub mod costs;
pub mod fees;
pub mod fx;
pub mod goods;
pub mod lines;
pub mod money;
pub mod prepaid;
pub mod projectcosts;
pub mod recurring;
pub mod rules;
pub mod snapshot;

use twb_core::{Area, Date, Dec4, Job, Need, Result, Tx};

pub use rules::{currency_for, default_currency_for_client, entry_rate, office_currency};

/// The money keys of a project cost that stay visible on doors that give the person's own rows.
const OWN_COST_MONEY: &[&str] = &["amount", "total_costs", "billable_costs", "total_amount"];
/// Price keys that a project cost, a recurring cost, a good, a fee or a rate line takes from a
/// person who may not see prices.
const COST_AMOUNT: &[&str] = &["amount"];
const GOOD_PRICE: &[&str] = &["unit_price"];
const RATE: &[&str] = &["hourly_rate"];

pub fn area() -> Area {
    const READ: Need = Need::signed_in().token("read:projects");
    const WRITE: Need = Need::signed_in().token("write:projects");
    const MONEY: Need = Need::signed_in().token("read:invoices");
    const OFFICE: Need = Need::admin().token("admin:all");
    Area::new("prices")
        .routes(|r| {
            r.get(
                "/api/v1/projects/{id}/costs",
                READ.shows(OWN_COST_MONEY),
                api::list_costs,
            )
            .post(
                "/api/v1/projects/{id}/costs",
                WRITE.shows(OWN_COST_MONEY).takes(COST_AMOUNT),
                api::create_cost,
            )
            .get(
                "/api/v1/project-costs/{id}",
                READ.shows(OWN_COST_MONEY),
                api::get_cost,
            )
            .put(
                "/api/v1/project-costs/{id}",
                WRITE.shows(OWN_COST_MONEY).takes(COST_AMOUNT),
                api::update_cost,
            )
            .patch(
                "/api/v1/project-costs/{id}",
                WRITE.shows(OWN_COST_MONEY).takes(COST_AMOUNT),
                api::update_cost,
            )
            .delete("/api/v1/project-costs/{id}", WRITE, api::delete_cost)
            .get(
                "/api/v1/projects/{id}/recurring-costs",
                READ,
                api::list_recurring,
            )
            .post(
                "/api/v1/projects/{id}/recurring-costs",
                WRITE.takes(COST_AMOUNT),
                api::create_recurring,
            )
            .post(
                "/api/v1/projects/{id}/recurring-costs/{rid}/generate-now",
                WRITE,
                api::generate_recurring_now,
            )
            .get("/api/v1/recurring-costs/{id}", READ, api::get_recurring)
            .put(
                "/api/v1/recurring-costs/{id}",
                WRITE.takes(COST_AMOUNT),
                api::update_recurring,
            )
            .patch(
                "/api/v1/recurring-costs/{id}",
                WRITE.takes(COST_AMOUNT),
                api::update_recurring,
            )
            .delete("/api/v1/recurring-costs/{id}", WRITE, api::delete_recurring)
            .get("/api/v1/projects/{id}/goods", READ, api::list_goods)
            .post(
                "/api/v1/projects/{id}/goods",
                WRITE.takes(GOOD_PRICE),
                api::create_good,
            )
            .put(
                "/api/v1/projects/{id}/goods/{good_id}",
                WRITE.takes(GOOD_PRICE),
                api::update_good,
            )
            .patch(
                "/api/v1/projects/{id}/goods/{good_id}",
                WRITE.takes(GOOD_PRICE),
                api::update_good,
            )
            .delete(
                "/api/v1/projects/{id}/goods/{good_id}",
                WRITE,
                api::delete_good,
            )
            .post(
                "/api/v1/projects/{id}/fees",
                WRITE.takes(COST_AMOUNT),
                api::create_fee,
            )
            .post(
                "/api/v1/projects/{id}/fees/monthly",
                WRITE.takes(COST_AMOUNT),
                api::create_monthly_fees,
            )
            .put(
                "/api/v1/projects/{id}/fees/{fee_id}",
                WRITE.takes(COST_AMOUNT),
                api::update_fee,
            )
            .patch(
                "/api/v1/projects/{id}/fees/{fee_id}",
                WRITE.takes(COST_AMOUNT),
                api::update_fee,
            )
            .delete(
                "/api/v1/projects/{id}/fees/{fee_id}",
                WRITE,
                api::delete_fee,
            )
            .get(
                "/api/v1/projects/{id}/rate-overrides",
                READ,
                api::list_rate_overrides,
            )
            .post(
                "/api/v1/projects/{id}/rate-overrides",
                WRITE.takes(RATE),
                api::create_rate_override,
            )
            .get("/api/v1/rate-overrides/{id}", READ, api::get_rate_override)
            .put(
                "/api/v1/rate-overrides/{id}",
                WRITE.takes(RATE),
                api::update_rate_override,
            )
            .patch(
                "/api/v1/rate-overrides/{id}",
                WRITE.takes(RATE),
                api::update_rate_override,
            )
            .delete(
                "/api/v1/rate-overrides/{id}",
                WRITE,
                api::delete_rate_override,
            )
            .get(
                "/api/v1/projects/{id}/reprice-unbilled",
                WRITE,
                api::reprice_project_preview,
            )
            .post(
                "/api/v1/projects/{id}/reprice-unbilled",
                WRITE,
                api::reprice_project_apply,
            )
            .get(
                "/api/v1/price-lists/people",
                Need::admin(),
                api::list_people,
            )
            .get(
                "/api/v1/users/{id}/cost-rates",
                Need::admin(),
                api::cost_rows,
            )
            .post(
                "/api/v1/users/{id}/cost-rates/preview",
                Need::admin(),
                api::preview_cost,
            )
            .post(
                "/api/v1/users/{id}/cost-rates/apply",
                Need::admin(),
                api::apply_cost,
            )
            .get(
                "/api/v1/price-lists/person",
                Need::admin(),
                api::person_list,
            )
            .post(
                "/api/v1/price-lists/person",
                Need::admin(),
                api::add_person_line,
            )
            .put(
                "/api/v1/price-lists/person/{id}",
                Need::admin(),
                api::change_person_line,
            )
            .delete(
                "/api/v1/price-lists/person/{id}",
                Need::admin(),
                api::remove_person_line,
            )
            .get(
                "/api/v1/price-lists/clients/{id}",
                Need::perm("view_clients"),
                api::client_list,
            )
            .post(
                "/api/v1/price-lists/clients/{id}",
                Need::perm("edit_clients"),
                api::add_client_line,
            )
            .put(
                "/api/v1/price-lists/client-lines/{id}",
                Need::perm("edit_clients"),
                api::change_client_line,
            )
            .delete(
                "/api/v1/price-lists/client-lines/{id}",
                Need::perm("edit_clients"),
                api::remove_client_line,
            )
            .post("/api/v1/prices/reprice", Need::admin(), api::reprice)
            .get(
                "/api/v1/price-lists/clients",
                Need::perm("view_clients"),
                api::list_clients,
            )
            .get(
                "/api/v1/clients/{id}/prepaid",
                Need::perm("view_clients"),
                api::prepaid_state,
            )
            .put(
                "/api/v1/clients/{id}/price-currency",
                Need::perm("edit_clients"),
                api::set_client_currency,
            )
            .put(
                "/api/v1/projects/{id}/price-currency",
                Need::perm("edit_projects"),
                api::set_project_currency,
            )
            .get("/api/v1/currencies", MONEY, api::list_currencies)
            .post("/api/v1/currencies", OFFICE, api::create_currency)
            .put("/api/v1/currencies/{code}", OFFICE, api::update_currency)
            .patch("/api/v1/currencies/{code}", OFFICE, api::update_currency)
            .get("/api/v1/exchange-rates", MONEY, api::list_rates)
            .post("/api/v1/exchange-rates", OFFICE, api::create_rate)
            .put("/api/v1/exchange-rates/{id}", OFFICE, api::update_rate)
            .patch("/api/v1/exchange-rates/{id}", OFFICE, api::update_rate)
            .post(
                "/api/v1/exchange-rates/fetch",
                Need::admin(),
                api::fetch_rates,
            )
        })
        .price_keys(&[
            "amount",
            "total_amount",
            "total_costs",
            "billable_costs",
            "old_amount",
            "new_amount",
        ])
        .events(&[
            "price.changed",
            "cost.changed",
            "project_cost.created",
            "project_cost.updated",
            "project_cost.deleted",
        ])
        .job(Job::daily(
            "prices.recurring_costs",
            2,
            0,
            api::recurring_costs_job,
        ))
        .on_in_tx("user.purging", costs::on_user_purging)
}

/// Removes the price rows of a project that is deleted (costs, repeating costs, goods, fees, lines).
pub fn forget_project(tx: &Tx, project_id: i64) -> Result<()> {
    projectcosts::delete_for_project(tx, project_id)?;
    recurring::delete_for_project(tx, project_id)?;
    goods::delete_for_project(tx, project_id)?;
    fees::delete_for_project(tx, project_id)?;
    lines::delete_project_lines(tx, project_id)?;
    Ok(())
}

twb_core::export_types!(
    "prices",
    api::CostList,
    api::PriceList,
    api::PriceChange,
    api::CostChange,
    api::RepriceInput,
    api::Currencies,
    api::PrepaidState,
    api::CurrencyChoice,
    api::FetchInput,
    api::RateOverrideInput,
    api::RateOverrideChange,
    projectcosts::CostInput,
    projectcosts::ProjectCost,
    costs::CostRow,
    costs::CostEffect,
    snapshot::Repriced,
    fx::ExchangeRate,
    fx::RateInput,
    fx::CurrencyInput,
    fees::Fee,
    fees::FeeInput,
    goods::Good,
    goods::GoodInput,
    lines::Line,
    lines::LineInput,
    lines::RateOverride,
    recurring::RecurringCost,
);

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
/// The price is as stored, with all its decimals.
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
