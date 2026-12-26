//! Area `budgets`: project budgets in hours and money, per-person and per-task budgets, budgets
//! that reset each month, budget alerts with mail, and the forecasting reports.

pub mod api;
pub mod rules;
pub mod store;

use twb_core::{Area, Job, Need, Setting};

const EDIT: Need = Need::perm("manage_project_costs").token("write:projects");

pub fn area() -> Area {
    Area::new("budgets")
        .module("budget_alerts")
        .routes(|r| {
            // The old session doors used by the budget pages.
            r.get("/api/budget/alerts", Need::signed_in(), api::alerts_old)
                .post(
                    "/api/budget/alerts/{id}/acknowledge",
                    Need::signed_in(),
                    api::acknowledge_old,
                )
                .get(
                    "/api/budget/burn-rate/{project_id}",
                    Need::signed_in().token("read:budget_alerts"),
                    api::burn_rate,
                )
                .get(
                    "/api/budget/completion-estimate/{project_id}",
                    Need::signed_in().token("read:budget_alerts"),
                    api::completion_estimate,
                )
                .get(
                    "/api/budget/resource-allocation/{project_id}",
                    Need::signed_in().token("read:budget_alerts"),
                    api::resource_allocation,
                )
                .get(
                    "/api/budget/cost-trends/{project_id}",
                    Need::signed_in().token("read:budget_alerts"),
                    api::cost_trends,
                )
                .get(
                    "/api/budget/status/{project_id}",
                    Need::signed_in().token("read:budget_alerts"),
                    api::status,
                )
                .get(
                    "/api/budget/summary",
                    Need::signed_in().token("read:budget_alerts"),
                    api::summary,
                )
                .post(
                    "/api/budget/check-alerts/{project_id}",
                    Need::admin(),
                    api::check_alerts_old,
                )
                // The old API v1 doors.
                .get(
                    "/api/v1/budget-alerts",
                    Need::signed_in().token("read:budget_alerts"),
                    api::list_v1,
                )
                .post(
                    "/api/v1/budget-alerts",
                    Need::admin().token("admin:all"),
                    api::create_v1,
                )
                .post(
                    "/api/v1/budget-alerts/{alert_id}/ack",
                    Need::signed_in().token("write:budget_alerts"),
                    api::ack_v1,
                )
                // The doors of the new screens and of the agreed plan.
                .get("/api/v1/budgets/summary", Need::signed_in(), api::summary)
                .get(
                    "/api/v1/budgets/projects/{project_id}",
                    Need::signed_in().token("read:budget_alerts"),
                    api::view,
                )
                .put(
                    "/api/v1/budgets/projects/{project_id}/people/{user_id}",
                    EDIT,
                    api::set_person,
                )
                .delete(
                    "/api/v1/budgets/projects/{project_id}/people/{user_id}",
                    EDIT,
                    api::delete_person,
                )
                .put(
                    "/api/v1/budgets/projects/{project_id}/tasks/{task_id}",
                    EDIT,
                    api::set_task,
                )
                .delete(
                    "/api/v1/budgets/projects/{project_id}/tasks/{task_id}",
                    EDIT,
                    api::delete_task,
                )
                .put(
                    "/api/v1/budgets/projects/{project_id}/settings",
                    EDIT,
                    api::set_settings,
                )
                .post(
                    "/api/v1/budgets/projects/{project_id}/check-alerts",
                    Need::admin(),
                    api::check_alerts_new,
                )
                .get(
                    "/api/v1/budgets/estimates-vs-actuals",
                    Need::signed_in().token("read:budget_alerts"),
                    api::estimate_actuals,
                )
                .get(
                    "/api/v1/budgets/timesheet-warning",
                    Need::signed_in().token("read:budget_alerts"),
                    api::timesheet_warning,
                )
        })
        .settings(&[Setting::bool(
            "ui_show_budget_alerts",
            true,
            "Show Budget Alerts in the menu",
        )
        .person()])
        .settings_page("budgets", &["ui_show_budget_alerts"])
        .price_keys(&[
            "consumed_amount",
            "remaining_amount",
            "remaining_budget",
            "period_total",
            "daily_burn_rate",
            "weekly_burn_rate",
            "monthly_burn_rate",
            "total_budget",
            "total_consumed",
            "average_cost_per_period",
            "cost",
            "total_cost",
            "cost_percentage",
        ])
        .events(&[
            "budget_alert.created",
            "budget_alert.acknowledged",
            "budget.updated",
        ])
        .job(Job::every(
            "budgets.check_budget_alerts",
            6 * 60 * 60,
            store::check_all_budget_alerts,
        ))
}

twb_core::export_types!(
    "budgets",
    store::BudgetAlert,
    store::BudgetStatus,
    store::BurnRate,
    store::CompletionEstimate,
    store::ResourceUser,
    store::ResourceAllocation,
    store::TrendPeriod,
    store::CostTrends,
    store::AlertStats,
    store::BudgetSummary,
    store::PersonBudget,
    store::TaskBudget,
    store::UserOption,
    store::TaskOption,
    store::BudgetChoices,
    store::ProjectBudgetView,
    store::TimesheetWarning,
    store::TimesheetWarningReply,
    store::TaskVariance,
    store::ProjectVariance,
    store::EstimateActuals,
    api::PersonBudgetInput,
    api::TaskBudgetInput,
    api::SettingsInput,
);

#[cfg(test)]
mod tests {
    #[test]
    fn the_area_has_its_name() {
        assert_eq!(super::area().name, "budgets");
    }
}
