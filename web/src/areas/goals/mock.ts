// The pretend program for this area: used by `npm run dev`, the walk and tests.
import { ok, problem, paged, type MockRoute } from "../../../mock/handle.ts";
import type { Goal, GoalEntry, GoalStatus } from "./types/index.ts";

const day = (offset: number) => new Date(Date.now() + offset * 86400000).toISOString().slice(0, 10);
const monday = () => -((new Date().getUTCDay() + 6) % 7);

export function mock(): MockRoute[] {
  const make = (id: number, weeksAgo: number, target: number, actual: number, status: GoalStatus, weekdays = false): Goal => {
    const start = monday() - 7 * weeksAgo;
    const left = Math.max(0, start + (weekdays ? 4 : 6) + 1);
    const remaining = Math.max(0, target - actual);
    return {
      id, user_id: 1, target_hours: target, actual_hours: actual, week_start_date: day(start), week_end_date: day(start + (weekdays ? 4 : 6)),
      exclude_weekends: weekdays, status, week_label: day(start), is_completed: actual >= target, is_overdue: weeksAgo > 0 && actual < target,
      created_at: `${day(start)}T08:00:00Z`, updated_at: `${day(start)}T08:00:00Z`, notes: id === 1 ? "Finish the discovery review.\nKeep Friday free." : null,
      progress_percentage: Math.min(100, Math.round((actual / target) * 1000) / 10), remaining_hours: remaining,
      days_remaining: weeksAgo ? 0 : left, average_hours_per_day: !weeksAgo && left ? Math.round((remaining / left) * 100) / 100 : 0,
    };
  };
  let goals = [make(1, 0, 40, 18.5, "active", true), make(2, 1, 38, 39.25, "completed"), make(3, 2, 40, 31, "failed"), make(4, 3, 20, 22, "completed")];
  const entries: GoalEntry[] = [
    { id: 1, work_date: day(monday()), start_time: `${day(monday())}T09:00:00Z`, duration_seconds: 9000, project_name: "Harbour lease", client_name: "Example Client", task_name: "Review", notes: "First pass through the annexes and the schedule of works" },
    { id: 2, work_date: day(monday()), start_time: `${day(monday())}T13:00:00Z`, duration_seconds: 5400, project_name: null, client_name: "Example Client", task_name: null, notes: null },
  ];
  const find = (id: string | undefined) => goals.find((g) => g.id === Number(id));
  const missing = () => problem(404, "Weekly goal not found");
  const stats = () => {
    const count = (s: GoalStatus) => goals.filter((g) => g.status === s).length;
    const done = count("completed") + count("failed");
    return { total_goals: goals.length, completed: count("completed"), failed: count("failed"), active: count("active"), cancelled: count("cancelled"), completion_rate: done ? Math.round((count("completed") / done) * 1000) / 10 : 0, average_target_hours: 34.5, average_actual_hours: 27.69, current_streak: 0 };
  };
  return [
    ["GET", "/api/v1/weekly-goals", ({ query }) => {
      const status = query.get("status");
      return ok(paged(goals.filter((g) => !status || g.status === status), query));
    }],
    ["GET", "/api/v1/weekly-goals/stats", () => ok(stats())],
    ["GET", "/api/v1/weekly-goals/current", () => ok({ weekly_goal: goals.find((g) => g.week_start_date === day(monday()) && g.status !== "cancelled") ?? null })],
    ["GET", "/api/v1/weekly-goals/:id", ({ params }) => {
      const goal = find(params.id);
      if (!goal) return missing();
      const days = goal.exclude_weekends ? 5 : 7;
      const start = Date.parse(goal.week_start_date);
      const daily = Array.from({ length: days }, (_, i) => ({ date: new Date(start + i * 86400000).toISOString().slice(0, 10), hours: goal.id === 1 ? [4, 6.5, 8, 0, 0, 0, 0][i]! : Math.round((goal.actual_hours / days) * 100) / 100 }));
      return ok({ weekly_goal: goal, daily, time_entries: goal.id === 1 ? entries : [] });
    }],
    ["POST", "/api/v1/weekly-goals", ({ body }) => {
      const input = body as { target_hours: string; week_start_date: string | null; exclude_weekends: boolean; notes: string | null };
      const start = input.week_start_date ?? day(monday());
      const existing = goals.find((g) => g.week_start_date === start && g.status !== "cancelled");
      if (existing) return problem(409, "A goal already exists for this week. Please edit the existing goal instead.", { code: "goal_exists", goal_id: existing.id });
      const goal = { ...make(Math.max(0, ...goals.map((g) => g.id)) + 1, 0, Number(input.target_hours), 0, "active", input.exclude_weekends), week_start_date: start, week_end_date: new Date(Date.parse(start) + (input.exclude_weekends ? 4 : 6) * 86400000).toISOString().slice(0, 10), notes: input.notes };
      goals = [goal, ...goals];
      return ok({ weekly_goal: goal }, 201);
    }],
    ["PUT", "/api/v1/weekly-goals/:id", ({ params, body }) => {
      const goal = find(params.id);
      if (!goal) return missing();
      Object.assign(goal, body, { target_hours: Number((body as { target_hours: string }).target_hours) });
      return ok({ weekly_goal: goal });
    }],
    ["DELETE", "/api/v1/weekly-goals/:id", ({ params }) => {
      if (!find(params.id)) return missing();
      goals = goals.filter((g) => g.id !== Number(params.id));
      return ok({ ok: true });
    }],
  ];
}
