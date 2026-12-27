//! Area `reports`: the reports pages, the analytics and productivity charts, the time report,
//! the uninvoiced report, the receivables aging report and the profitability report, and how a
//! report is exported to CSV, Excel and PDF.
//!
//! The saved report views and share links are read and written by the `ownreports` area; this
//! area keeps its report-filter shape on top of those functions. All other tables are read with SQL.

pub mod analytics;
pub mod api;
pub mod pages;
pub mod rules;
pub mod store;

use twb_core::{Area, Need, Setting};

const READ: Need = Need::signed_in().module("reports").token("read:reports");
const READ_SESSION: Need = Need::signed_in().module("reports");
const WRITE: Need = Need::signed_in().module("reports").token("write:reports");
const MONEY_REPORT: Need = Need::admin_or("view_all_reports")
    .module("reports")
    .token("read:reports");
const ADMIN_REPORT: Need = Need::admin().module("reports").token("read:reports");
const ANALYTICS: Need = Need::signed_in().module("analytics");
const ANALYTICS_API: Need = Need::signed_in().module("analytics").token("read:reports");
const PLAIN: Need = Need::signed_in().module("reports").token("read:reports");
const PLAIN_SESSION: Need = Need::signed_in().module("reports");

pub fn area() -> Area {
    Area::new("reports")
        .settings(&[
            Setting::bool("allow_analytics", true, "Allow anonymous analytics sharing"),
            Setting::bool("ui_show_reports", true, "Show Reports in the menu").person(),
            Setting::bool("ui_show_analytics", true, "Show Analytics in the menu").person(),
        ])
        .price_keys(&[
            "amount",
            "total_amount",
            "estimated_amount",
            "total_estimated_amount",
            "total_revenue",
            "avg_hourly_rate",
            "project_revenue",
            "total_billable_amount",
            "total_value",
            "total_project_value",
            "fees",
            "revenue",
            "work_value",
            "total_open_amount",
            "not_due_amount",
            "days_1_30_amount",
            "days_31_60_amount",
            "days_61_90_amount",
            "over_90_amount",
            "open_amount",
            "paid_amount",
            "credited_amount",
            "show_rate",
            "total_payments",
            "payment_fees",
        ])
        .cost_keys(&[
            "total_costs",
            "billable_costs",
            "total_billable_costs",
            "expenses",
            "project_costs",
            "total_cost",
            "margin",
            "margin_percent",
            "unknown_cost_hours",
        ])
        .routes(|r| {
            r.get("/api/v1/reports/options", READ, api::options)
                .get("/api/v1/reports/overview", READ, api::overview)
                .get("/api/v1/reports/week-in-review", READ, api::week_in_review)
                .get("/api/v1/reports/comparison", READ, api::comparison)
                .get("/api/v1/reports/summary-page", READ, api::summary_page)
                .get("/api/v1/reports/summary", READ, api::summary)
                .get("/api/v1/reports/summary.csv", READ, api::summary_csv)
                .get("/api/v1/reports/summary.xlsx", READ, api::summary_xlsx)
                .get("/api/v1/reports/summary.pdf", READ, api::summary_pdf)
                // Project report.
                .get("/api/v1/reports/project", READ, api::project_report)
                .get("/api/v1/reports/project.csv", READ, api::project_csv)
                .get("/api/v1/reports/project.xlsx", READ, api::project_xlsx)
                .get("/api/v1/reports/project.pdf", READ, api::project_pdf)
                // User report.
                .get("/api/v1/reports/user", READ, api::user_report)
                .get("/api/v1/reports/user.csv", READ, api::user_csv)
                .get("/api/v1/reports/user.xlsx", READ, api::user_xlsx)
                .get("/api/v1/reports/user.pdf", READ, api::user_pdf)
                .get(
                    "/api/v1/reports/user/entries.xlsx",
                    READ,
                    api::user_entries_xlsx,
                )
                // Task report.
                .get("/api/v1/reports/task", READ, api::task_report)
                .get("/api/v1/reports/task.csv", READ, api::task_csv)
                .get("/api/v1/reports/task.xlsx", READ, api::task_xlsx)
                .get("/api/v1/reports/task.pdf", READ, api::task_pdf)
                // Time entries report.
                .get("/api/v1/reports/time-entries", READ, api::time_entries)
                .get(
                    "/api/v1/reports/time-entries.csv",
                    READ,
                    api::time_entries_csv,
                )
                .get(
                    "/api/v1/reports/time-entries.xlsx",
                    READ,
                    api::time_entries_xlsx,
                )
                .get(
                    "/api/v1/reports/time-entries.pdf",
                    READ,
                    api::time_entries_pdf,
                )
                // Unpaid hours.
                .get("/api/v1/reports/unpaid-hours", READ, api::unpaid_hours)
                .get("/api/v1/reports/unpaid-hours.csv", READ, api::unpaid_csv)
                .get("/api/v1/reports/unpaid-hours.xlsx", READ, api::unpaid_xlsx)
                .get("/api/v1/reports/unpaid-hours.pdf", READ, api::unpaid_pdf)
                // Estimates vs actuals.
                .get("/api/v1/reports/estimates-vs-actuals", READ, api::estimates)
                .get(
                    "/api/v1/reports/estimates-vs-actuals.csv",
                    READ,
                    api::estimates_csv,
                )
                .get(
                    "/api/v1/reports/estimates-vs-actuals.xlsx",
                    READ,
                    api::estimates_xlsx,
                )
                .get(
                    "/api/v1/reports/estimates-vs-actuals.pdf",
                    READ,
                    api::estimates_pdf,
                )
                .get(
                    "/reports/api/estimates-vs-actuals",
                    READ_SESSION,
                    api::estimates,
                )
                // Missing hours and the old unbilled API.
                .get(
                    "/api/v1/reports/missing-hours",
                    ADMIN_REPORT,
                    api::missing_hours,
                )
                .get("/api/v1/reports/unbilled", ADMIN_REPORT, api::unbilled)
                // Line 75: time report by client, project, task and person.
                .get("/api/v1/reports/time", READ, api::time_report)
                .get("/api/v1/reports/time.csv", READ, api::time_csv)
                .get("/api/v1/reports/time.xlsx", READ, api::time_xlsx)
                .get("/api/v1/reports/time.pdf", READ, api::time_pdf)
                // Line 78: uninvoiced.
                .get("/api/v1/reports/uninvoiced", MONEY_REPORT, api::uninvoiced)
                .get(
                    "/api/v1/reports/uninvoiced.csv",
                    MONEY_REPORT,
                    api::uninvoiced_csv,
                )
                .get(
                    "/api/v1/reports/uninvoiced.xlsx",
                    MONEY_REPORT,
                    api::uninvoiced_xlsx,
                )
                .get(
                    "/api/v1/reports/uninvoiced.pdf",
                    MONEY_REPORT,
                    api::uninvoiced_pdf,
                )
                // Line 71: receivables aging.
                .get(
                    "/api/v1/reports/receivables",
                    MONEY_REPORT,
                    api::receivables,
                )
                .get(
                    "/api/v1/reports/receivables.csv",
                    MONEY_REPORT,
                    api::receivables_csv,
                )
                .get(
                    "/api/v1/reports/receivables.xlsx",
                    MONEY_REPORT,
                    api::receivables_xlsx,
                )
                .get(
                    "/api/v1/reports/receivables.pdf",
                    MONEY_REPORT,
                    api::receivables_pdf,
                )
                // Line 80: profitability.
                .get("/api/v1/reports/profit", MONEY_REPORT, api::profit)
                .get("/api/v1/reports/profit.csv", MONEY_REPORT, api::profit_csv)
                .get(
                    "/api/v1/reports/profit.xlsx",
                    MONEY_REPORT,
                    api::profit_xlsx,
                )
                .get("/api/v1/reports/profit.pdf", MONEY_REPORT, api::profit_pdf)
                // Saved views and share links.
                .get("/api/v1/reports/views", READ, api::saved_views_list)
                .post("/api/v1/reports/views", WRITE, api::saved_view_save)
                .delete("/api/v1/reports/views/{id}", WRITE, api::saved_view_delete)
                .post(
                    "/api/v1/reports/saved/{view_id}/share",
                    WRITE,
                    api::share_create,
                )
                .delete(
                    "/api/v1/reports/saved/{view_id}/share/{token}",
                    WRITE,
                    api::share_revoke,
                )
                // Old analytics doors (screens) and their v1 aliases.
                .get("/api/analytics/hours-by-day", ANALYTICS, api::hours_by_day)
                .get(
                    "/api/v1/analytics/hours-by-day",
                    ANALYTICS_API,
                    api::hours_by_day,
                )
                .get(
                    "/api/analytics/hours-by-hour",
                    ANALYTICS,
                    api::hours_by_hour,
                )
                .get(
                    "/api/v1/analytics/hours-by-hour",
                    ANALYTICS_API,
                    api::hours_by_hour,
                )
                .get(
                    "/api/analytics/hours-by-project",
                    ANALYTICS,
                    api::hours_by_project,
                )
                .get(
                    "/api/v1/analytics/hours-by-project",
                    ANALYTICS_API,
                    api::hours_by_project,
                )
                .get(
                    "/api/analytics/hours-by-user",
                    ANALYTICS,
                    api::hours_by_user,
                )
                .get(
                    "/api/v1/analytics/hours-by-user",
                    ANALYTICS_API,
                    api::hours_by_user,
                )
                .get(
                    "/api/analytics/billable-vs-nonbillable",
                    ANALYTICS,
                    api::billable_vs_nonbillable,
                )
                .get(
                    "/api/v1/analytics/billable-vs-nonbillable",
                    ANALYTICS_API,
                    api::billable_vs_nonbillable,
                )
                .get(
                    "/api/analytics/weekly-trends",
                    ANALYTICS,
                    api::weekly_trends,
                )
                .get(
                    "/api/v1/analytics/weekly-trends",
                    ANALYTICS_API,
                    api::weekly_trends,
                )
                .get(
                    "/api/analytics/project-efficiency",
                    ANALYTICS,
                    api::project_efficiency,
                )
                .get(
                    "/api/v1/analytics/project-efficiency",
                    ANALYTICS_API,
                    api::project_efficiency,
                )
                .get(
                    "/api/analytics/today-by-task",
                    ANALYTICS,
                    api::today_by_task,
                )
                .get(
                    "/api/v1/analytics/today-by-task",
                    ANALYTICS_API,
                    api::today_by_task,
                )
                .get(
                    "/api/analytics/summary-with-comparison",
                    ANALYTICS,
                    api::summary_with_comparison,
                )
                .get(
                    "/api/v1/analytics/summary-with-comparison",
                    ANALYTICS_API,
                    api::summary_with_comparison,
                )
                .get(
                    "/api/analytics/task-completion",
                    ANALYTICS,
                    api::task_completion,
                )
                .get(
                    "/api/v1/analytics/task-completion",
                    ANALYTICS_API,
                    api::task_completion,
                )
                .get(
                    "/api/analytics/revenue-metrics",
                    ANALYTICS,
                    api::revenue_metrics,
                )
                .get(
                    "/api/v1/analytics/revenue-metrics",
                    ANALYTICS_API,
                    api::revenue_metrics,
                )
                .get("/api/analytics/insights", ANALYTICS, api::insights)
                .get("/api/v1/analytics/insights", ANALYTICS_API, api::insights)
                .get(
                    "/api/analytics/profitability",
                    ANALYTICS,
                    api::profitability,
                )
                .get(
                    "/api/v1/analytics/profitability",
                    ANALYTICS_API,
                    api::profitability,
                )
                // Personal productivity, stats and week comparison.
                .get(
                    "/api/productivity/stats",
                    Need::signed_in(),
                    api::productivity_stats,
                )
                .get(
                    "/api/v1/productivity/stats",
                    Need::signed_in().token("read:reports"),
                    api::productivity_stats,
                )
                .get("/api/stats", Need::signed_in(), api::stats)
                .get(
                    "/api/v1/stats",
                    Need::signed_in().token("read:reports"),
                    api::stats,
                )
                .get(
                    "/api/reports/week-comparison",
                    Need::signed_in(),
                    api::week_comparison,
                )
                .get(
                    "/api/v1/reports/week-comparison",
                    PLAIN,
                    api::week_comparison,
                )
                .get("/reports/comparison", PLAIN_SESSION, api::comparison)
                .post(
                    "/csp-report",
                    Need::public("browsers post Content-Security-Policy reports without a session"),
                    api::csp_report,
                )
        })
}

