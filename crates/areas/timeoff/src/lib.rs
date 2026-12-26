//! Time off and holidays: leave types (with accrual and carry-over rules), requests and approvals,
//! leave balances on any date, company holidays and public holiday calendars by country and region.
//! Calendar views use `store::get_holidays_for_calendar` and `store::get_time_off_for_calendar`.

pub mod api;
pub mod attendance;
pub mod holidays;
pub mod pdf;
pub mod rules;
pub mod store;

use twb_core::{Area, Need};

pub fn area() -> Area {
    Area::new("timeoff")
        .routes(|r| {
            r.get(
                "/api/v1/time-off/leave-types",
                Need::signed_in().token("read:reports"),
                api::list_leave_types,
            )
            .post(
                "/api/v1/time-off/leave-types",
                Need::admin().token("write:reports"),
                api::create_leave_type,
            )
            .put(
                "/api/v1/time-off/leave-types/{id}",
                Need::admin().token("write:reports"),
                api::update_leave_type,
            )
            .delete(
                "/api/v1/time-off/leave-types/{id}",
                Need::admin().token("write:reports"),
                api::delete_leave_type,
            )
            .get(
                "/api/v1/time-off/requests",
                Need::signed_in().token("read:time_entries"),
                api::list_requests,
            )
            .post(
                "/api/v1/time-off/requests",
                Need::signed_in().token("write:time_entries"),
                api::create_request,
            )
            .get(
                "/api/v1/time-off/requests/{id}",
                Need::signed_in().token("read:time_entries"),
                api::get_request,
            )
            .get(
                "/api/v1/time-off/requests/{id}/pdf",
                Need::signed_in().token("read:time_entries"),
                api::request_pdf,
            )
            .post(
                "/api/v1/time-off/requests/{id}/approve",
                Need::signed_in().token("write:time_entries"),
                api::approve_request,
            )
            .post(
                "/api/v1/time-off/requests/{id}/reject",
                Need::signed_in().token("write:time_entries"),
                api::reject_request,
            )
            .post(
                "/api/v1/time-off/requests/{id}/cancel",
                Need::signed_in().token("write:time_entries"),
                api::cancel_request,
            )
            .delete(
                "/api/v1/time-off/requests/{id}",
                Need::signed_in().token("write:time_entries"),
                api::delete_request,
            )
            .get(
                "/api/v1/time-off/balances",
                Need::signed_in().token("read:time_entries"),
                api::balances,
            )
            .get(
                "/api/v1/time-off/holidays",
                Need::signed_in().token("read:reports"),
                api::list_holidays,
            )
            .post(
                "/api/v1/time-off/holidays",
                Need::admin().token("write:reports"),
                api::create_holiday,
            )
            .delete(
                "/api/v1/time-off/holidays/{id}",
                Need::admin().token("write:reports"),
                api::delete_holiday,
            )
            .get(
                "/api/v1/time-off/holidays/countries",
                Need::signed_in().token("read:reports"),
                api::holiday_countries,
            )
            .get(
                "/api/v1/time-off/holidays/calendar",
                Need::signed_in().token("read:reports"),
                api::holiday_calendar,
            )
            .post(
                "/api/v1/time-off/holidays/import",
                Need::admin().token("write:reports"),
                api::import_holidays,
            )
        })
        .events(&[
            "time_off.leave_type.created",
            "time_off.leave_type.updated",
            "time_off.leave_type.deleted",
            "time_off.request.created",
            "time_off.request.approved",
            "time_off.request.rejected",
            "time_off.request.cancelled",
            "time_off.request.deleted",
            "time_off.holiday.created",
            "time_off.holiday.deleted",
            "time_off.holidays.imported",
        ])
}

twb_core::export_types!(
    "timeoff",
    store::LeaveType,
    store::TimeOffRequest,
    store::CompanyHoliday,
    store::Balance,
    store::CalendarItem,
    holidays::CountryInfo,
    holidays::RegionInfo,
    holidays::HolidayOccurrence,
    rules::TimeOffRequestStatus,
    api::LeaveTypesReply,
    api::BalancesReply,
    api::RequestDetailReply,
    api::CountriesReply,
    api::CalendarReply,
    api::ImportReply,
    twb_core::Page<store::TimeOffRequest>,
    twb_core::Page<store::CompanyHoliday>,
    twb_core::ListQuery,
);
