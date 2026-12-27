// The pretend program for this area: used by `npm run dev`, the walk and tests.
import { ok, paged, problem, type MockRoute } from "../../../mock/handle.ts";
import type {
  ClientChoice,
  Copied,
  DescriptionRule,
  Entry,
  FocusSession,
  FocusSummary,
  FormOptions,
  ProjectChoice,
  ProjectOption,
  TaskOption,
  TemplateChoice,
  TimesheetDay,
  TimesheetWeek,
  TimerPage,
  UserChoice,
  WeekRow,
} from "./types/index.ts";

const DAY = 86_400_000;
const iso = (ms: number) => new Date(ms).toISOString().replace(/\.\d{3}Z$/, "Z");
const todayStr = () => new Date().toISOString().slice(0, 10);
const addDays = (date: string, days: number) => new Date(Date.parse(`${date}T00:00:00Z`) + days * DAY).toISOString().slice(0, 10);
const mondayOf = (date: string) => {
  const d = new Date(`${date}T00:00:00Z`).getUTCDay();
  return addDays(date, -((d + 6) % 7));
};

const clients: ClientChoice[] = [
  { id: 1, name: "Example Client", billable: true },
  { id: 2, name: "Harbour Office", billable: true },
];
const projects: ProjectChoice[] = [
  { id: 1, name: "Example project", client_id: 1, client_name: "Example Client", billable: true },
  { id: 2, name: "Lease review", client_id: 2, client_name: "Harbour Office", billable: true },
];
const taskRows: (TaskOption & { project_id: number })[] = [
  { id: 1, project_id: 1, name: "Design", status: "todo", closed: false, billable: true },
  { id: 2, project_id: 1, name: "Review", status: "in_progress", closed: false, billable: false },
  { id: 3, project_id: 2, name: "Annexes", status: "todo", closed: false, billable: true },
];
const users: UserChoice[] = [
  { id: 1, username: "sam", display_name: "Sam Example" },
  { id: 2, username: "alex", display_name: "Alex Example" },
];
const templates: TemplateChoice[] = [
  { id: 1, name: "Morning review", project_id: 1, project_name: "Example project", task_id: 2, task_name: "Review", default_notes: "Daily review", tags: "daily", billable: true, default_duration_minutes: 30 },
];

function entry(id: number, date: string, from: string, to: string, overrides: Partial<Entry> = {}): Entry {
  const startMs = Date.parse(`${date}T${from}:00Z`);
  const endMs = Date.parse(`${date}T${to}:00Z`);
  const seconds = Math.round((endMs - startMs) / 1000);
  const p = projects.find((x) => x.id === (overrides.project_id ?? 1)) ?? projects[0]!;
  const task = taskRows.find((x) => x.id === (overrides.task_id ?? 1));
  const hours = Math.round((seconds / 3600) * 100) / 100;
  const formatted = `${String(Math.floor(seconds / 3600)).padStart(2, "0")}:${String(Math.floor((seconds % 3600) / 60)).padStart(2, "0")}:${String(seconds % 60).padStart(2, "0")}`;
  return {
    id,
    user_id: 1,
    project_id: 1,
    client_id: null,
    task_id: 1,
    work_date: date,
    start_time: iso(startMs),
    end_time: iso(endMs),
    duration_seconds: seconds,
    break_seconds: 0,
    paused_at: null,
    seconds,
    current_duration: seconds,
    duration_hours: hours,
    duration_formatted: formatted,
    break_formatted: "00:00:00",
    notes: "Working on the plan",
    tags: null,
    tag_list: [],
    source: "manual",
    billable: true,
    billable_rate: null,
    cost_rate: null,
    paid: false,
    invoice_number: null,
    custom_fields: {},
    is_active: false,
    paused: false,
    last_heartbeat_at: null,
    idle_notified: false,
    idle_notified_at: null,
    needs_review: false,
    idle_flagged_at: null,
    created_at: iso(startMs),
    updated_at: iso(endMs),
    user: "sam",
    user_display: "Sam Example",
    project: p.name,
    project_name: p.name,
    client: p.client_name,
    client_name: p.client_name,
    task: task?.name ?? null,
    ...overrides,
  };
}

const rule: DescriptionRule = { required: false, require_task: false, min_length: 20 };

