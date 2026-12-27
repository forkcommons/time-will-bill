//! Area `mileage`: mileage entries, GPS tracks, per diem claims and per diem rates.
//!
//! Tables: `mileage`, `mileage_tracks`, `per_diems`, `per_diem_rates`.
//! The old screens had two menus (Mileage, Per Diem); both live in this area, each with its
//! own module switch (`mileage`, `per_diem`).

pub mod api;
pub mod pdf;
pub mod rules;
pub mod store;

use twb_core::{Area, Need, Permission, Setting};

const RATES_VIEW: Permission = Permission {
    name: "per_diem_rates.view",
    description: "View per diem rates",
    category: "finance",
    roles: &["admin"],
};
const RATES_CREATE: Permission = Permission {
    name: "per_diem_rates.create",
    description: "Create per diem rates",
    category: "finance",
    roles: &["admin"],
};
const RATES_EDIT: Permission = Permission {
    name: "per_diem_rates.edit",
    description: "Edit per diem rates",
    category: "finance",
    roles: &["admin"],
};
const RATES_DELETE: Permission = Permission {
    name: "per_diem_rates.delete",
    description: "Delete per diem rates",
    category: "finance",
    roles: &["admin"],
};

/// The money keys of a mileage entry that stay visible on doors that give the person's own rows or
/// the rows they may approve.
const OWN_MONEY_MILEAGE: &[&str] = &[
    "calculated_amount",
    "total_amount",
    "rate_per_km",
    "rate_per_mile",
    "amount",
    "expense_amount",
    "expense_total",
];
/// Price keys that a mileage form takes from a person who may not see prices.
const TYPED_MILEAGE: &[&str] = &["rate_per_km"];
/// Price keys that a per diem claim form takes from a person who may not see prices.
const TYPED_PER_DIEM: &[&str] = &[
    "full_day_rate",
    "half_day_rate",
    "breakfast_deduction",
    "lunch_deduction",
    "dinner_deduction",
];
/// Price keys that a per diem rate form takes from a person who may not see prices.
const TYPED_RATES: &[&str] = &[
    "full_day_rate",
    "half_day_rate",
    "breakfast_rate",
    "lunch_rate",
    "dinner_rate",
    "incidental_rate",
];
/// The money keys of a per diem claim that stay visible on those doors.
const OWN_MONEY_PER_DIEM: &[&str] = &[
    "calculated_amount",
    "total_amount",
    "full_day_rate",
    "half_day_rate",
    "breakfast_rate",
    "lunch_rate",
    "dinner_rate",
    "incidental_rate",
    "breakfast_deduction",
    "lunch_deduction",
    "dinner_deduction",
    "amount",
    "expense_amount",
    "expense_total",
];

