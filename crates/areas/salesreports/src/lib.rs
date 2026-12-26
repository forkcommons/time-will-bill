//! Area `salesreports`: the salesman email mappings and the unpaid hours reports per salesman.
//!
//! Tables it writes: `salesman_email_mappings`. The unpaid hours are read from `time_entries`,
//! `projects`, `clients`, `users` and `invoice_time_links`.

pub mod api;
pub mod rules;
pub mod store;

use twb_core::{Area, Need};

pub fn area() -> Area {
    Area::new("salesreports").routes(|r| {
        r.get(
            "/api/salesman-email-mappings",
            Need::admin(),
            api::list_mappings,
        )
        .post(
            "/api/salesman-email-mappings",
            Need::admin(),
            api::create_mapping,
        )
        .put(
            "/api/salesman-email-mappings/{mapping_id}",
            Need::admin(),
            api::update_mapping,
        )
        .delete(
            "/api/salesman-email-mappings/{mapping_id}",
            Need::admin(),
            api::delete_mapping,
        )
        .get(
            "/api/unpaid-hours/by-salesman",
            Need::admin(),
            api::unpaid_hours_by_salesman,
        )
        .post(
            "/api/salesman-reports/preview-email",
            Need::admin(),
            api::preview_email,
        )
        .post(
            "/api/salesman-reports/generate",
            Need::admin(),
            api::generate_reports,
        )
    })
}

twb_core::export_types!(
    "salesreports",
    store::Mapping,
    store::UnpaidEntry,
    store::SalesmanSummary,
    api::MappingInput,
    api::MappingChange,
    api::PreviewInput,
    api::GenerateInput,
    api::EmailSent,
    api::GeneratedReport,
    api::GenerateReply,
);
