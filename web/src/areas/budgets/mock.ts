// The pretend program for the budgets area: `npm run dev`, the walk and tests.
import { ok, paged, problem, type MockRoute } from "../../../mock/handle.ts";
import type {
  BudgetAlert,
  BudgetStatus,
  BudgetSummary,
  PersonBudget,
  ProjectBudgetView,
  TaskBudget,
} from "./types/index.ts";

const now = "2026-03-04T10:00:00Z";

const first: BudgetStatus = {
  budget_amount: 5000,
  consumed_amount: 4200,
  remaining_amount: 800,
  consumed_percentage: 84,
  status: "critical",
  threshold_percent: 80,
  project_name: "Website rebuild",
  project_id: 1,
  budget_hours: 40,
  consumed_hours: 12.5,
  remaining_hours: 27.5,
  hours_percentage: 31.3,
  hours_status: "healthy",
  resets_monthly: true,
};

const second: BudgetStatus = {
  budget_amount: 3500,
  consumed_amount: 700,
  remaining_amount: 2800,
  consumed_percentage: 20,
  status: "healthy",
  threshold_percent: 80,
  project_name: "Mobile app",
  project_id: 2,
  budget_hours: null,
  consumed_hours: null,
  remaining_hours: null,
  hours_percentage: null,
  hours_status: null,
  resets_monthly: false,
};

function numberFrom(value: unknown, fallback: number | null): number | null {
  if (value === null || value === undefined || value === "") return null;
  const number = typeof value === "number" ? value : Number(value);
  return Number.isFinite(number) ? number : fallback;
}

