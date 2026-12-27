//! Area `ownreports`: the custom report builder, saved report views, iterative reports and
//! public share links. It owns `saved_report_views`, `shared_report_links` and
//! `custom_report_configs`; the reports area calls the public functions in `store`.

pub mod api;
pub mod rules;
pub mod store;

use twb_core::{Area, Need, Setting};

const READ: Need = Need::signed_in()
    .module("custom_reports")
    .token("read:reports");
const WRITE: Need = Need::signed_in()
    .module("custom_reports")
    .token("write:reports");
const PUBLIC: Need = Need::public("a shared report link opens without sign-in")
    .module("custom_reports")
    .without_session();

pub fn area() -> Area {
    Area::new("ownreports")
        .module("custom_reports")
        .settings(&[Setting::bool(
            "ui_show_report_builder",
            true,
            "Show Report Builder in the menu",
        )
        .person()])
        .price_keys(&["amount", "total_amount"])
        .routes(|r| {
            r.get("/api/v1/reports/builder/options", READ, api::options)
                .post("/api/v1/reports/builder/save", WRITE, api::save)
                .get("/api/v1/reports/builder/saved", READ, api::list_saved)
                .post("/api/v1/reports/builder/preview", READ, api::preview)
                .get(
                    "/api/v1/reports/builder/custom-field-values",
                    READ,
                    api::custom_field_values,
                )
                .get(
                    "/api/reports/builder/custom-field-values",
                    Need::signed_in().module("custom_reports"),
                    api::custom_field_values,
                )
                .get("/api/v1/reports/builder/{id}", READ, api::get_view)
                .get("/api/v1/reports/builder/{id}/data", READ, api::report_data)
                .delete("/api/v1/reports/builder/{id}", WRITE, api::delete)
                .post("/api/v1/reports/builder/{id}/delete", WRITE, api::delete)
                .post(
                    "/api/v1/reports/builder/{id}/share",
                    WRITE,
                    api::create_share,
                )
                .delete(
                    "/api/v1/reports/builder/{id}/share/{token}",
                    WRITE,
                    api::revoke_share,
                )
                // Public shared report doors.
                .get("/api/v1/reports/shared/{token}", PUBLIC, api::shared_meta)
                .post(
                    "/api/v1/reports/shared/{token}/verify",
                    PUBLIC,
                    api::shared_verify,
                )
                .get(
                    "/api/v1/reports/shared/{token}/data",
                    PUBLIC,
                    api::shared_data,
                )
                .get("/api/reports/shared/{token}/data", PUBLIC, api::shared_data)
        })
}

pub use api::{BuilderView, SavedViewItem};
pub use rules::{
    SharedLink, apply_groupings, calculate_summary, expiry_days, format_columns, password_hash,
};
pub use store::{
    CustomReportConfig, IterativeReports, ReportData, SavedView, SavedViewRow, ShareLinkView,
};

twb_core::export_types!(
    "ownreports",
    rules::DataSource,
    rules::ComponentChoice,
    store::SavedView,
    store::ShareLinkView,
    store::ReportData,
    store::IterativeReports,
    store::CustomReportConfig,
    api::SavedViewItem,
    api::BuilderView,
);

#[cfg(test)]
mod tests {
    #[test]
    fn the_area_has_its_name() {
        assert_eq!(super::area().name, "ownreports");
    }
}