export function mock(): MockRoute[] {
  const base = todayStr();
  let nextId = 100;
  const entries: Entry[] = [
    entry(1, base, "09:00", "10:30", { notes: "First pass through the annexes", tags: "review", tag_list: ["review"] }),
    entry(2, base, "11:00", "12:00", { project_id: 2, task_id: 3, notes: "Read the lease", billable: false }),
    entry(3, addDays(base, -1), "09:00", "10:00"),
  ];
  let favourites = [{ id: 1, user_id: 1, project_id: 1, created_at: iso(Date.now()), project_name: "Example project" }];
  const approvals: { id: number; time_entry_id: number; status: string; requested_by: number; approved_by: number | null; requested_at: string; approved_at: string | null; rejected_at: string | null; request_comment: string | null; approval_comment: string | null; rejection_reason: string | null; parent_approval_id: number | null; approval_level: number }[] = [
    {
      id: 1, time_entry_id: 1, status: "pending", requested_by: 1, approved_by: null, requested_at: iso(Date.now() - 3600_000),
      approved_at: null, rejected_at: null, request_comment: "Please check", approval_comment: null, rejection_reason: null,
      parent_approval_id: null, approval_level: 1,
    },
  ];
  let focus: FocusSession | null = {
    id: 1, user_id: 1, project_id: 1, task_id: 1, time_entry_id: null, started_at: iso(Date.now() - 300_000), ended_at: null,
    pomodoro_length: 25, short_break_length: 5, long_break_length: 15, long_break_interval: 4, cycles_completed: 1,
    interruptions: 0, notes: null, created_at: iso(Date.now() - 300_000), updated_at: iso(Date.now()), project_name: "Example project", task_name: "Design",
  };
  let running: Entry | null = null;

  const projectOptions: ProjectOption[] = projects.map((p) => ({ id: p.id, name: p.name, client_id: p.client_id, client_name: p.client_name, billable: p.billable }));
  const tasksFor = (projectId: string | undefined) => taskRows.filter((task) => String(task.project_id) === projectId).map(({ project_id: _p, ...task }) => task);
  const find = (id: string | undefined) => entries.find((e) => e.id === Number(id));
  const dayEntrySeconds = (e: Entry) => e.seconds;

  const dayView = (date: string): TimesheetDay => {
    const monday = mondayOf(date);
    const weekEntries = entries.filter((e) => e.work_date >= monday && e.work_date <= addDays(monday, 6));
    const tabs = Array.from({ length: 7 }, (_, i) => {
      const d = addDays(monday, i);
      const seconds = weekEntries.filter((e) => e.work_date === d).reduce((s, e) => s + dayEntrySeconds(e), 0);
      return { day: d, seconds, total: hm(seconds) };
    });
    const dayEntries = entries.filter((e) => e.work_date === date);
    const daySeconds = dayEntries.reduce((s, e) => s + dayEntrySeconds(e), 0);
    const weekSeconds = tabs.reduce((s, tab) => s + tab.seconds, 0);
    const today = todayStr();
    return {
      day: date,
      today,
      is_today: date === today,
      is_future: date > today,
      tabs,
      entries: dayEntries,
      running_id: dayEntries.find((e) => e.is_active)?.id ?? null,
      day_seconds: daySeconds,
      day_total: hm(daySeconds),
      week_seconds: weekSeconds,
      week_total: hm(weekSeconds),
      overwork_level: null,
      rule,
      projects: projectOptions,
    };
  };

  const weekView = (date: string): TimesheetWeek => {
    const monday = mondayOf(date);
    const days = Array.from({ length: 7 }, (_, i) => addDays(monday, i));
    const inWeek = entries.filter((e) => e.work_date >= monday && e.work_date <= addDays(monday, 6));
    const rowsMap = new Map<string, WeekRow>();
    for (const e of inWeek) {
      const key = `${e.project_id ?? 0}:${e.task_id ?? 0}`;
      let row = rowsMap.get(key);
      if (!row) {
        row = {
          key,
          project_id: e.project_id,
          task_id: e.task_id,
          project: e.project,
          client: e.client,
          task: e.task,
          editable: e.project_id !== null,
          running: false,
          cells: [[], [], [], [], [], [], []],
          seconds: 0,
          total: "0:00",
        };
        rowsMap.set(key, row);
      }
      const index = days.indexOf(e.work_date);
      if (index >= 0) {
        row.cells[index]!.push(e);
        row.seconds += e.seconds;
        if (e.is_active) row.running = true;
      }
    }
    const rows = [...rowsMap.values()].map((row) => ({ ...row, total: hm(row.seconds) }));
    const daySeconds = days.map((d) => inWeek.filter((e) => e.work_date === d).reduce((s, e) => s + e.seconds, 0));
    const weekSeconds = daySeconds.reduce((s, n) => s + n, 0);
    return {
      monday,
      today: todayStr(),
      days,
      rows,
      day_seconds: daySeconds,
      day_totals: daySeconds.map(hm),
      week_seconds: weekSeconds,
      week_total: hm(weekSeconds),
      running_id: inWeek.find((e) => e.is_active)?.id ?? null,
      rule,
      projects: projectOptions,
    };
  };

  const timerStatus = (): unknown => {
    if (running) {
      return {
        active: true,
        timer: {
          id: running.id,
          project_id: running.project_id,
          project_name: running.project,
          task_id: running.task_id,
          task_name: running.task,
          client_name: running.client,
          start_time: running.start_time,
          current_duration: running.current_duration,
          duration_formatted: running.duration_formatted,
          paused: running.paused,
          paused_at: running.paused_at,
          break_seconds: running.break_seconds,
          break_formatted: running.break_formatted,
          idle_notified: false,
          idle_notified_at: null,
          needs_review: false,
          idle_flagged_at: null,
          last_heartbeat_at: null,
          notes: running.notes,
          tags: running.tags,
          entry: running,
        },
        idle_timeout_minutes: 30,
        idle_unanswered_action: "review",
        idle_notified: false,
        needs_review: false,
      };
    }
    return { active: false, timer: null, idle_timeout_minutes: 30, idle_unanswered_action: "review", idle_notified: false, needs_review: false };
  };

  const page = (): TimerPage => ({
    status: timerStatus(),
    projects: projectOptions.map((p) => ({ id: p.id, name: p.name, client_id: p.client_id, client_name: p.client_name, billable: p.billable })),
    clients,
    recent_projects: [{ id: 1, name: "Example project", client_name: "Example Client" }],
    templates,
    favorites: favourites,
    tasks: tasksFor("1"),
    users,
    focus: {
      active: focus,
      defaults: { pomodoro_length: 25, short_break_length: 5, long_break_length: 15, long_break_interval: 4 },
      summary: focusSummary(),
    },
    notes_suggestions: ["First pass through the annexes", "Read the lease"],
    tags: ["review"],
    settings: {
      require_task: false,
      require_description: false,
      min_length: 20,
      idle_timeout_minutes: 30,
      idle_unanswered_action: "review",
      rounding_minutes: 1,
      rounding_method: "nearest",
      single_active_timer: true,
    },
  });

  function hm(seconds: number): string {
    const minutes = Math.floor((Math.max(0, seconds) + 30) / 60);
    return `${Math.floor(minutes / 60)}:${String(minutes % 60).padStart(2, "0")}`;
  }

  function focusSummary(): FocusSummary {
    return {
      total_sessions: 3,
      cycles_completed: 7,
      interruptions: 2,
      total_minutes: 185,
      average_cycles_per_session: 2.33,
      average_minutes_per_session: 61.67,
    };
  }

  const options = (): FormOptions => ({
    projects,
    clients,
    users,
    templates,
    can_book_others: true,
    rule,
    break_rule: { after_hours_1: 6, minutes_1: 30, after_hours_2: 9, minutes_2: 45 },
    client_custom_fields: [{ field_key: "region", label: "Region", description: "Where the client is" }],
  });

  const addEntry = (body: Record<string, unknown>): Entry => {
    const id = nextId++;
    const start = typeof body.start_time === "string" ? Date.parse(body.start_time) : Date.now();
    const end = typeof body.end_time === "string" ? Date.parse(body.end_time) : start + 3600_000;
    const project = projects.find((p) => p.id === Number(body.project_id)) ?? projects[0]!;
    const date = typeof body.date === "string" ? body.date : new Date(start).toISOString().slice(0, 10);
    const created = entry(id, date, "09:00", "10:00", {
      project_id: project.id,
      client_id: body.project_id ? null : Number(body.client_id ?? 1),
      task_id: body.task_id ? Number(body.task_id) : null,
      start_time: iso(start),
      end_time: iso(end),
      duration_seconds: Math.round((end - start) / 1000),
      seconds: Math.round((end - start) / 1000),
      notes: typeof body.notes === "string" && body.notes ? body.notes : null,
      billable: body.billable === undefined ? true : Boolean(body.billable),
      tags: typeof body.tags === "string" && body.tags ? body.tags : null,
      tag_list: typeof body.tags === "string" && body.tags ? body.tags.split(",").map((s) => s.trim()).filter(Boolean) : [],
      project: project.name,
      project_name: project.name,
      client: project.client_name,
      client_name: project.client_name,
    });
    entries.unshift(created);
    return created;
  };

  return [
    // timer page and helpers
    ["GET", "/api/v1/timer/page", () => ok(page())],
    ["GET", "/api/v1/timer/projects", () => ok({ projects: projects.map((p) => ({ id: p.id, name: p.name })) })],
    ["GET", "/api/v1/timer/notes-suggestions", () => ok({ ok: true, suggestions: ["First pass through the annexes"] })],
    ["GET", "/api/v1/tags", () => ok({ tags: ["review", "daily"] })],
    ["POST", "/api/v1/timer/adjust", () => ok({ success: true })],
    ["POST", "/api/v1/timer/set-start", () => ok({ success: true })],
    ["POST", "/api/v1/timer/switch-project", () => ok({ success: true })],
    ["POST", "/api/v1/timer/resume/:entry_id", () => ok({ success: true, timer: entries[0] }, 201)],
    ["POST", "/api/v1/timer/heartbeat", () => ok({}, 204)],
    ["POST", "/api/v1/timer/start", ({ body }) => {
      const created = addEntry(body as Record<string, unknown>);
      running = { ...created, is_active: true, end_time: null, duration_seconds: null, paused: false };
      return ok({ message: "Timer started successfully", success: true, timer: running }, 201);
    }],
    ["POST", "/api/v1/timer/stop", () => {
      running = null;
      return ok({ success: true, message: "Timer stopped successfully" });
    }],
    ["POST", "/api/v1/timer/pause", () => ok({ success: true })],
    ["POST", "/api/v1/timer/resume", () => ok({ success: true })],
    // time entries
    [
      "GET",
      "/api/v1/time-entries",
      ({ query }) => {
        const q = (query.get("q") ?? "").toLowerCase();
        const status = query.get("billable");
        const paid = query.get("paid");
        const list = entries.filter((e) => {
          if (q && !`${e.notes ?? ""} ${e.tags ?? ""} ${e.project ?? ""} ${e.task ?? ""}`.toLowerCase().includes(q)) return false;
          if (status && String(e.billable) !== status) return false;
          if (paid && String(e.paid) !== paid) return false;
          const region = query.get("custom_field_region");
          if (region) {
            const clientId = e.client_id ?? projects.find((p) => p.id === e.project_id)?.client_id;
            if ((clientId === 1 ? "north" : "south") !== region) return false;
          }
          return true;
        });
        const pagedList = paged(list, query);
        return ok({
          ...pagedList,
          time_entries: pagedList.items,
          pagination: { page: pagedList.page, per_page: pagedList.per_page, total: pagedList.total, pages: Math.max(1, Math.ceil(pagedList.total / pagedList.per_page)), has_next: false, has_prev: pagedList.page > 1 },
        });
      },
    ],
    ["GET", "/api/v1/time-entries/options", () => ok(options())],
    ["POST", "/api/v1/time-entries/bulk", ({ body }) => {
      const input = body as { entry_ids: number[]; action: string; value?: unknown };
      if (input.action === "delete") {
        for (const id of input.entry_ids) {
          const at = entries.findIndex((e) => e.id === id);
          if (at >= 0) entries.splice(at, 1);
        }
      } else {
        for (const e of entries.filter((x) => input.entry_ids.includes(x.id))) {
          if (input.action === "set_billable") e.billable = Boolean(input.value);
          if (input.action === "set_paid") e.paid = Boolean(input.value);
        }
      }
      return ok({ success: true, affected: input.entry_ids.length, affected_ids: input.entry_ids, skipped: 0, skipped_reasons: {} });
    }],
    ["POST", "/api/v1/time-entries/bulk-create", ({ body }) => {
      const created = addEntry(body as Record<string, unknown>);
      return ok({ success: true, created: 1, entries: [created] }, 201);
    }],
    ["POST", "/api/v1/time-entries/import-csv", () => ok({ success: true, created: 0, failed: 0, errors: [] })],
    ["POST", "/api/v1/time-entries/preview", () => ok({ preview: true, would_write: {}, checks: { ok: true, locked_period: false, overlapping_entry: false, messages: [] } })],
    ["GET", "/api/ai/suggest", () => ok({
      ok: true,
      suggestions: [
        { project_id: 2, project_name: "Lease review", task_id: 3, task_name: "Annexes", notes: "Check the annexes", tags: "review,lease", billable: true, confidence: "high", source: "deterministic" },
      ],
    })],
    ["POST", "/api/v1/time-entries", ({ body }) => ok({
      message: "Time entry created successfully",
      time_entry: addEntry(body as Record<string, unknown>),
      warnings: Number((body as Record<string, unknown>).project_id) === 2
        ? [{ scope: "project", scope_id: 2, unit: "money", level: "warning", percentage: 85, message: "Adding this entry takes project Lease review to 85.0% of its budget ($850.00 of $1000.00)" }]
        : [],
    }, 201)],
    ["GET", "/api/v1/time-entries/:id", ({ params }) => {
      const found = find(params.id);
      return found ? ok({ time_entry: found }) : problem(404, "Time entry not found");
    }],
    ["PATCH", "/api/v1/time-entries/:id", ({ params, body }) => {
      const found = find(params.id);
      if (!found) return problem(404, "Time entry not found");
      Object.assign(found, body as Record<string, unknown>);
      found.updated_at = iso(Date.now());
      return ok({ message: "Time entry updated successfully", time_entry: found });
    }],
    ["PUT", "/api/v1/time-entries/:id", ({ params, body }) => {
      const found = find(params.id);
      if (!found) return problem(404, "Time entry not found");
      Object.assign(found, body as Record<string, unknown>);
      return ok({ message: "Time entry updated successfully", time_entry: found });
    }],
    ["DELETE", "/api/v1/time-entries/:id", ({ params }) => {
      const at = entries.findIndex((e) => e.id === Number(params.id));
      if (at >= 0) entries.splice(at, 1);
      return ok({ message: "Time entry deleted successfully", success: true });
    }],
    ["POST", "/api/v1/time-entries/:id/request-approval", ({ params }) => {
      const item = {
        id: nextId++, time_entry_id: Number(params.id), status: "pending", requested_by: 1, approved_by: null,
        requested_at: iso(Date.now()), approved_at: null, rejected_at: null, request_comment: null, approval_comment: null,
        rejection_reason: null, parent_approval_id: null, approval_level: 1,
      };
      approvals.push(item);
      return ok({ success: true, message: "Approval requested", approval: item });
    }],
    // favourites
    ["GET", "/api/v1/users/me/favorites/projects", () => ok({ favorites: favourites })],
    ["POST", "/api/v1/users/me/favorites/projects", ({ body }) => {
      const projectId = Number((body as { project_id?: number }).project_id);
      const project = projects.find((p) => p.id === projectId);
      if (!project) return problem(404, "Project not found");
      const existing = favourites.find((f) => f.project_id === projectId);
      if (existing) return ok({ message: "Already favorited", favorite: existing });
      const fav = { id: favourites.length + 1, user_id: 1, project_id: projectId, created_at: iso(Date.now()), project_name: project.name };
      favourites = [...favourites, fav];
      return ok({ message: "Project favorited successfully", favorite: fav }, 201);
    }],
    ["DELETE", "/api/v1/users/me/favorites/projects/:project_id", ({ params }) => {
      favourites = favourites.filter((f) => f.project_id !== Number(params.project_id));
      return ok({ message: "Favorite removed successfully" });
    }],
    // timesheet
    ["GET", "/api/v1/timesheet/day", ({ query }) => ok(dayView(query.get("date") || todayStr()))],
    ["GET", "/api/v1/timesheet/week", ({ query }) => ok(weekView(query.get("date") || todayStr()))],
    ["POST", "/api/tasks/create", ({ body }) => {
      const input = (body ?? {}) as { name?: string; project_id?: number };
      const name = String(input.name ?? "").trim();
      const projectId = Number(input.project_id);
      if (!name || !projectId) return problem(400, "name and project_id are required");
      const task = { id: Math.max(100, ...taskRows.map((row) => row.id)) + 1, project_id: projectId, name, status: "todo", closed: false, billable: true };
      taskRows.push(task);
      return ok({ success: true, id: task.id, name: task.name, task }, 201);
    }],
    ["GET", "/api/v1/timesheet/projects/:project_id/tasks", ({ params }) => ok({ tasks: tasksFor(params.project_id) })],
    ["POST", "/api/v1/timesheet/entries", ({ body }) => {
      const input = body as Record<string, unknown>;
      const created = addEntry(input);
      return ok({
        success: true,
        entry_id: created.id,
        running: false,
        entry: created,
        overwork_level: null,
        day_seconds: created.seconds,
        day_total: hm(created.seconds),
        week_seconds: created.seconds,
        week_total: hm(created.seconds),
        warnings: Number(input.project_id) === 2
          ? [{ scope: "project", scope_id: 2, unit: "money", level: "warning", percentage: 85, message: "Adding this entry takes project Lease review to 85.0% of its budget ($850.00 of $1000.00)" }]
          : [],
      }, 201);
    }],
    ["PATCH", "/api/v1/timesheet/entries/:id", ({ params, body }) => {
      const found = find(params.id);
      if (!found) return problem(404, "Time entry not found");
      const input = body as { notes?: string; hours?: string };
      if (input.notes !== undefined) found.notes = input.notes || null;
      return ok({ success: true, entry_id: found.id, entry: found, overwork_level: null, day_seconds: found.seconds, day_total: hm(found.seconds), week_seconds: found.seconds, week_total: hm(found.seconds) });
    }],
    ["DELETE", "/api/v1/timesheet/entries/:id", ({ params }) => {
      const at = entries.findIndex((e) => e.id === Number(params.id));
      if (at < 0) return problem(404, "Time entry not found");
      const [deleted] = entries.splice(at, 1);
      return ok({ success: true, deleted });
    }],
    ["POST", "/api/v1/timesheet/entries/:id/start", ({ params }) => ok({ success: true, entry_id: Number(params.id) }, 201)],
    ["POST", "/api/v1/timesheet/stop", () => ok({ success: true })],
    ["POST", "/api/v1/timesheet/week/remove-row", () => ok({ success: true, deleted: 1 })],
    ["POST", "/api/v1/timesheet/copy", () => {
      const copied: Copied = { created: 1, skipped: 0, entries: [entries[0]!], message: "Copied 1 entries from yesterday." };
      return ok(copied);
    }],
    // approvals (the rules live in the approvals area)
    ["GET", "/api/v1/time-entry-approvals", () => ok({ approvals: approvals.filter((a) => a.status === "pending") })],
    ["GET", "/api/v1/time-entry-approvals/mine", () => ok({ approvals: approvals.filter((a) => a.status === "pending" && a.requested_by === 1) })],
    // focus
    ["GET", "/api/v1/focus-sessions/active", () => ok({ session: focus })],
    ["POST", "/api/v1/focus-sessions/start", ({ body }) => {
      const input = body as { project_id?: number };
      focus = {
        id: nextId++, user_id: 1, project_id: input.project_id ?? null, task_id: null, time_entry_id: null,
        started_at: iso(Date.now()), ended_at: null, pomodoro_length: 25, short_break_length: 5, long_break_length: 15,
        long_break_interval: 4, cycles_completed: 0, interruptions: 0, notes: null, created_at: iso(Date.now()),
        updated_at: iso(Date.now()), project_name: projects.find((p) => p.id === input.project_id)?.name ?? null, task_name: null,
      };
      return ok({ success: true, session: focus, time_entry: null }, 201);
    }],
    ["POST", "/api/v1/focus-sessions/finish", ({ body }) => {
      if (focus) {
        focus.ended_at = iso(Date.now());
        focus.notes = (body as { notes?: string }).notes ?? null;
      }
      const session = focus;
      focus = null;
      return ok({ success: true, session, summary: { duration_minutes: 25, cycles_completed: session?.cycles_completed ?? 0, interruptions: session?.interruptions ?? 0 } });
    }],
    ["GET", "/api/v1/focus-sessions/summary", () => ok(focusSummary())],
    ["POST", "/api/v1/focus-sessions/:id/cycle", ({ params }) => {
      if (focus && focus.id === Number(params.id)) focus.cycles_completed += 1;
      return ok({ success: true, session: focus, needs_long_break: false, next_break_length: 5 });
    }],
    ["POST", "/api/v1/focus-sessions/:id/interrupt", ({ params, body }) => {
      if (focus && focus.id === Number(params.id)) focus.interruptions += 1;
      void body;
      return ok({ success: true, session: focus });
    }],
  ];
}
