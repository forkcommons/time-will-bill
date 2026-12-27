// The pretend program for this area: used by `npm run dev`, the walk and tests.
import { ok, problem, type MockRoute } from "../../../mock/handle.ts";

const today = "2026-03-04";
const start = "2026-02-02";
const day = (offset: number) => new Date(Date.parse(`${today}T00:00:00Z`) + offset * 86400000).toISOString().slice(0, 10);

type MockView = { id: number; name: string; owner_id: number; scope: string; report: string; filters: Record<string, string>; created_at: string; updated_at: string };

const options = {
  clients: [{ id: 1, name: "Acme" }, { id: 2, name: "Beta" }],
  projects: [{ id: 1, name: "Website" }, { id: 2, name: "Report" }],
  users: [{ id: 1, name: "Sam Example" }, { id: 2, name: "Alex Example" }],
  tasks: [{ id: 1, name: "Design", project_id: 1 }],
  currencies: ["EUR", "USD"],
  default_currency: "EUR",
  today,
  default_start: start,
  default_end: today,
  can_view_all: true,
  is_admin: true,
  can_see_prices: true,
  can_see_costs: true,
};

const chart = (labels: string[], label: string, data: number[]) => ({
  labels,
  datasets: [{ label, data }],
});

const timeReport = {
  group_by: "project",
  start_date: start,
  end_date: today,
  rows: [
    { key: 1, name: "Website", currency: "EUR", total_hours: 4.5, billable_hours: 3.5, non_billable_hours: 1, billable_amount: 380, entry_count: 3 },
    { key: 2, name: "Report", currency: "USD", total_hours: 1, billable_hours: 1, non_billable_hours: 0, billable_amount: 50, entry_count: 1 },
  ],
  totals: [
    { currency: "EUR", total_hours: 4.5, billable_hours: 3.5, billable_amount: 380 },
    { currency: "USD", total_hours: 1, billable_hours: 1, billable_amount: 50 },
  ],
  total_hours: 5.5,
  billable_hours: 4.5,
  non_billable_hours: 1,
  entry_count: 4,
};

const uninvoiced = {
  start_date: start,
  end_date: today,
  projects: [
    { project_id: 1, project_name: "Website", client_id: 1, client_name: "Acme", entry_count: 2, hours: 3.5, hourly_rate: 108.57, amount: 380, entry_ids: [1, 2] },
    { project_id: 2, project_name: "Report", client_id: 2, client_name: "Beta", entry_count: 1, hours: 1, hourly_rate: 50, amount: 50, entry_ids: [3] },
  ],
  entries: [
    { id: 1, work_date: "2026-03-02", start_time: "2026-03-02T09:00:00Z", end_time: "2026-03-02T11:00:00Z", user_id: 1, user_name: "Sam Example", project_id: 1, project_name: "Website", task_id: 1, task_name: "Design", client_id: 1, client_name: "Acme", notes: "First pass", hours: 2, hourly_rate: 100, amount: 200, pending_approval: false },
    { id: 2, work_date: "2026-03-03", start_time: "2026-03-03T09:00:00Z", end_time: "2026-03-03T10:30:00Z", user_id: 2, user_name: "Alex Example", project_id: 1, project_name: "Website", task_id: 1, task_name: "Design", client_id: 1, client_name: "Acme", notes: null, hours: 1.5, hourly_rate: 120, amount: 180, pending_approval: true },
  ],
  total_hours: 4.5,
  total_amount: 430,
  currency: "EUR",
  pending_approval_entry_ids: [2],
  warning: "1 unbilled time entry has pending approval and should be confirmed before invoicing.",
};

const receivables = {
  as_of: today,
  rows: [
    { client_id: 1, client_name: "Acme", currency: "EUR", not_due_amount: 0, days_1_30_amount: 200, days_31_60_amount: 0, days_61_90_amount: 0, over_90_amount: 60.5, total_open_amount: 260.5, invoice_count: 2 },
    { client_id: 2, client_name: "Beta", currency: "USD", not_due_amount: 75, days_1_30_amount: 0, days_31_60_amount: 0, days_61_90_amount: 0, over_90_amount: 0, total_open_amount: 75, invoice_count: 1 },
  ],
  totals: [
    { currency: "EUR", not_due_amount: 0, days_1_30_amount: 200, days_31_60_amount: 0, days_61_90_amount: 0, over_90_amount: 60.5, total_open_amount: 260.5, invoice_count: 2 },
    { currency: "USD", not_due_amount: 75, days_1_30_amount: 0, days_31_60_amount: 0, days_61_90_amount: 0, over_90_amount: 0, total_open_amount: 75, invoice_count: 1 },
  ],
  invoices: [
    { id: 1, invoice_number: "INV-1", client_id: 1, client_name: "Acme", issue_date: "2026-01-01", due_date: "2026-02-25", currency: "EUR", total_amount: 200, paid_amount: 0, credited_amount: 0, open_amount: 200, age_days: 7, bucket: "days1_to30" },
    { id: 2, invoice_number: "INV-2", client_id: 1, client_name: "Acme", issue_date: "2026-01-01", due_date: "2025-11-20", currency: "EUR", total_amount: 100.5, paid_amount: 40, credited_amount: 0, open_amount: 60.5, age_days: 104, bucket: "over90" },
  ],
  total_open_amount: null,
  currencies: ["EUR", "USD"],
};