export function mock(): MockRoute[] {
  const alerts: BudgetAlert[] = [
    {
      id: 1,
      project_id: 1,
      project_name: "Website rebuild",
      alert_type: "warning_80",
      alert_level: "warning",
      budget_consumed_percent: 84,
      budget_amount: 5000,
      consumed_amount: 4200,
      message: "Warning: Project has consumed 84.0% of budget ($4200.00 of $5000.00)",
      is_acknowledged: false,
      acknowledged_by: null,
      acknowledged_at: null,
      created_at: "2026-03-03T09:00:00Z",
    },
    {
      id: 2,
      project_id: 2,
      project_name: "Mobile app",
      alert_type: "over_budget",
      alert_level: "critical",
      budget_consumed_percent: 110,
      budget_amount: 1000,
      consumed_amount: 1100,
      message: "Critical: Project is over budget by $100.00 (110.0% consumed)",
      is_acknowledged: false,
      acknowledged_by: null,
      acknowledged_at: null,
      created_at: "2026-03-02T09:00:00Z",
    },
  ];

  const people: PersonBudget[] = [
    {
      id: 1,
      project_id: 1,
      user_id: 1,
      username: "sam",
      name: "Sam Example",
      budget_hours: 10,
      budget_amount: 800,
      consumed_hours: 8,
      consumed_amount: 640,
      hours_percentage: 80,
      amount_percentage: 80,
      status: "critical",
    },
  ];

  const tasks: TaskBudget[] = [
    {
      id: 1,
      project_id: 1,
      task_id: 1,
      task_name: "Design",
      budget_hours: 8,
      budget_amount: 640,
      consumed_hours: 8,
      consumed_amount: 640,
      hours_percentage: 100,
      amount_percentage: 100,
      threshold_percent: 80,
      status: "over_budget",
    },
  ];

  const view: ProjectBudgetView = {
    project_id: 1,
    project_name: "Website rebuild",
    project_status: "active",
    status: first,
    burn_rate: {
      daily_burn_rate: 140,
      weekly_burn_rate: 980,
      monthly_burn_rate: 4200,
      period_total: 4200,
      period_days: 30,
      start_date: "2026-02-02",
      end_date: "2026-03-04",
    },
    completion_estimate: {
      estimated_completion_date: "2026-03-10",
      days_remaining: 6,
      budget_amount: 5000,
      consumed_amount: 4200,
      remaining_budget: 800,
      daily_burn_rate: 140,
      confidence: "medium",
      message: "Based on 30 days of activity",
    },
    resource_allocation: {
      users: [
        {
          user_id: 1,
          username: "Sam Example",
          hours: 8,
          cost: 640,
          cost_percentage: 64,
          hours_percentage: 64,
          entry_count: 2,
          average_hours_per_entry: 4,
        },
        {
          user_id: 2,
          username: "Ann Example",
          hours: 4.5,
          cost: 360,
          cost_percentage: 36,
          hours_percentage: 36,
          entry_count: 2,
          average_hours_per_entry: 2.25,
        },
      ],
      total_hours: 12.5,
      total_cost: 1000,
      period_days: 30,
      start_date: "2026-02-02",
      end_date: "2026-03-04",
      hourly_rate: 80,
    },
    cost_trends: {
      periods: [
        { period: "2026-W09", cost: 450 },
        { period: "2026-W10", cost: 620 },
        { period: "2026-W11", cost: 510 },
      ],
      trend_direction: "stable",
      average_cost_per_period: 526.67,
      trend_percentage: 13.3,
      granularity: "week",
      period_count: 3,
      start_date: "2025-12-04",
      end_date: "2026-03-04",
    },
    alerts: alerts.filter((a) => a.project_id === 1 && !a.is_acknowledged),
    resets_monthly: true,
    people,
    tasks,
    choices: {
      users: [
        { id: 1, username: "sam", name: "Sam Example" },
        { id: 2, username: "ann", name: "Ann Example" },
      ],
      tasks: [
        { id: 1, name: "Design" },
        { id: 2, name: "Build" },
      ],
    },
  };

  const summary = (): BudgetSummary => {
    const unacknowledged = alerts.filter((a) => !a.is_acknowledged);
    return {
      total_projects: 2,
      healthy: 1,
      warning: 0,
      critical: 1,
      over_budget: 0,
      total_budget: 8500,
      total_consumed: 4900,
      projects: [first, second],
      alert_stats: {
        total_alerts: alerts.length,
        unacknowledged_alerts: unacknowledged.length,
        critical_alerts: unacknowledged.filter((a) => a.alert_level === "critical").length,
      },
    };
  };

  return [
    ["GET", "/api/v1/budgets/summary", () => ok(summary())],
    [
      "GET",
      "/api/v1/budgets/projects/:project_id",
      ({ params }) =>
        params.project_id === "1"
          ? ok({ ...view, alerts: alerts.filter((a) => a.project_id === 1 && !a.is_acknowledged), people, tasks })
          : problem(404, "Project not found"),
    ],
    [
      "GET",
      "/api/budget/alerts",
      ({ query }) => {
        const acknowledged = query.get("acknowledged") === "true";
        const list = alerts.filter((a) => a.is_acknowledged === acknowledged);
        return ok({ alerts: list, count: list.length });
      },
    ],
    [
      "POST",
      "/api/budget/alerts/:id/acknowledge",
      ({ params }) => {
        const alert = alerts.find((a) => a.id === Number(params.id));
        if (!alert) return problem(404, "Budget alert not found");
        if (alert.is_acknowledged) return ok({ message: "Alert already acknowledged" });
        alert.is_acknowledged = true;
        alert.acknowledged_by = 1;
        alert.acknowledged_at = now;
        return ok({ message: "Alert acknowledged successfully", alert });
      },
    ],
    [
      "POST",
      "/api/v1/budgets/projects/:project_id/check-alerts",
      () =>
        ok({
          message: "Checked alerts for project Website rebuild",
          alerts_created: 0,
          alerts: [],
        }),
    ],
    [
      "PUT",
      "/api/v1/budgets/projects/:project_id/people/:user_id",
      ({ params, body }) => {
        const input = (body ?? {}) as Record<string, unknown>;
        const userId = Number(params.user_id);
        const existing = people.find((p) => p.user_id === userId);
        const budgetHours = numberFrom(input.budget_hours, null);
        const budgetAmount = numberFrom(input.budget_amount, null);
        if (budgetHours === null && budgetAmount === null) {
          const index = people.findIndex((p) => p.user_id === userId);
          if (index >= 0) people.splice(index, 1);
          return ok({ person_budget: null });
        }
        const person: PersonBudget = existing ?? {
          id: Math.max(0, ...people.map((p) => p.id)) + 1,
          project_id: 1,
          user_id: userId,
          username: view.choices.users.find((u) => u.id === userId)?.username ?? "person",
          name: view.choices.users.find((u) => u.id === userId)?.name ?? "Person",
          budget_hours: null,
          budget_amount: null,
          consumed_hours: 0,
          consumed_amount: 0,
          hours_percentage: null,
          amount_percentage: null,
          status: "healthy",
        };
        person.budget_hours = budgetHours;
        person.budget_amount = budgetAmount;
        if (!existing) people.push(person);
        return ok({ person_budget: person });
      },
    ],
    [
      "DELETE",
      "/api/v1/budgets/projects/:project_id/people/:user_id",
      ({ params }) => {
        const userId = Number(params.user_id);
        const index = people.findIndex((p) => p.user_id === userId);
        if (index >= 0) people.splice(index, 1);
        return ok({ ok: true });
      },
    ],
    [
      "PUT",
      "/api/v1/budgets/projects/:project_id/tasks/:task_id",
      ({ params, body }) => {
        const input = (body ?? {}) as Record<string, unknown>;
        const taskId = Number(params.task_id);
        const existing = tasks.find((t) => t.task_id === taskId);
        const budgetHours = numberFrom(input.budget_hours, null);
        const budgetAmount = numberFrom(input.budget_amount, null);
        if (budgetHours === null && budgetAmount === null) {
          const index = tasks.findIndex((t) => t.task_id === taskId);
          if (index >= 0) tasks.splice(index, 1);
          return ok({ task_budget: null });
        }
        const task: TaskBudget = existing ?? {
          id: Math.max(0, ...tasks.map((t) => t.id)) + 1,
          project_id: 1,
          task_id: taskId,
          task_name: view.choices.tasks.find((t) => t.id === taskId)?.name ?? "Task",
          budget_hours: null,
          budget_amount: null,
          consumed_hours: 0,
          consumed_amount: 0,
          hours_percentage: null,
          amount_percentage: null,
          threshold_percent: 80,
          status: "healthy",
        };
        task.budget_hours = budgetHours;
        task.budget_amount = budgetAmount;
        task.threshold_percent = numberFrom(input.threshold_percent, 80) ?? 80;
        if (!existing) tasks.push(task);
        return ok({ task_budget: task });
      },
    ],
    [
      "DELETE",
      "/api/v1/budgets/projects/:project_id/tasks/:task_id",
      ({ params }) => {
        const taskId = Number(params.task_id);
        const index = tasks.findIndex((t) => t.task_id === taskId);
        if (index >= 0) tasks.splice(index, 1);
        return ok({ ok: true });
      },
    ],
    [
      "PUT",
      "/api/v1/budgets/projects/:project_id/settings",
      ({ body }) => {
        const input = (body ?? {}) as Record<string, unknown>;
        view.resets_monthly = Boolean(input.resets_monthly);
        first.resets_monthly = view.resets_monthly;
        return ok({ resets_monthly: view.resets_monthly });
      },
    ],
    [
      "GET",
      "/api/v1/budget-alerts",
      ({ query }) => ok(paged(alerts, query)),
    ],
    [
      "GET",
      "/api/v1/budgets/timesheet-warning",
      () => ok({ warnings: [] }),
    ],
  ];
}
