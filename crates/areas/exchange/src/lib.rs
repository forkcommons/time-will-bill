//! Area `exchange`: import and export. The old Import/Export page, the detailed time export with
//! email and price columns, the report, payroll and labor-compliance downloads, the CSV/Excel
//! import with column matching, preview, load and undo, and the Toggl import.

pub mod api;
pub mod exports;
pub mod history;
pub mod imports;
pub mod reports;
pub mod rules;
pub mod sheet;

use twb_core::{Area, Money, Need, Setting};

/// Price names that a column mapping carries as keys (the value is a column number, not a price).
const IMPORT_FIELDS: &[&str] = &[
    "default_hourly_rate",
    "hourly_rate",
    "budget_amount",
    "amount",
    "tax_amount",
    "unit_price",
];

pub fn area() -> Area {
    Area::new("exchange")
        .module("import_export")
        .routes(|r| {
            let signed = || Need::signed_in();
            let reports_read = || Need::signed_in().token("read:reports");
            r.get(
                "/api/v1/exports/history",
                reports_read(),
                api::exports_history,
            )
            .get(
                "/api/v1/exports/time-entries",
                Need::signed_in().token("read:time_entries"),
                api::export_time_entries,
            )
            .get(
                "/api/v1/exports/projects-report",
                reports_read(),
                api::export_project_report,
            )
            .get(
                "/api/v1/exports/users-report",
                reports_read(),
                api::export_user_report,
            )
            .get(
                "/api/v1/exports/tasks-report",
                reports_read(),
                api::export_task_report,
            )
            .get(
                "/api/v1/exports/unpaid-hours",
                reports_read(),
                api::export_unpaid_hours,
            )
            .get(
                "/api/v1/exports/profit",
                Need::admin().file_money(Money::PricesAndCosts),
                api::export_profit,
            )
            .get(
                "/api/v1/exports/summary.pdf",
                reports_read(),
                api::export_summary_pdf,
            )
            .get(
                "/api/v1/exports/payroll",
                reports_read(),
                api::export_payroll,
            )
            .get(
                "/api/v1/exports/{id}/download",
                reports_read().file_money_in_handler(Money::PricesAndCosts),
                api::export_download,
            )
            .get("/api/v1/exports/{id}", reports_read(), api::export_get)
            .post("/api/v1/exports/gdpr", signed(), api::export_gdpr)
            .post("/api/v1/exports/filtered", signed(), api::export_filtered)
            .get("/api/v1/imports/history", signed(), api::imports_history)
            .get(
                "/api/v1/imports/templates/time-entries",
                signed(),
                api::template_time_entries,
            )
            .get(
                "/api/v1/imports/templates/clients",
                signed(),
                api::template_clients,
            )
            .get("/api/v1/imports/{id}", signed(), api::import_get)
            .post("/api/v1/imports/{id}/undo", signed(), api::import_undo)
            .post(
                "/api/v1/imports/wizard/inspect",
                signed(),
                api::wizard_inspect,
            )
            .post(
                "/api/v1/imports/wizard/preview",
                signed().takes(IMPORT_FIELDS),
                api::wizard_preview,
            )
            .post(
                "/api/v1/imports/wizard/load",
                signed().takes(IMPORT_FIELDS),
                api::wizard_load,
            )
            .post(
                "/api/v1/imports/csv",
                Need::admin_or("create_clients"),
                api::import_csv,
            )
            .post(
                "/api/v1/imports/csv/clients",
                Need::admin_or("create_clients"),
                api::import_clients_csv,
            )
            .post(
                "/api/v1/imports/toggl",
                Need::admin_or("create_clients"),
                api::import_toggl,
            )
        })
        .settings(&[Setting::bool(
            "ui_show_import_export",
            true,
            "Show Import/Export in the menu",
        )
        .person()])
        .events(&["export.completed", "import.completed", "import.undone"])
}

twb_core::export_types!(
    "exchange",
    history::ExportRecord,
    history::ImportRecord,
    api::ExportCreated,
    api::InspectReply,
    api::FieldInfo,
    api::TypeInfo,
    imports::PreviewRow,
    imports::PreviewReply,
    imports::ImportSummary,
    imports::LoadReply,
    twb_core::Page<history::ExportRecord>,
    twb_core::Page<history::ImportRecord>,
    twb_core::ListQuery,
);