const profit = {
  rows: [
    { project_id: 3, project_name: "Profit Work", revenue: 150, revenue_currency: "EUR", revenue_mixed_currencies: false, work_value: 200, labor_cost: 120, expenses: 60, expenses_currency: "EUR", expenses_mixed_currencies: false, project_costs: 25, project_costs_currency: "EUR", project_costs_mixed_currencies: false, total_cost: 205, margin: -5, margin_currency: "EUR", margin_percent: -2.5, mixed_currencies: false, unknown_cost_hours: 0 },
  ],
  totals: { work_value: 200, revenue: 150, labor_cost: 120, expenses: 60, project_costs: 25, total_cost: 205, margin: -5, margin_percent: -2.5, unknown_cost_hours: 0, work_value_currency: "EUR", revenue_currency: "EUR", labor_cost_currency: "EUR", expenses_currency: "EUR", project_costs_currency: "EUR", margin_currency: "EUR" },
  unknown_cost_hours: 0,
  mixed_currency: false,
  currencies: ["EUR"],
  default_currency: "EUR",
  start_date: start,
  end_date: today,
};

const projectReport = {
  start_date: start,
  end_date: today,
  projects_data: [
    { id: 1, name: "Website", client: "Acme", description: "Site", billable: true, hourly_rate: 100, total_hours: 4.5, billable_hours: 3.5, billable_amount: 380, total_costs: 25, billable_costs: 0, fees: 0, total_value: 380, user_totals: [{ username: "Sam Example", hours: 3 }] },
  ],
  summary: { total_hours: 4.5, billable_hours: 3.5, total_billable_amount: 380, total_costs: 25, total_billable_costs: 0, fees: 0, total_project_value: 380, projects_count: 1 },
};

const userReport = {
  start_date: start,
  end_date: today,
  rows: [
    { user_id: 1, username: "Sam Example", hours: 7, billable_hours: 5, regular_hours: 7, overtime_hours: 0, undertime_hours: 0, days_under: 0, days_with_overtime: 0, entries_count: 5 },
  ],
  summary: { total_hours: 7, billable_hours: 5, users_count: 1, projects_count: 2 },
};

const taskReport = {
  start_date: start,
  end_date: today,
  rows: [
    { task_id: 1, task_name: "Design", project_id: 1, project_name: "Website", status: "done", completed_at: "2026-03-03T10:00:00Z", hours: 3.5, entries_count: 2 },
  ],
  summary: { tasks_count: 1, total_hours: 3.5 },
};

const timeEntry = {
  id: 1,
  work_date: "2026-03-02",
  start_time: "2026-03-02T09:00:00Z",
  end_time: "2026-03-02T11:00:00Z",
  user_id: 1,
  user_name: "Sam Example",
  project_id: 1,
  project_name: "Website",
  client_id: 1,
  client_name: "Acme",
  task_id: 1,
  task_name: "Design",
  notes: "First pass",
  tags: "design",
  source: "manual",
  billable: true,
  paid: false,
  billed: false,
  duration_seconds: 7200,
  hours: 2,
  created_at: "2026-03-02T09:00:00Z",
  updated_at: "2026-03-02T09:00:00Z",
};

const timeEntries = {
  start_date: start,
  end_date: today,
  items: [timeEntry],
  total: 1,
  page: 1,
  per_page: 25,
  entries_count: 1,
  total_hours: 2,
};

const unpaidReport = {
  start_date: start,
  end_date: today,
  client_data: [
    {
      client_id: 1,
      client_name: "Acme",
      total_hours: 3.5,
      billable_hours: 3.5,
      estimated_amount: 380,
      projects: [{ project_id: 1, project_name: "Website", hours: 3.5, amount: 380, show_rate: false, hourly_rate: 100 }],
      entries: [
        { id: 1, user_name: "Sam Example", project_name: "Website", task_name: "Design", work_date: "2026-03-02", start_time: "2026-03-02T09:00:00Z", end_time: "2026-03-02T11:00:00Z", hours: 2, notes: "First pass" },
      ],
    },
  ],
  summary: { total_unpaid_hours: 3.5, total_estimated_amount: 380, clients_count: 1 },
};

