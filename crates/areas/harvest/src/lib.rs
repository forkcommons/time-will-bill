//! Area `harvest`: move a Harvest account in: copy it read-only, check it, bring it in, and show
//! the comparison side by side.

pub mod api;
pub mod fetch;
pub mod files;
pub mod jobs;
pub mod load;
pub mod money;
pub mod report;

use twb_core::{Area, Money, Need};

pub fn area() -> Area {
    Area::new("harvest")
        // Money keys of the move-in comparison report (old `_report_view`).
        .price_keys(&[
            "tax",
            "harvest_paid",
            "owed",
            "wrong_total",
            "rate_difference_money",
            "money_difference",
            "harvest_value",
            "local_value",
            "harvest_rate",
            "local_rate",
        ])
        .routes(|r| {
            r.get("/api/v1/harvest-move-in/status", Need::admin(), api::status)
                .get("/api/harvest-move-in/status", Need::admin(), api::status)
                .post("/api/v1/harvest-move-in/fetch", Need::admin(), api::fetch)
                .post("/api/v1/harvest-move-in/check", Need::admin(), api::check)
                .post("/api/v1/harvest-move-in/load", Need::admin(), api::load)
                .post(
                    "/api/v1/harvest-move-in/retry-files",
                    Need::admin(),
                    api::retry_files,
                )
                .post(
                    "/api/v1/harvest-move-in/start-over",
                    Need::admin(),
                    api::start_over,
                )
                .get(
                    "/api/v1/harvest-move-in/bill-pdfs.zip",
                    Need::admin().file_money(Money::Prices),
                    api::bill_pdfs,
                )
                .post(
                    "/api/import/harvest",
                    Need::signed_in().module("import_export"),
                    api::old_import,
                )
        })
}

twb_core::export_types!(
    "harvest",
    jobs::StatusReply,
    jobs::MissingFiles,
    jobs::MissingFileCount,
    report::ReportView,
    report::KindRow,
    report::YearRow,
    report::UninvoicedHoursView,
    report::WrongRateView,
    report::RateExampleView,
    report::InvoiceRowView,
    report::ExpenseRowView,
    report::DifferenceRowView,
    report::FeeFileView,
    report::FeeDatabaseView,
    report::CountTotal,
    report::ClosedBills,
);
