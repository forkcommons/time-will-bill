// The pretend program for this area: used by `npm run dev`, the walk and tests.
import { ok, type MockRoute } from "../../../mock/handle.ts";

const DEFAULT_GRID = [
  { id: "workday", x: 0, y: 0, w: 12, h: 2 },
  { id: "today_progress", x: 0, y: 2, w: 8, h: 3 },
  { id: "quick_start", x: 8, y: 2, w: 4, h: 3 },
  { id: "recent_entries", x: 0, y: 5, w: 12, h: 5 },
  { id: "insights", x: 0, y: 10, w: 12, h: 6 },
  { id: "quick_log", x: 0, y: 16, w: 8, h: 5 },
  { id: "weekly_goal", x: 8, y: 16, w: 4, h: 4 },
  { id: "tasks_due_today", x: 8, y: 20, w: 4, h: 4 },
  { id: "upcoming_deadlines", x: 8, y: 24, w: 4, h: 4 },
  { id: "time_by_project", x: 0, y: 28, w: 8, h: 5 },
  { id: "top_projects", x: 0, y: 33, w: 8, h: 5 },
  { id: "recent_activity", x: 0, y: 38, w: 8, h: 5 },
  { id: "support", x: 8, y: 38, w: 4, h: 4 },
];

const DEFAULT_ORDER = [
  "workday",
  "today_progress",
  "quick_start",
  "recent_entries",
  "insights",
  "quick_log",
  "weekly_goal",
  "tasks_due_today",
  "upcoming_deadlines",
  "time_by_project",
  "top_projects",
  "recent_activity",
  "support",
];

const overview = {
  stats: {
    success: true,
    today_hours: 4,
    week_hours: 7,
    month_hours: 22,
    standard_hours_per_day: 8,
    today_regular_hours: 4,
    today_overtime_hours: 0,
    week_regular_hours: 7,
    week_overtime_hours: 0,
    overtime_ytd_hours: 2,
  },
  standard_hours_per_day: 8,
  workday_hours: { today: 4, week: 7, month: 22 },
  week_utilization: { billable_hours: 5, total_hours: 7, rate: 71.4 },
  month_utilization: { billable_hours: 15, total_hours: 22, rate: 68.2 },
  recent_entries: [
    {
      id: 1,
      user_id: 1,
      project_id: 1,
      project_name: "Website",
      client_id: 1,
      client_name: "Acme",
      task_id: 1,
      task_name: "Design",
      work_date: "2026-03-04",
      start_time: "2026-03-04T09:00:00Z",
      end_time: "2026-03-04T11:00:00Z",
      duration_seconds: 7200,
      notes: "First pass through the pages",
    },
    {
      id: 2,
      user_id: 1,
      project_id: 2,
      project_name: "Report",
      client_id: 2,
      client_name: "Beta",
      task_id: null,
      task_name: null,
      work_date: "2026-03-03",
      start_time: "2026-03-03T13:00:00Z",
      end_time: "2026-03-03T14:30:00Z",
      duration_seconds: 5400,
      notes: null,
    },
  ],
  last_timer_context: {
    project_id: 1,
    task_id: 1,
    client_id: null,
    notes: "First pass through the pages",
    tags: "daily",
    project_name: "Website",
    client_name: null,
  },
  recent_combos: [
    { project_id: 1, task_id: 1, project_name: "Website", task_name: "Design" },
    { project_id: 2, task_id: null, project_name: "Report", task_name: null },
  ],
  tasks_due_today: [
    { id: 1, name: "Review the lease", project_id: 1, project_name: "Website", due_date: "2026-03-04", status: "todo", priority: "high", is_overdue: false },
    { id: 2, name: "Send the notes", project_id: 1, project_name: "Website", due_date: "2026-03-02", status: "in_progress", priority: "urgent", is_overdue: true },
  ],
  upcoming_deadlines: [
    { kind: "task", name: "Prepare the report", due_date: "2026-03-06", project_name: "Report", project_id: 2, task_id: 3, milestone_id: null },
    { kind: "milestone", name: "Launch", due_date: "2026-03-07", project_name: "Website", project_id: 1, task_id: null, milestone_id: 1 },
  ],
  top_projects: [
    { project_id: 1, project_name: "Website", hours: 4.5, billable_hours: 3.5 },
    { project_id: 2, project_name: "Report", hours: 2, billable_hours: 1.5 },
  ],
  time_by_project: {
    series: [
      { label: "Website", hours: 4.5 },
      { label: "Report", hours: 2 },
    ],
    chart_labels: ["Website", "Report"],
    chart_hours: [4.5, 2],
  },
  focus_today: { sessions: 2, cycles: 3, minutes: 75 },
  overdue_invoices: { count: 1, total_outstanding: 120.5, url: "/invoices?status=overdue" },
};