const summaryPage = {
  today_hours: 4,
  week_hours: 8.5,
  month_hours: 8.5,
  top_projects: [
    { project_id: 1, project_name: "Website", hours: 4.5, entries: 3 },
    { project_id: 2, project_name: "Report", hours: 1, entries: 1 },
  ],
  daily_trends: Array.from({ length: 14 }, (_, i) => ({ date: day(-13 + i), hours: i === 13 ? 4 : 0 })),
};

const weekInReview = {
  week_start: "2026-03-02",
  week_end: "2026-03-08",
  total_hours: 8.5,
  billable_hours: 6.5,
  non_billable_hours: 2,
  entry_count: 6,
  top_projects: [{ name: "Website", hours: 4.5, billable_hours: 3.5 }],
};

const estimates = {
  projects: [{ project_id: 1, project_name: "Website", estimated_hours: 4, actual_hours: 3.5, variance_hours: -0.5, task_count: 1 }],
  tasks: [{ task_id: 1, task_name: "Design", project_id: 1, estimated_hours: 4, actual_hours: 3.5, variance_hours: -0.5 }],
};

const overview = {
  summary: { total_hours: 8.5, billable_hours: 6.5, active_projects: 2, total_users: 2, total_payments: 150, payment_count: 1, payment_fees: 0 },
  recent_entries: [
    { id: 1, project_name: "Website", client_name: "Acme", user_name: "Sam Example", work_date: "2026-03-02", start_time: "2026-03-02T09:00:00Z", duration_seconds: 7200 },
  ],
  comparison: { this_month_hours: 8.5, last_month_hours: 0, change: 0 },
};

const comparison = { current: { hours: 8.5 }, previous: { hours: 0 }, change: 0 };

const productivity = {
  ok: true,
  period: 30,
  summary: { today_hours: 4, week_hours: 7, workday_today_hours: 0, workday_week_hours: 0, week_goal_hours: 40, week_goal_percent: 18, active_timer: null, billable_percent_week: 71, top_project_week: { name: "Website", hours: 3 } },
  daily_breakdown: Array.from({ length: 14 }, (_, i) => ({ date: day(-13 + i), hours: 0, billable_hours: 0, entry_count: 0, goal_hours: 8 })),
  daily_project_breakdown: { dates: [today], projects: [{ id: 1, name: "Website", color: "#4F46E5" }], hours_by_day_project: {} },
  streak: { current_streak: 3, longest_streak: 3, tracked_days_this_month: 3, total_days_this_month: 4 },
  focus: { avg_session_length_minutes: 60, longest_session_hours: 2, entries_per_day: 2, most_productive_hour: 9, most_productive_day: "Monday", hour_distribution: Array.from({ length: 24 }, () => 0) },
  projects: [{ project_id: 1, name: "Website", hours: 3, billable_hours: 2, entry_count: 2, color: "#4F46E5" }],
  heatmap: Array.from({ length: 84 }, () => ({ date: today, hours: 0, level: 0 })),
  insights: ["You've tracked time 3 days in a row — keep it up!"],
};

