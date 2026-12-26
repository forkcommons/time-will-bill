//! Area `planning`: the utilization and capacity reports, the project forecast, the analytics
//! forecasts, the old team schedule and the team planning board.
//!
//! Tables it writes: `planning_assignments`. The other areas' tables are read with SQL, or changed
//! through their public functions (`twb_tasks::save_task`, `twb_projects`, `twb_prices`).

pub mod ai;
pub mod analytics;
pub mod api;
pub mod forecast;
pub mod rules;
pub mod schedule;
pub mod utilization;

use twb_core::{Area, Need};

pub fn area() -> Area {
    Area::new("planning")
        .routes(|r| {
            // Utilization and capacity reports.
            r.get(
                "/api/v1/reports/utilization",
                Need::signed_in().module("reports").token("read:reports"),
                api::utilization,
            )
            .get(
                "/api/v1/reports/capacity",
                Need::signed_in().token("read:reports"),
                api::capacity,
            )
            .get(
                "/api/v1/reports/capacity.csv",
                Need::signed_in().token("read:reports"),
                api::capacity_csv,
            )
            // Project forecast (old /api/projects/<id>/forecast).
            .get(
                "/api/projects/{project_id}/forecast",
                Need::signed_in(),
                api::project_forecast,
            )
            .get(
                "/api/v1/projects/{project_id}/forecast",
                Need::signed_in(),
                api::project_forecast,
            )
            // Analytics forecasts (old /api/analytics/...).
            .get(
                "/api/analytics/org-forecast",
                Need::signed_in().module("analytics"),
                api::org_forecast,
            )
            .get(
                "/api/v1/analytics/org-forecast",
                Need::signed_in().module("analytics"),
                api::org_forecast,
            )
            .get(
                "/api/analytics/hours-forecast",
                Need::signed_in().module("analytics"),
                api::hours_forecast_api,
            )
            .get(
                "/api/v1/analytics/hours-forecast",
                Need::signed_in().module("analytics"),
                api::hours_forecast_api,
            )
            // Resource allocation by project (old /api/budget/resource-allocation/<id>).
            .get(
                "/api/budget/resource-allocation/{project_id}",
                Need::signed_in().module("budget_alerts"),
                api::resource_allocation_api,
            )
            .get(
                "/api/v1/budget/resource-allocation/{project_id}",
                Need::signed_in().module("budget_alerts"),
                api::resource_allocation_api,
            )
            // Old team schedule.
            .get(
                "/api/v1/resource-scheduling",
                Need::signed_in().token("read:projects"),
                api::resource_schedule,
            )
            .post(
                "/api/v1/resource-scheduling/allocations",
                Need::signed_in().token("write:tasks"),
                api::create_allocation,
            )
            // The team planning board (line 90).
            .get(
                "/api/v1/planning/schedule",
                Need::signed_in(),
                api::planning_schedule,
            )
            .post(
                "/api/v1/planning/assignments",
                Need::admin_or("view_all_time_entries").token("write:tasks"),
                api::assignment_create,
            )
            .put(
                "/api/v1/planning/assignments/{id}",
                Need::admin_or("view_all_time_entries").token("write:tasks"),
                api::assignment_update,
            )
            .patch(
                "/api/v1/planning/assignments/{id}",
                Need::admin_or("view_all_time_entries").token("write:tasks"),
                api::assignment_update,
            )
            .delete(
                "/api/v1/planning/assignments/{id}",
                Need::admin_or("view_all_time_entries").token("write:tasks"),
                api::assignment_delete,
            )
        })
        .price_keys(&["budget_amount_used", "budget_amount_remaining"])
        .cost_keys(&["cost", "total_cost"])
        .events(&[
            "planning.assignment.created",
            "planning.assignment.updated",
            "planning.assignment.deleted",
        ])
}

twb_core::export_types!(
    "planning",
    utilization::UtilizationRow,
    utilization::UtilizationReport,
    utilization::PersonChoice,
    utilization::CapacityRow,
    utilization::MonthUtilization,
    api::CapacityReply,
    forecast::Forecast,
    forecast::ForecastPayload,
    forecast::AiInsights,
    forecast::DayHours,
    forecast::BurnTrend,
    rules::DeadlineRisk,
    analytics::AllocationUser,
    analytics::ResourceAllocation,
    analytics::OrgUtilizationForecast,
    analytics::HoursForecast,
    analytics::HistoricalHours,
    analytics::ForecastBand,
    schedule::ScheduleCell,
    schedule::ScheduleLane,
    schedule::ScheduleAllocation,
    schedule::SchedulePayload,
    schedule::BoardAssignment,
    schedule::BoardTask,
    schedule::BoardLeave,
    schedule::BoardCell,
    schedule::BoardLane,
    schedule::BoardMilestone,
    schedule::BoardHoliday,
    schedule::ProjectChoice,
    schedule::PlanningBoard,
    schedule::AssignmentInput,
    schedule::AssignmentChange,
);
