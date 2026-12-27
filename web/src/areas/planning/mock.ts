// The pretend program for this area: used by `npm run dev`, the walk and tests.
import { ok, problem, type MockRoute } from "../../../mock/handle.ts";
import type {
  BoardAssignment,
  BoardCell,
  BoardHoliday,
  BoardLane,
  BoardMilestone,
  BoardTask,
  CapacityReply,
  Forecast,
  ForecastPayload,
  HoursForecast,
  OrgUtilizationForecast,
  PlanningBoard,
  UtilizationReport,
} from "./types/index.ts";

const addDays = (date: string, days: number): string =>
  new Date(Date.parse(`${date}T00:00:00Z`) + days * 86400000).toISOString().slice(0, 10);
const todayIso = (): string => new Date().toISOString().slice(0, 10);
const dayOfWeek = (date: string): number => (new Date(`${date}T00:00:00Z`).getUTCDay() + 6) % 7;
const weekOf = (date: string): string => addDays(date, -dayOfWeek(date));

export function mock(): MockRoute[] {
  const monday = weekOf(todayIso());
  const holidayDate = addDays(monday, 2);
  const milestoneDate = addDays(monday, 4);
  const leaveDate = addDays(monday, 3);
  const people = [
    { id: 1, name: "Sam Example" },
    { id: 2, name: "Alex Example" },
  ];
  const projects = [
    { id: 1, name: "Harbour lease" },
    { id: 2, name: "Website" },
  ];
  const projectName = (id: number): string => projects.find((p) => p.id === id)?.name ?? "Project";
  let assignments: BoardAssignment[] = [
    {
      id: 1,
      user_id: 1,
      project_id: 1,
      project_name: "Harbour lease",
      project_color: "#257de0",
      task_id: null,
      custom_title: "Build",
      title: "Build",
      start_date: monday,
      end_date: addDays(monday, 2),
      hours_per_day: 6,
      notes: null,
    },
    {
      id: 2,
      user_id: 2,
      project_id: 2,
      project_name: "Website",
      project_color: "#f47230",
      task_id: null,
      custom_title: null,
      title: "Website",
      start_date: addDays(monday, 1),
      end_date: addDays(monday, 3),
      hours_per_day: 4,
      notes: "Review the draft",
    },
    {
      id: 3,
      user_id: null,
      project_id: 1,
      project_name: "Harbour lease",
      project_color: "#257de0",
      task_id: null,
      custom_title: "Open slot",
      title: "Open slot",
      start_date: addDays(monday, 3),
      end_date: addDays(monday, 4),
      hours_per_day: 6,
      notes: null,
    },
  ];
  let nextId = 4;
  type MockTask = BoardTask & { user_id: number };
  const tasks: MockTask[] = [
    {
      id: 1,
      user_id: 1,
      project_id: 1,
      project_name: "Harbour lease",
      project_color: "#257de0",
      name: "Kickoff",
      status: "todo",
      estimated_hours: 2,
      due_date: addDays(monday, 1),
    },
  ];
  const milestones: BoardMilestone[] = [
    { id: 1, project_id: 1, project_name: "Harbour lease", name: "Phase 1", due_date: milestoneDate, status: "upcoming" },
  ];
  const allHolidays: BoardHoliday[] = [
    { id: 1, name: "Office day", start_date: holidayDate, end_date: holidayDate },
  ];
  const logged: Record<string, number> = { [`1|${monday}`]: 3 };
  const leaveByPerson: Record<string, { leave_type: string; hours: number }[]> = {
    [`2|${leaveDate}`]: [{ leave_type: "Vacation", hours: 4 }],
  };

  const makeBoard = (query: URLSearchParams): PlanningBoard => {
    const weekOfDate = query.get("week_of") || todayIso();
    const view = query.get("view") === "day" ? "day" : "week";
    const first = view === "day" ? weekOfDate : weekOf(weekOfDate);
    const days = Array.from({ length: view === "day" ? 1 : 7 }, (_, i) => addDays(first, i));
    const onlyIds = [...query.getAll("user_id"), ...(query.get("user_ids") ?? "").split(",")]
      .map((value) => Number(value.trim()))
      .filter((value) => Number.isInteger(value) && value > 0);
    const onlyPeople = onlyIds.length ? onlyIds : null;
    const holidays = allHolidays.filter((h) => h.start_date <= days[days.length - 1]! && h.end_date >= days[0]!);
    const holidayOn = (date: string) => holidays.some((h) => h.start_date <= date && date <= h.end_date);
    const working = (date: string) => dayOfWeek(date) < 5 && !holidayOn(date);
    const cellFor = (lane: BoardLane, userKey: string, date: string): BoardCell => {
      const weekend = dayOfWeek(date) >= 5;
      const holiday = holidayOn(date);
      const leave = leaveByPerson[`${userKey}|${date}`] ?? [];
      const leaveHours = leave.reduce((sum, item) => sum + item.hours, 0);
      const base = lane.is_open ? 0 : 8;
      const capacity = weekend || holiday ? 0 : Math.max(0, base - leaveHours);
      const mine = assignments.filter(
        (a) => (lane.is_open ? a.user_id === null : a.user_id === Number(userKey)) && a.start_date <= date && date <= a.end_date,
      );
      const plannedAssignments = working(date) ? mine.reduce((sum, a) => sum + Number(a.hours_per_day), 0) : 0;
      const myTasks = lane.is_open ? [] : tasks.filter((task) => task.due_date === date && task.user_id === Number(userKey));
      const planned = plannedAssignments + myTasks.reduce((sum, task) => sum + Number(task.estimated_hours ?? 0), 0);
      const loggedHours = logged[`${userKey}|${date}`] ?? 0;
      const busy = capacity > 0 ? Math.round((planned / capacity) * 100) : planned > 0 ? 100 : 0;
      return {
        date,
        is_weekend: weekend,
        is_holiday: holiday,
        holiday_name: holidays.find((h) => h.start_date <= date && date <= h.end_date)?.name ?? null,
        capacity_hours: capacity,
        leave_hours: leaveHours,
        planned_hours: Math.round(planned * 100) / 100,
        logged_hours: loggedHours,
        busy_percent: busy,
        over_capacity: planned > capacity,
        leave,
        assignments: mine,
        tasks: myTasks,
      };
    };
    const lanes: BoardLane[] = people
      .filter((person) => onlyPeople === null || onlyPeople.includes(person.id))
      .map((person) => {
        const lane: BoardLane = {
          user_id: person.id,
          username: person.id === 1 ? "sam" : "alex",
          display_name: person.name,
          is_open: false,
          capacity_hours: 0,
          planned_hours: 0,
          cells: [],
        };
        lane.cells = days.map((date) => cellFor(lane, String(person.id), date));
        lane.capacity_hours = lane.cells.reduce((sum, c) => sum + Number(c.capacity_hours), 0);
        lane.planned_hours = lane.cells.reduce((sum, c) => sum + Number(c.planned_hours), 0);
        return lane;
      });
    if (onlyPeople === null) {
      const open: BoardLane = {
        user_id: null,
        username: "",
        display_name: "",
        is_open: true,
        capacity_hours: 0,
        planned_hours: 0,
        cells: [],
      };
      open.cells = days.map((date) => cellFor(open, "open", date));
      open.planned_hours = open.cells.reduce((sum, c) => sum + Number(c.planned_hours), 0);
      lanes.push(open);
    }
    return {
      start_date: days[0] ?? first,
      end_date: days[days.length - 1] ?? first,
      days,
      view,
      can_edit: true,
      lanes,
      milestones: milestones.filter((m) => m.due_date >= days[0]! && m.due_date <= days[days.length - 1]!),
      holidays,
      people,
      projects,
    };
  };

  const utilization = (query: URLSearchParams): UtilizationReport => {
    const groupBy = query.get("group_by") === "project" ? "project" : "user";
    const end = query.get("end_date") || todayIso();
    const start = query.get("start_date") || addDays(end, -30);
    const selected = query.getAll("user_id").map(Number).filter((n) => !Number.isNaN(n));
    const rows =
      groupBy === "project"
        ? [
            { id: 1, name: "Harbour lease", billable_hours: 24, non_billable_hours: 4, total_hours: 28, utilization_rate: 85.7 },
            { id: 2, name: "Website", billable_hours: 12, non_billable_hours: 6, total_hours: 18, utilization_rate: 66.7 },
            { id: null, name: "Unassigned", billable_hours: 0, non_billable_hours: 2, total_hours: 2, utilization_rate: 0 },
          ]
        : [
            { id: 1, name: "Sam Example", billable_hours: 24, non_billable_hours: 4, total_hours: 28, utilization_rate: 85.7 },
            { id: 2, name: "Alex Example", billable_hours: 12, non_billable_hours: 6, total_hours: 18, utilization_rate: 66.7 },
          ];
    return {
      rows,
      start_date: start,
      end_date: end,
      group_by: groupBy,
      avg_rate: 78.3,
      billable_hours: 36,
      non_billable_hours: 10,
      total_hours: 46,
      can_view_all: true,
      users: people,
      selected_user_ids: selected,
    };
  };

  const capacity = (query: URLSearchParams): CapacityReply => {
    const end = query.get("end_date") || todayIso();
    const start = query.get("start_date") || addDays(end, -6);
    return {
      capacity: [
        { user_id: 1, username: "sam", expected_hours: 40, allocated_hours: 28, time_off_hours: 0, available_hours: 12, utilization_pct: 70 },
        { user_id: 2, username: "alex", expected_hours: 40, allocated_hours: 18, time_off_hours: 4, available_hours: 18, utilization_pct: 45 },
      ],
      start_date: start,
      end_date: end,
    };
  };

  const orgForecast: OrgUtilizationForecast = {
    historical_billable_ratio: 78.5,
    avg_weekly_hours: 64.5,
    projected_billable_hours_per_week: [50.6, 50.6, 50.6, 50.6, 50.6, 50.6],
  };

  const hoursForecast = (): HoursForecast => {
    const end = todayIso();
    const labels = Array.from({ length: 30 }, (_, i) => addDays(end, i - 29));
    const data = labels.map((_, i) => [6, 7, 8, 4, 0, 0, 5][i % 7]!);
    const forecastLabels = Array.from({ length: 7 }, (_, i) => addDays(end, i + 1));
    return {
      historical: { labels, data },
      forecast: {
        labels: forecastLabels,
        data: [5.4, 5.5, 5.6, 5.7, 5.8, 5.9, 6],
        lower: [4, 4, 4.1, 4.2, 4.3, 4.4, 4.5],
        upper: [6.8, 7, 7.1, 7.2, 7.3, 7.4, 7.5],
      },
      avg_daily_hours: 5.7,
      method: "linear_regression",
    };
  };

  const forecast = (projectId: number, query: URLSearchParams): ForecastPayload => {
    const today = todayIso();
    const daily = Array.from({ length: 14 }, (_, i) => ({
      date: addDays(today, i - 13),
      hours: [0, 0, 0, 0, 3, 4, 2, 0, 0, 4, 5, 3, 4, 2][i]!,
    }));
    const f: Forecast = {
      has_data: true,
      total_logged_hours: 27,
      days_with_entries: 7,
      avg_hours_per_active_day: 3.86,
      first_entry_date: addDays(today, -10),
      last_entry_date: today,
      elapsed_calendar_days: 11,
      avg_hours_per_calendar_day: 2.45,
      velocity_hours_per_day: 2.45,
      budget_hours: 80,
      budget_amount: 6400,
      hourly_rate: 80,
      hours_remaining: 53,
      budget_used_percent: 33.8,
      budget_amount_used: 2160,
      budget_amount_remaining: 4240,
      at_risk: false,
      days_to_completion: 22,
      projected_completion_date: addDays(today, 22),
      project_deadline: null,
      days_until_deadline: null,
      deadline_risk: "on_track",
      total_tasks: 8,
      completed_tasks: 3,
      open_tasks: 5,
      task_completion_percent: 38,
      overdue_tasks: 1,
      recent_hours_7d: 21.5,
      prior_hours_7d: 5.5,
      burn_rate_trend: "increasing",
      daily_hours: daily,
      generated_at: `${today}T10:00:00Z`,
      today,
    };
    const payload: ForecastPayload = {
      ok: true,
      project_id: projectId,
      project_name: "Harbour lease",
      ai_enabled: true,
      forecast: f,
    };
    if (query.get("ai") === "true") {
      payload.ai = {
        ok: true,
        narrative: "The project is on track. Hours are logged at a steady pace.",
        risks: ["One task is overdue"],
        recommendations: ["Keep the current pace"],
        error: null,
        error_code: null,
      };
    }
    return payload;
  };

  const assignmentView = (input: Partial<BoardAssignment>, id: number): BoardAssignment => {
    const projectId = Number(input.project_id ?? 1);
    const project = projectName(projectId);
    const custom = input.custom_title ? String(input.custom_title) : null;
    const taskTitle = input.task_id ? `Task ${input.task_id}` : null;
    return {
      id,
      user_id: input.user_id === undefined || input.user_id === null ? null : Number(input.user_id),
      project_id: projectId,
      project_name: project,
      project_color: projectId === 1 ? "#257de0" : "#f47230",
      task_id: input.task_id === undefined || input.task_id === null ? null : Number(input.task_id),
      custom_title: custom,
      title: custom ?? taskTitle ?? project,
      start_date: String(input.start_date ?? todayIso()),
      end_date: String(input.end_date ?? todayIso()),
      hours_per_day: Number(input.hours_per_day ?? 8),
      notes: input.notes ? String(input.notes) : null,
    };
  };

  return [
    ["GET", "/api/v1/reports/utilization", ({ query }) => ok(utilization(query))],
    ["GET", "/api/v1/reports/capacity", ({ query }) => ok(capacity(query))],
    ["GET", "/api/v1/analytics/org-forecast", () => ok(orgForecast)],
    ["GET", "/api/v1/analytics/hours-forecast", () => ok(hoursForecast())],
    ["GET", "/api/v1/projects/:project_id/forecast", ({ params, query }) => ok(forecast(Number(params.project_id), query))],
    ["GET", "/api/projects/:project_id/forecast", ({ params, query }) => ok(forecast(Number(params.project_id), query))],
    ["GET", "/api/v1/planning/schedule", ({ query }) => ok(makeBoard(query))],
    ["POST", "/api/v1/planning/assignments", ({ body }) => {
      const input = (body ?? {}) as Partial<BoardAssignment>;
      const made = assignmentView(input, nextId++);
      assignments = [...assignments, made];
      return ok({ assignment: made }, 201);
    }],
    ["PUT", "/api/v1/planning/assignments/:id", ({ params, body }) => {
      const id = Number(params.id);
      const index = assignments.findIndex((a) => a.id === id);
      if (index < 0) return problem(404, "Assignment not found");
      const input = (body ?? {}) as Partial<BoardAssignment>;
      const old = assignments[index]!;
      const merged: Partial<BoardAssignment> = {
        ...old,
        ...input,
        user_id: "user_id" in input ? input.user_id : old.user_id,
        task_id: "task_id" in input ? input.task_id : old.task_id,
        custom_title: "title" in input ? (input.title ? String(input.title) : null) : old.custom_title,
        notes: "notes" in input ? (input.notes ? String(input.notes) : null) : old.notes,
      };
      const next = assignmentView(merged, id);
      assignments = assignments.map((a) => (a.id === id ? next : a));
      return ok({ assignment: next });
    }],
    ["PATCH", "/api/v1/planning/assignments/:id", ({ params, body }) => {
      const id = Number(params.id);
      const index = assignments.findIndex((a) => a.id === id);
      if (index < 0) return problem(404, "Assignment not found");
      const input = (body ?? {}) as Partial<BoardAssignment>;
      const old = assignments[index]!;
      const merged: Partial<BoardAssignment> = {
        ...old,
        ...input,
        user_id: "user_id" in input ? input.user_id : old.user_id,
        task_id: "task_id" in input ? input.task_id : old.task_id,
        custom_title: "title" in input ? (input.title ? String(input.title) : null) : old.custom_title,
        notes: "notes" in input ? (input.notes ? String(input.notes) : null) : old.notes,
      };
      const next = assignmentView(merged, id);
      assignments = assignments.map((a) => (a.id === id ? next : a));
      return ok({ assignment: next });
    }],
    ["DELETE", "/api/v1/planning/assignments/:id", ({ params }) => {
      const id = Number(params.id);
      if (!assignments.some((a) => a.id === id)) return problem(404, "Assignment not found");
      assignments = assignments.filter((a) => a.id !== id);
      return ok({ ok: true }, 204);
    }],
  ];
}