export function mock(): MockRoute[] {
  let views: MockView[] = [
    { id: 1, name: "March by person", owner_id: 1, scope: "private", report: "time", filters: { group_by: "person", start_date: start, end_date: today }, created_at: "2026-03-04T09:00:00Z", updated_at: "2026-03-04T09:00:00Z" },
  ];
  let nextId = 2;
  return [
    ["GET", "/api/v1/reports/options", () => ok(options)],
    ["GET", "/api/v1/reports/overview", () => ok(overview)],
    ["GET", "/api/v1/reports/comparison", ({ query }) => ok({ ...comparison, change: query.get("period") === "year" ? 12.5 : comparison.change })],
    ["GET", "/api/v1/reports/time", () => ok(timeReport)],
    ["GET", "/api/v1/reports/uninvoiced", () => ok(uninvoiced)],
    ["GET", "/api/v1/reports/receivables", () => ok(receivables)],
    ["GET", "/api/v1/reports/profit", () => ok(profit)],
    ["GET", "/api/v1/reports/project", () => ok(projectReport)],
    ["GET", "/api/v1/reports/user", () => ok(userReport)],
    ["GET", "/api/v1/reports/task", () => ok(taskReport)],
    ["GET", "/api/v1/reports/time-entries", ({ query }) => {
      const page = Number(query.get("page")) || 1;
      const perPage = Number(query.get("per_page")) || 25;
      return ok({ ...timeEntries, items: page === 1 ? timeEntries.items : [], total: page === 1 ? 1 : 0, page, per_page: perPage });
    }],
    ["GET", "/api/v1/reports/unpaid-hours", () => ok(unpaidReport)],
    ["GET", "/api/v1/reports/summary-page", () => ok(summaryPage)],
    ["GET", "/api/v1/reports/week-in-review", () => ok(weekInReview)],
    ["GET", "/api/v1/reports/estimates-vs-actuals", () => ok(estimates)],
    ["GET", "/api/v1/reports/views", ({ query }) => {
      const report = query.get("report");
      return ok({ views: views.filter((v) => !report || v.report === report) });
    }],
    ["POST", "/api/v1/reports/views", ({ body }) => {
      const input = (body ?? {}) as { id?: number; name: string; report: string; scope?: string; filters?: Record<string, string> };
      if (!input.name || !input.name.trim()) return problem(400, "Report name is required");
      const old = input.id ? views.find((v) => v.id === input.id) : undefined;
      const now = "2026-03-04T10:00:00Z";
      if (old) {
        old.name = input.name;
        old.filters = input.filters ?? {};
        old.updated_at = now;
        return ok({ view: old }, 201);
      }
      const view: MockView = { id: nextId++, name: input.name, owner_id: 1, scope: input.scope ?? "private", report: input.report, filters: input.filters ?? {}, created_at: now, updated_at: now };
      views = [view, ...views];
      return ok({ view }, 201);
    }],
    ["DELETE", "/api/v1/reports/views/:id", ({ params }) => {
      const id = Number(params.id);
      if (!views.some((v) => v.id === id)) return problem(404, "Report view not found");
      views = views.filter((v) => v.id !== id);
      return ok({ success: true });
    }],
    ["POST", "/api/v1/reports/saved/:view_id/share", ({ params }) => {
      const view = views.find((v) => v.id === Number(params.view_id));
      if (!view) return problem(404, "Report view not found");
      return ok({ message: "Share link created successfully", link: { token: "demo-token", saved_view_id: view.id, report_name: view.name, created_by_id: 1, expires_at: "2026-03-11T10:00:00Z", requires_password: false, view_count: 0, last_accessed_at: null, is_active: true, created_at: "2026-03-04T10:00:00Z", url: "/reports/shared/demo-token" }, url: "/reports/shared/demo-token" }, 201);
    }],
    ["GET", "/api/v1/analytics/hours-by-day", () => ok(chart(["2026-03-02", "2026-03-03", "2026-03-04"], "Hours Worked", [2, 2.5, 4]))],
    ["GET", "/api/v1/analytics/hours-by-hour", () => ok(chart(Array.from({ length: 24 }, (_, h) => `${String(h).padStart(2, "0")}:00`), "Hours Worked", Array.from({ length: 24 }, (_, h) => (h === 9 ? 8.5 : 0))))],
    ["GET", "/api/v1/analytics/hours-by-project", () => ok(chart(["Website", "Report"], "Hours", [4.5, 1]))],
    ["GET", "/api/v1/analytics/hours-by-user", () => ok(chart(["sam", "alex"], "Hours", [7, 1.5]))],
    ["GET", "/api/v1/analytics/billable-vs-nonbillable", () => ok(chart(["Billable", "Non-Billable"], "Hours", [6.5, 2]))],
    ["GET", "/api/v1/analytics/weekly-trends", () => ok(chart(["Mar 02"], "Weekly Hours", [8.5]))],
    ["GET", "/api/v1/analytics/project-efficiency", () => ok({ labels: ["Website"], datasets: [{ label: "Hours", data: [4.5] }, { label: "Revenue", data: [380] }] })],
    ["GET", "/api/v1/analytics/summary-with-comparison", () => ok({ total_hours: 8.5, total_hours_change: 0, billable_hours: 6.5, billable_hours_change: 0, total_entries: 6, entries_change: 0, active_projects: 2, avg_daily_hours: 0.3, billable_percentage: 76.5, total_payments: 150, payment_count: 1 })],
    ["GET", "/api/v1/analytics/task-completion", () => ok({ completed_count: 1, status_breakdown: { todo: 0, in_progress: 0, review: 0, done: 1, cancelled: 0 }, project_labels: ["Website"], project_completion_rates: [100] })],
    ["GET", "/api/v1/analytics/revenue-metrics", () => ok({ total_revenue: 630, billable_hours: 6.5, avg_hourly_rate: 96.92, currency: "EUR", project_labels: ["Website", "Report"], project_revenue: [380, 50] })],
    ["GET", "/api/v1/analytics/insights", () => ok({ insights: [{ type: "info", icon: "fas fa-chart-line", title: "Low Activity", message: "Average of 0.3h per day. Consider tracking more consistently." }] })],
    ["GET", "/api/v1/analytics/today-by-task", () => ok({ date: today, rows: [{ task_id: 1, task_name: "Design", project_id: 1, project_name: "Website", total_seconds: 5400, total_hours: 1.5, label: "Website • Design" }] })],
    ["GET", "/api/v1/productivity/stats", () => ok(productivity)],
  ];
}