pub use analytics::{
    ActiveTimer, ChartData, ChartDataset, DailyBreakdown, DayProjectMap, EfficiencyData,
    EfficiencyDataset, FocusStats, HeatCell, Insight, InsightsReply, ProductivityStats,
    ProductivitySummary, ProfitabilityReply, ProjectBreakdown, ProjectColor, RevenueMetrics,
    StatsReply, StatusBreakdown, Streak, SummaryWithComparison, TaskCompletion, TodayByTask,
    TodayTaskRow, TopProjectWeek, WeekComparison, WeekDayHours, WeekSide,
};
pub use pages::{
    Comparison, ComparisonSide, DailyPoint, EstimateProject, EstimateTask, EstimatesReport,
    MissingHoursReport, MissingHoursRow, Overview, OverviewComparison, OverviewSummary,
    ProjectHours, ProjectReport, ProjectRow, ProjectSummary, RecentEntry, SavedView,
    SavedViewInput, ShareLinkView, SummaryBody, SummaryPage, SummaryProject, SummaryReport,
    TaskReport, TaskReportSummary, TaskRow, TimeEntriesReport, TimeEntryRow, UnbilledProject,
    UnbilledReport, UnpaidClient, UnpaidEntry, UnpaidProject, UnpaidReport, UnpaidSummary,
    UserHours, UserReport, UserReportSummary, UserRow, WeekInReview,
};
pub use rules::AgingBucket;
pub use store::{
    Choice, CurrencyTotal, ProfitReport, ProfitRow, ProfitTotals, ReceivablesCurrencyTotal,
    ReceivablesInvoice, ReceivablesReport, ReceivablesRow, ReportOptions, TaskChoice, TimeReport,
    TimeReportRow, UninvoicedEntry, UninvoicedProject, UninvoicedReport,
};

