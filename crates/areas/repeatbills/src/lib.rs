//! Area `repeatbills`: repeating bills (templates that make a bill each period) and the old doors
//! of repeating project costs (their rules live in `twb_prices::recurring`).

pub mod api;
pub mod jobs;
pub mod rules;
pub mod store;

use twb_core::{Area, Error, Job, Need, Result, Setting};

/// The JSON body of a door that also works with no body at all (old `request.get_json(silent=True)`).
pub(crate) fn parse_body(bytes: &[u8]) -> Result<serde_json::Value> {
    if bytes.iter().all(|b| b.is_ascii_whitespace()) {
        return Ok(serde_json::Value::Object(Default::default()));
    }
    serde_json::from_slice(bytes).map_err(|_| Error::invalid("Invalid JSON"))
}

pub fn area() -> Area {
    const READ: Need = Need::perm("create_invoices").token("read:recurring_invoices");
    const WRITE: Need = Need::perm("create_invoices").token("write:recurring_invoices");
    const PROJECT_READ: Need = Need::signed_in().token("read:projects");
    const PROJECT_WRITE: Need = Need::signed_in().token("write:projects");
    /// The amount of a repeating project cost that its form takes from a person who may not see prices.
    const TYPED: &[&str] = &["amount"];
    Area::new("repeatbills")
        .module("recurring_invoices")
        .settings(&[Setting::bool(
            "ui_show_recurring_invoices",
            true,
            "Show Recurring Invoices in the menu",
        )
        .person()])
        .settings_page("recurring_invoices", &["ui_show_recurring_invoices"])
        .routes(|r| {
            r.get("/api/v1/recurring-invoices", READ, api::list)
                .post("/api/v1/recurring-invoices", WRITE, api::create)
                .get("/api/v1/recurring-invoices/{id}", READ, api::get)
                .get(
                    "/api/v1/recurring-invoices/{id}/invoices",
                    READ,
                    api::generated,
                )
                .put("/api/v1/recurring-invoices/{id}", WRITE, api::update)
                .patch("/api/v1/recurring-invoices/{id}", WRITE, api::update)
                .delete("/api/v1/recurring-invoices/{id}", WRITE, api::deactivate)
                .post("/api/v1/recurring-invoices/{id}/delete", WRITE, api::delete)
                .post(
                    "/api/v1/recurring-invoices/{id}/generate",
                    WRITE,
                    api::generate,
                )
                // The old API paths of repeating project costs. The list and create doors
                // (`/api/v1/projects/{id}/recurring-costs`) belong to `prices`.
                .get(
                    "/api/v1/projects/{project_id}/recurring-costs/{rid}",
                    PROJECT_READ,
                    api::get_project_cost,
                )
                .put(
                    "/api/v1/projects/{project_id}/recurring-costs/{rid}",
                    PROJECT_WRITE.takes(TYPED),
                    api::update_project_cost,
                )
                .patch(
                    "/api/v1/projects/{project_id}/recurring-costs/{rid}",
                    PROJECT_WRITE.takes(TYPED),
                    api::update_project_cost,
                )
                .delete(
                    "/api/v1/projects/{project_id}/recurring-costs/{rid}",
                    PROJECT_WRITE,
                    api::delete_project_cost,
                )
                .post(
                    "/api/v1/projects/{project_id}/recurring-costs/{rid}/generate",
                    PROJECT_WRITE,
                    api::generate_project_cost,
                )
        })
        .job(Job::daily(
            "generate_recurring_invoices",
            8,
            0,
            jobs::generate_due,
        ))
        .events(&[
            "recurring_invoice.created",
            "recurring_invoice.updated",
            "recurring_invoice.deleted",
        ])
}

twb_core::export_types!(
    "repeatbills",
    store::RecurringInvoice,
    store::GeneratedBill,
    api::GeneratedInvoice,
    twb_core::Page<store::RecurringInvoice>,
    twb_core::ListQuery,
);

#[cfg(test)]
mod tests {
    #[test]
    fn the_area_has_its_name() {
        assert_eq!(super::area().name, "repeatbills");
    }
}
