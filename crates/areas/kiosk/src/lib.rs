//! Area `kiosk`: the kiosk interface for barcode scanning, stock changes, the timer and the
//! workday clock. The old program: `app/routes/kiosk.py`, `app/templates/kiosk/` and
//! `app/static/kiosk-*.js`.

pub mod api;

use twb_core::{Area, Need, Setting};

pub fn area() -> Area {
    Area::new("kiosk")
        .module("kiosk")
        .routes(|r| {
            r.get(
                "/api/v1/kiosk/login/people",
                Need::public("kiosk sign-in: the list of people before sign-in"),
                api::kiosk_login_people,
            )
            .post(
                "/api/v1/kiosk/login",
                Need::public("kiosk sign-in"),
                api::kiosk_login,
            )
            .get("/api/v1/kiosk/status", Need::signed_in(), api::kiosk_status)
                .get("/api/kiosk/settings", Need::signed_in(), api::settings)
                .get("/api/kiosk/warehouses", Need::signed_in(), api::warehouses)
                .get("/api/kiosk/projects", Need::signed_in(), api::projects)
                .post(
                    "/api/kiosk/barcode-lookup",
                    Need::signed_in(),
                    api::barcode_lookup,
                )
                .post(
                    "/api/kiosk/adjust-stock",
                    Need::perm("manage_stock_movements"),
                    api::adjust_stock,
                )
                .post(
                    "/api/kiosk/transfer-stock",
                    Need::perm("transfer_stock"),
                    api::transfer_stock,
                )
                .get(
                    "/api/kiosk/timer-status",
                    Need::signed_in(),
                    api::timer_status,
                )
                .post(
                    "/api/kiosk/start-timer",
                    Need::signed_in(),
                    api::start_timer,
                )
                .post("/api/kiosk/stop-timer", Need::signed_in(), api::stop_timer)
                .get(
                    "/api/kiosk/workday-status",
                    Need::signed_in(),
                    api::workday_status,
                )
                .post(
                    "/api/kiosk/start-workday",
                    Need::signed_in(),
                    api::start_workday,
                )
                .post(
                    "/api/kiosk/end-workday",
                    Need::signed_in(),
                    api::end_workday,
                )
        })
        .settings(&[Setting::bool("ui_show_kiosk", true, "Show Kiosk Mode in the menu").person()])
        .settings_page("kiosk", &["ui_show_kiosk"])
        .events(&[
            "stock_movement.kiosk_adjustment",
            "stock_movement.kiosk_transfer",
        ])
}

twb_core::export_types!(
    "kiosk",
    api::KioskSettings,
    api::KioskStatus,
    api::KioskPerson,
    api::KioskLoginPeople,
    api::WarehouseChoice,
    api::WarehouseList,
    api::ProjectChoice,
    api::ProjectList,
    api::KioskItem,
    api::StockLevel,
    api::BarcodeReply,
    api::AdjustReply,
    api::TransferReply,
    api::TimerInfo,
    api::TimerStatusReply,
    api::StartTimerReply,
    api::StopTimerReply,
    api::WorkdayStatusReply,
    api::StartWorkdayReply,
    api::EndWorkdayReply,
);