twb_core::export_types!(
    "reports",
    AgingBucket,
    Choice,
    TaskChoice,
    ReportOptions,
    TimeReportRow,
    CurrencyTotal,
    TimeReport,
    UninvoicedEntry,
    UninvoicedProject,
    UninvoicedReport,
    ReceivablesRow,
    ReceivablesCurrencyTotal,
    ReceivablesInvoice,
    ReceivablesReport,
    ProfitRow,
    ProfitTotals,
    ProfitReport,
    RecentEntry,
    OverviewSummary,
    OverviewComparison,
    Overview,
    ProjectHours,
    WeekInReview,
    ComparisonSide,
    Comparison,
    SummaryProject,
    SummaryBody,
    SummaryReport,
    DailyPoint,
    SummaryPage,
    UserHours,
    ProjectRow,
    ProjectSummary,
    ProjectReport,
    UserRow,
    UserReportSummary,
    UserReport,
    TaskRow,
    TaskReportSummary,
    TaskReport,
    TimeEntryRow,
    TimeEntriesReport,
    UnpaidEntry,
    UnpaidProject,
    UnpaidClient,
    UnpaidSummary,
    UnpaidReport,
    EstimateProject,
    EstimateTask,
    EstimatesReport,
    MissingHoursRow,
    MissingHoursReport,
    UnbilledProject,
    UnbilledReport,
    SavedView,
    SavedViewInput,
    ShareLinkView,
    ChartDataset,
    ChartData,
    EfficiencyDataset,
    EfficiencyData,
    TodayTaskRow,
    TodayByTask,
    SummaryWithComparison,
    StatusBreakdown,
    TaskCompletion,
    RevenueMetrics,
    Insight,
    InsightsReply,
    ProfitabilityReply,
    ActiveTimer,
    TopProjectWeek,
    ProductivitySummary,
    DailyBreakdown,
    DayProjectMap,
    ProjectColor,
    Streak,
    FocusStats,
    ProjectBreakdown,
    HeatCell,
    ProductivityStats,
    StatsReply,
    WeekDayHours,
    WeekSide,
    WeekComparison,
);

#[cfg(test)]
mod tests {
    #[test]
    fn the_area_has_its_name() {
        assert_eq!(super::area().name, "reports");
    }
}