const valueDashboard = {
  total_hours: 22,
  entries_count: 12,
  active_days: 6,
  avg_session_length: 1.83,
  most_productive_day: "Monday",
  this_week_hours: 7,
  this_month_hours: 22,
  last_7_days: [
    { date: "2026-02-26", hours: 0 },
    { date: "2026-02-27", hours: 2 },
    { date: "2026-02-28", hours: 0 },
    { date: "2026-03-01", hours: 1.5 },
    { date: "2026-03-02", hours: 2 },
    { date: "2026-03-03", hours: 1 },
    { date: "2026-03-04", hours: 4 },
  ],
  estimated_value_tracked: 2200,
  estimated_value_currency: "EUR",
};

const weekComparison = {
  current_week: {
    total_hours: 7,
    by_day: [
      { day: "2026-03-02", hours: 2 },
      { day: "2026-03-03", hours: 1 },
      { day: "2026-03-04", hours: 4 },
    ],
  },
  last_week: {
    total_hours: 5,
    by_day: [
      { day: "2026-02-23", hours: 2 },
      { day: "2026-02-24", hours: 1 },
      { day: "2026-02-25", hours: 2 },
    ],
  },
  change_percent: 40,
};

export function mock(): MockRoute[] {
  const defaultPrefs = () => ({
    widget_ids: [...DEFAULT_ORDER],
    widget_order: [...DEFAULT_ORDER],
    grid: DEFAULT_GRID.map((cell) => ({ ...cell })),
  });
  let prefs = defaultPrefs();
  return [
    ["GET", "/api/v1/dashboard/overview", () => ok(overview)],
    ["GET", "/api/v1/dashboard/stats", () => ok(overview.stats)],
    ["GET", "/api/dashboard/stats", () => ok(overview.stats)],
    ["GET", "/api/v1/dashboard/sparklines", () => ok({ success: true, today: [0, 2, 0, 1.5, 2, 1, 4], week: [0, 2, 0, 1.5, 2, 1, 4], month: [0, 2, 0, 1.5, 2, 1, 4] })],
    ["GET", "/api/dashboard/sparklines", () => ok({ success: true, today: [0, 2, 0, 1.5, 2, 1, 4], week: [0, 2, 0, 1.5, 2, 1, 4], month: [0, 2, 0, 1.5, 2, 1, 4] })],
    ["GET", "/api/v1/stats/value-dashboard", () => ok(valueDashboard)],
    ["GET", "/api/stats/value-dashboard", () => ok(valueDashboard)],
    ["GET", "/api/v1/reports/week-comparison", () => ok(weekComparison)],
    ["GET", "/api/v1/dashboard/top-projects", ({ query }) => {
      const limit = Number(query.get("limit")) || 5;
      return ok(overview.top_projects.slice(0, limit));
    }],
    ["GET", "/api/v1/dashboard/time-by-project", () => ok(overview.time_by_project)],
    ["GET", "/api/v1/dashboard/focus-today", () => ok(overview.focus_today)],
    ["GET", "/api/v1/dashboard/tasks-due", () => ok(overview.tasks_due_today)],
    ["GET", "/api/v1/dashboard/upcoming-deadlines", () => ok(overview.upcoming_deadlines)],
    ["GET", "/api/v1/dashboard/quick-start", () => ok({ last_timer_context: overview.last_timer_context, recent_combos: overview.recent_combos })],
    ["GET", "/api/v1/dashboard/overdue-invoices", () => ok(overview.overdue_invoices)],
    ["GET", "/api/v1/dashboard/preferences", () => ok(prefs)],
    ["GET", "/dashboard/preferences", () => ok(prefs)],
    ["POST", "/api/v1/dashboard/preferences", ({ body }) => {
      const input = (body ?? {}) as { reset?: boolean; grid?: { id: string; x: number; y: number; w: number; h: number }[]; widget_ids?: string[]; widget_order?: string[] };
      if (input.reset) {
        prefs = defaultPrefs();
        return ok(prefs);
      }
      if (input.grid) {
        const grid = input.grid.filter((item) => DEFAULT_ORDER.includes(item.id) || item.id === "ai.helper" || item.id === "activity_feed");
        const ids = grid.map((item) => item.id);
        prefs = { widget_ids: ids, widget_order: ids, grid };
        return ok(prefs);
      }
      const ids = input.widget_ids ?? [];
      const order = (input.widget_order ?? []).filter((id) => ids.includes(id));
      for (const id of ids) if (!order.includes(id)) order.push(id);
      prefs = { widget_ids: ids, widget_order: order, grid: order.map((id, index) => ({ id, x: 0, y: index * 3, w: 12, h: 3 })) };
      return ok(prefs);
    }],
    ["POST", "/dashboard/preferences", () => ok(prefs)],
  ];
}