pub fn area() -> Area {
    Area::new("mileage")
        .module("mileage")
        .permission(RATES_VIEW)
        .permission(RATES_CREATE)
        .permission(RATES_EDIT)
        .permission(RATES_DELETE)
        .routes(|r| {
            // --- Mileage (old /api/v1/mileage and the old screens) ---
            r.get(
                "/api/v1/mileage",
                Need::signed_in()
                    .shows(OWN_MONEY_MILEAGE)
                    .token("read:mileage"),
                api::list_mileage,
            )
            .get(
                "/api/v1/mileage/summary",
                Need::signed_in().shows(OWN_MONEY_MILEAGE),
                api::summary_mileage,
            )
            .get(
                "/api/v1/mileage/default-rates",
                Need::signed_in(),
                api::default_rates,
            )
            .get("/api/v1/mileage/choices", Need::signed_in(), api::choices)
            .get(
                "/api/v1/mileage/export/csv",
                Need::signed_in().shows(OWN_MONEY_MILEAGE),
                api::export_mileage_csv,
            )
            .get(
                "/api/v1/mileage/export/pdf",
                Need::signed_in().shows(OWN_MONEY_MILEAGE),
                api::export_mileage_pdf,
            )
            .get(
                "/api/v1/mileage/{id}",
                Need::signed_in()
                    .shows(OWN_MONEY_MILEAGE)
                    .token("read:mileage"),
                api::get_mileage,
            )
            .post(
                "/api/v1/mileage",
                Need::signed_in()
                    .shows(OWN_MONEY_MILEAGE)
                    .takes(TYPED_MILEAGE)
                    .token("write:mileage"),
                api::create_mileage,
            )
            .put(
                "/api/v1/mileage/{id}",
                Need::signed_in()
                    .shows(OWN_MONEY_MILEAGE)
                    .takes(TYPED_MILEAGE)
                    .token("write:mileage"),
                api::update_mileage,
            )
            .patch(
                "/api/v1/mileage/{id}",
                Need::signed_in()
                    .shows(OWN_MONEY_MILEAGE)
                    .takes(TYPED_MILEAGE)
                    .token("write:mileage"),
                api::update_mileage,
            )
            .delete(
                "/api/v1/mileage/{id}",
                Need::signed_in().token("write:mileage"),
                api::api_reject_mileage,
            )
            .post(
                "/api/v1/mileage/{id}/delete",
                Need::signed_in(),
                api::delete_mileage,
            )
            .post(
                "/api/v1/mileage/{id}/approve",
                Need::admin().shows(OWN_MONEY_MILEAGE),
                api::approve_mileage,
            )
            .post(
                "/api/v1/mileage/{id}/reject",
                Need::admin().shows(OWN_MONEY_MILEAGE),
                api::reject_mileage,
            )
            .post(
                "/api/v1/mileage/{id}/reimburse",
                Need::admin().shows(OWN_MONEY_MILEAGE),
                api::reimburse_mileage,
            )
            .post(
                "/api/v1/mileage/bulk-delete",
                Need::signed_in(),
                api::bulk_delete_mileage,
            )
            .post(
                "/api/v1/mileage/bulk-status",
                Need::signed_in(),
                api::bulk_status_mileage,
            )
            // --- GPS tracking (old /api/mileage/gps/... and /mileage/gps) ---
            .post(
                "/api/v1/mileage/gps/start",
                Need::signed_in(),
                api::gps_start,
            )
            .post(
                "/api/v1/mileage/gps/{track_id}/point",
                Need::signed_in(),
                api::gps_point,
            )
            .post(
                "/api/v1/mileage/gps/{track_id}/stop",
                Need::signed_in(),
                api::gps_stop,
            )
            .post(
                "/api/v1/mileage/gps/{track_id}/expense",
                Need::signed_in()
                    .shows(OWN_MONEY_MILEAGE)
                    .takes(TYPED_MILEAGE),
                api::gps_expense,
            )
            // --- Per diem (old /api/v1/per-diems and the old screens) ---
            .get(
                "/api/v1/per-diems",
                Need::signed_in()
                    .shows(OWN_MONEY_PER_DIEM)
                    .token("read:per_diem")
                    .module("per_diem"),
                api::list_per_diem,
            )
            .get(
                "/api/v1/per-diems/summary",
                Need::signed_in()
                    .shows(OWN_MONEY_PER_DIEM)
                    .module("per_diem"),
                api::summary_per_diem,
            )
            .get(
                "/api/v1/per-diems/choices",
                Need::signed_in().module("per_diem"),
                api::choices,
            )
            .get(
                "/api/v1/per-diems/export/csv",
                Need::signed_in()
                    .shows(OWN_MONEY_PER_DIEM)
                    .module("per_diem"),
                api::export_per_diem_csv,
            )
            .get(
                "/api/v1/per-diems/export/pdf",
                Need::signed_in()
                    .shows(OWN_MONEY_PER_DIEM)
                    .module("per_diem"),
                api::export_per_diem_pdf,
            )
            .get(
                "/api/v1/per-diems/{id}",
                Need::signed_in()
                    .shows(OWN_MONEY_PER_DIEM)
                    .token("read:per_diem")
                    .module("per_diem"),
                api::get_per_diem,
            )
            .post(
                "/api/v1/per-diems",
                Need::signed_in()
                    .shows(OWN_MONEY_PER_DIEM)
                    .takes(TYPED_PER_DIEM)
                    .token("write:per_diem")
                    .module("per_diem"),
                api::create_per_diem,
            )
            .put(
                "/api/v1/per-diems/{id}",
                Need::signed_in()
                    .shows(OWN_MONEY_PER_DIEM)
                    .takes(TYPED_PER_DIEM)
                    .token("write:per_diem")
                    .module("per_diem"),
                api::update_per_diem,
            )
            .patch(
                "/api/v1/per-diems/{id}",
                Need::signed_in()
                    .shows(OWN_MONEY_PER_DIEM)
                    .takes(TYPED_PER_DIEM)
                    .token("write:per_diem")
                    .module("per_diem"),
                api::update_per_diem,
            )
            .delete(
                "/api/v1/per-diems/{id}",
                Need::signed_in().token("write:per_diem").module("per_diem"),
                api::api_reject_per_diem,
            )
            .post(
                "/api/v1/per-diems/{id}/delete",
                Need::signed_in().module("per_diem"),
                api::delete_per_diem,
            )
            .post(
                "/api/v1/per-diems/{id}/approve",
                Need::admin().shows(OWN_MONEY_PER_DIEM).module("per_diem"),
                api::approve_per_diem,
            )
            .post(
                "/api/v1/per-diems/{id}/reject",
                Need::admin().shows(OWN_MONEY_PER_DIEM).module("per_diem"),
                api::reject_per_diem,
            )
            .post(
                "/api/v1/per-diems/{id}/reimburse",
                Need::admin().shows(OWN_MONEY_PER_DIEM).module("per_diem"),
                api::reimburse_per_diem,
            )
            .post(
                "/api/v1/per-diems/bulk-delete",
                Need::signed_in().module("per_diem"),
                api::bulk_delete_per_diem,
            )
            .post(
                "/api/v1/per-diems/bulk-status",
                Need::signed_in().module("per_diem"),
                api::bulk_status_per_diem,
            )
            .post(
                "/api/v1/per-diems/calculate-days",
                Need::signed_in().module("per_diem"),
                api::calculate_days,
            )
            // --- Per diem rates ---
            .get(
                "/api/v1/per-diem-rates",
                Need::admin_or("per_diem_rates.view")
                    .token("read:per_diem")
                    .module("per_diem"),
                api::list_rates,
            )
            .get(
                "/api/v1/per-diem-rates/search",
                Need::signed_in().module("per_diem"),
                api::search_rates,
            )
            .get(
                "/api/v1/per-diem-rates/{id}",
                Need::admin_or("per_diem_rates.view")
                    .token("read:per_diem")
                    .module("per_diem"),
                api::get_rate,
            )
            .post(
                "/api/v1/per-diem-rates",
                Need::perm("per_diem_rates.create")
                    .token("admin:all")
                    .module("per_diem")
                    .takes(TYPED_RATES),
                api::create_rate,
            )
            .put(
                "/api/v1/per-diem-rates/{id}",
                Need::perm("per_diem_rates.edit")
                    .module("per_diem")
                    .takes(TYPED_RATES),
                api::update_rate,
            )
            .patch(
                "/api/v1/per-diem-rates/{id}",
                Need::perm("per_diem_rates.edit")
                    .module("per_diem")
                    .takes(TYPED_RATES),
                api::update_rate,
            )
            .delete(
                "/api/v1/per-diem-rates/{id}",
                Need::perm("per_diem_rates.delete").module("per_diem"),
                api::delete_rate,
            )
        })
        .settings(&[
            Setting::bool("ui_show_mileage", true, "Show Mileage in the menu").person(),
            Setting::bool("ui_show_per_diem", true, "Show Per Diem in the menu").person(),
        ])
        .settings_page("mileage", &["ui_show_mileage", "ui_show_per_diem"])
        .events(&[
            "mileage.created",
            "mileage.updated",
            "mileage.deleted",
            "mileage.approved",
            "mileage.rejected",
            "mileage.reimbursed",
            "per_diem.created",
            "per_diem.updated",
            "per_diem.deleted",
            "per_diem.approved",
            "per_diem.rejected",
            "per_diem.reimbursed",
            "per_diem_rate.created",
            "per_diem_rate.updated",
            "per_diem_rate.deleted",
        ])
        .price_keys(&[
            "calculated_amount",
            "total_amount",
            "rate_per_km",
            "rate_per_mile",
            "full_day_rate",
            "half_day_rate",
            "breakfast_rate",
            "lunch_rate",
            "dinner_rate",
            "incidental_rate",
            "breakfast_deduction",
            "lunch_deduction",
            "dinner_deduction",
            "amount",
            "expense_amount",
            "expense_total",
        ])
}

twb_core::export_types!(
    "mileage",
    store::MileageEntry,
    store::PerDiem,
    store::PerDiemRate,
    store::MileageTrack,
    store::TrackPoint,
    store::MileageSummary,
    store::PerDiemSummary,
    store::BulkResult,
    store::ExpenseRef,
    api::Choice,
    api::Choices,
    api::CalculatedDays,
    rules::Status,
    twb_core::Page<store::MileageEntry>,
    twb_core::ListQuery,
);

#[cfg(test)]
mod tests {
    #[test]
    fn the_area_has_its_name() {
        assert_eq!(super::area().name, "mileage");
    }
}
