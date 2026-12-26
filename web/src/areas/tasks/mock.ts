// The pretend program for this area: used by `npm run dev`, the walk and tests.
import { ok, problem, type MockRoute } from "../../../mock/handle.ts";
import type {
  Assignee,
  BulkResult,
  ChecklistItem,
  ChecklistState,
  Dependency,
  DependencyType,
  Milestone,
  MilestoneList,
  MilestoneStatus,
  Task,
  TaskDetail,
  TaskHistory,
  TaskListReply,
  TaskOptions,
  TaskTimeEntry,
} from "./types/index.ts";

interface MockDependency {
  id: number;
  task_id: number;
  depends_on_id: number;
  dependency_type: DependencyType;
  created_at: string;
}

interface MockMilestone {
  id: number;
  project_id: number;
  name: string;
  description: string | null;
  due_date: string | null;
  status: MilestoneStatus;
  created_by: number | null;
  created_at: string;
  updated_at: string;
}

const NOW = "2026-03-04T10:00:00Z";
const day = (offset: number) => new Date(Date.parse(`${NOW.slice(0, 10)}T00:00:00Z`) + offset * 86400000).toISOString().slice(0, 10);
const displayName = (name: string) => name;

export function mock(): MockRoute[] {
  const users = [
    { id: 1, username: "sam", display_name: displayName("Sam Example") },
    { id: 2, username: "alex", display_name: displayName("Alex Example") },
    { id: 3, username: "jo", display_name: displayName("Jo Example") },
  ];
  const projects = [
    { id: 1, name: "Harbour lease", code: "HARB", client_id: 1, client_name: "Example Client", status: "active", color: null, billable: true, created_by: 1, can_edit_rates: true },
    { id: 2, name: "Pier works", code: "PIER", client_id: 1, client_name: "Example Client", status: "active", color: null, billable: true, created_by: 1, can_edit_rates: true },
  ];
  const kanban_columns = [
    { project_id: null, key: "todo", label: "To Do", position: 0, is_complete_state: false, wip_limit: null },
    { project_id: null, key: "in_progress", label: "In Progress", position: 1, is_complete_state: false, wip_limit: null },
    { project_id: null, key: "review", label: "Review", position: 2, is_complete_state: false, wip_limit: null },
    { project_id: null, key: "done", label: "Done", position: 3, is_complete_state: true, wip_limit: null },
    { project_id: null, key: "cancelled", label: "Cancelled", position: 4, is_complete_state: false, wip_limit: null },
  ];
  const custom_fields = [
    { field_key: "region", label: "Region", description: "Where the work is", is_mandatory: false },
  ];
  let milestones: MockMilestone[] = [
    { id: 1, project_id: 1, name: "Opening", description: "First phase", due_date: day(20), status: "in_progress", created_by: 1, created_at: NOW, updated_at: NOW },
    { id: 2, project_id: 1, name: "Handover", description: null, due_date: day(-2), status: "missed", created_by: 1, created_at: NOW, updated_at: NOW },
  ];
  let nextTask = 5;
  let nextItem = 6;
  let nextDependency = 2;
  let nextMilestone = 3;
  let settings = { notification_task_assigned: true, notification_task_comments: true };

  const assignees = (ids: number[]): Assignee[] => ids.map((id) => {
    const u = users.find((x) => x.id === id)!;
    return { id, username: u.username, display_name: u.display_name };
  });

  const makeTask = (id: number, projectId: number, name: string, status: string, priority: string, extra: Partial<Task> = {}): Task => {
    const project = projects.find((p) => p.id === projectId)!;
    const ids = extra.assignee_ids ?? [];
    const list = assignees(ids);
    const checklist_total = extra.checklist_total ?? 0;
    const checklist_done = extra.checklist_done ?? 0;
    return {
      id,
      project_id: projectId,
      project_name: project.name,
      project_code: project.code,
      name,
      description: null,
      status,
      status_display: kanban_columns.find((c) => c.key === status)?.label ?? status,
      priority,
      priority_display: priority.charAt(0).toUpperCase() + priority.slice(1),
      priority_class: `priority-${priority}`,
      estimated_hours: null,
      hourly_rate: null,
      due_date: null,
      created_by: 1,
      creator: "Sam Example",
      created_at: NOW,
      updated_at: NOW,
      started_at: status === "todo" ? null : NOW,
      completed_at: status === "done" ? NOW : null,
      color: null,
      tags: null,
      tag_list: [],
      custom_fields: { region: "North" },
      milestone_id: null,
      milestone_name: null,
      default_billable: "project",
      assignee_ids: ids,
      assignees: list,
      assigned_to: list[0]?.id ?? null,
      assigned_user: list[0]?.username ?? null,
      total_hours: 0,
      total_billable_hours: 0,
      progress_percentage: 0,
      is_active: status !== "done" && status !== "cancelled",
      is_overdue: false,
      is_blocked: false,
      blocker_ids: [],
      dependent_ids: [],
      checklist_total,
      checklist_done,
      checklist_progress: checklist_total ? Math.round((checklist_done * 100) / checklist_total) : 0,
      ...extra,
    };
  };

  let tasks: Task[] = [
    makeTask(1, 1, "Review annexes", "in_progress", "high", {
      description: "# Lease review\n\nRead the **schedule** and the annexes.",
      estimated_hours: 8,
      due_date: day(2),
      tags: "lease, review",
      tag_list: ["lease", "review"],
      assignee_ids: [1, 2],
      assignees: assignees([1, 2]),
      assigned_to: 1,
      assigned_user: "sam",
      milestone_id: 1,
      milestone_name: "Opening",
      total_hours: 3.5,
      total_billable_hours: 2,
      progress_percentage: 43.8,
      checklist_total: 2,
      checklist_done: 1,
      checklist_progress: 50,
      dependent_ids: [3],
    }),
    makeTask(2, 1, "Draft the handover", "todo", "medium", { due_date: day(-1), assignee_ids: [2], assignees: assignees([2]), assigned_to: 2, assigned_user: "alex", is_overdue: true }),
    makeTask(3, 1, "Check the pier", "review", "low", { milestone_id: 2, milestone_name: "Handover", assignee_ids: [3], assignees: assignees([3]), assigned_to: 3, assigned_user: "jo" }),
    makeTask(4, 2, "Order materials", "done", "urgent", { total_hours: 4, total_billable_hours: 4, progress_percentage: 100 }),
  ];
  const checklists: Record<number, ChecklistItem[]> = {
    1: [
      { id: 1, task_id: 1, text: "Read the schedule", is_done: true, position: 0, created_at: NOW, updated_at: NOW },
      { id: 2, task_id: 1, text: "List the questions", is_done: false, position: 1, created_at: NOW, updated_at: NOW },
    ],
  };
  const dependencies: MockDependency[] = [
    { id: 1, task_id: 2, depends_on_id: 1, dependency_type: "finish_to_start", created_at: NOW },
  ];
  let entries: TaskTimeEntry[] = [
    { id: 1, user_id: 1, user_name: "Sam Example", work_date: day(-1), start_time: `${day(-1)}T09:00:00Z`, end_time: `${day(-1)}T11:30:00Z`, duration_seconds: 9000, notes: "First pass through the annexes", billable: true },
    { id: 2, user_id: 2, user_name: "Alex Example", work_date: day(0), start_time: `${day(0)}T13:00:00Z`, end_time: `${day(0)}T14:00:00Z`, duration_seconds: 3600, notes: "Questions list", billable: false },
  ];
  let runningTimer: { id: number; task_id: number | null; project_id: number | null } | null = null;

  const statusDisplay = (status: string) => kanban_columns.find((c) => c.key === status)?.label ?? status;
  const find = (id: string | undefined) => tasks.find((task) => task.id === Number(id));
  const missing = () => problem(404, "Task not found");
  const projectOf = (id: number) => projects.find((p) => p.id === id);
  const refresh = (task: Task): Task => {
    const items = checklists[task.id] ?? [];
    const done = items.filter((i) => i.is_done).length;
    const ids = dependencies.filter((d) => d.task_id === task.id).map((d) => d.depends_on_id);
    const dep = dependencies.filter((d) => d.depends_on_id === task.id).map((d) => d.task_id);
    const blocked = ids.some((blockerId) => {
      const blocker = tasks.find((t) => t.id === blockerId);
      return blocker !== undefined && blocker.status !== "done" && blocker.status !== "cancelled";
    });
    return {
      ...task,
      status_display: statusDisplay(task.status),
      project_name: projectOf(task.project_id)?.name ?? task.project_name,
      project_code: projectOf(task.project_id)?.code ?? task.project_code,
      assignees: assignees(task.assignee_ids),
      assigned_to: task.assignee_ids[0] ?? null,
      assigned_user: assignees(task.assignee_ids)[0]?.username ?? null,
      is_active: task.status !== "done" && task.status !== "cancelled",
      is_overdue: task.due_date !== null && task.due_date < day(0) && task.status !== "done" && task.status !== "cancelled",
      is_blocked: blocked,
      blocker_ids: ids,
      dependent_ids: dep,
      checklist_total: items.length,
      checklist_done: done,
      checklist_progress: items.length ? Math.round((done * 100) / items.length) : 0,
    };
  };
  const checklistOf = (taskId: number): ChecklistState => {
    const items = [...(checklists[taskId] ?? [])].sort((a, b) => a.position - b.position || a.id - b.id);
    const done = items.filter((i) => i.is_done).length;
    return { items, total: items.length, done, progress: items.length ? Math.round((done * 100) / items.length) : 0 };
  };
  const blockedBy = (taskId: number): Dependency[] => dependencies
    .filter((d) => d.task_id === taskId)
    .map((d) => {
      const blocker = tasks.find((t) => t.id === d.depends_on_id)!;
      return {
        id: d.id,
        task_id: d.task_id,
        depends_on_id: d.depends_on_id,
        dependency_type: d.dependency_type,
        depends_on_name: blocker.name,
        depends_on_status: blocker.status,
        depends_on_status_display: statusDisplay(blocker.status),
        created_at: d.created_at,
      };
    });
  const detailOf = (task: Task): TaskDetail => {
    const history: TaskHistory[] = [
      { id: 1, action: "created", user_name: "Sam Example", description: `Created task "${task.name}"`, created_at: task.created_at },
    ];
    return {
      task: refresh(task),
      checklist: checklistOf(task.id),
      blocked_by: blockedBy(task.id),
      blocks: dependencies.filter((d) => d.depends_on_id === task.id).map((d) => {
        const other = tasks.find((t) => t.id === d.task_id)!;
        return { id: d.id, task_id: other.id, name: other.name, status: other.status, status_display: statusDisplay(other.status), dependency_type: d.dependency_type };
      }),
      siblings: tasks.filter((t) => t.project_id === task.project_id && t.id !== task.id).map((t) => ({ id: t.id, name: t.name })),
      time_entries: task.id === 1 ? entries : [],
      history,
      permissions: { edit: true, delete: true, manage: true, assign: true },
    };
  };
  const optionsOf = (): TaskOptions => ({
    projects,
    users,
    kanban_columns,
    milestones: milestones.map((m) => ({ id: m.id, project_id: m.project_id, name: m.name })),
    tags: [...new Set(tasks.flatMap((t) => t.tag_list))].sort(),
    custom_fields,
  });
  const milestoneOut = (m: MockMilestone): Milestone => {
    const linked = tasks.filter((t) => t.milestone_id === m.id);
    const done = linked.filter((t) => t.status === "done").length;
    return {
      ...m,
      status_display: { upcoming: "Upcoming", in_progress: "In Progress", completed: "Completed", missed: "Missed" }[m.status],
      task_count: linked.length,
      completed_task_count: done,
      progress_percentage: linked.length ? Math.round((done * 100) / linked.length) : 0,
      is_overdue: m.status !== "completed" && m.due_date !== null && m.due_date < day(0),
    };
  };
  const saveBody = (task: Task, body: Record<string, unknown>): Task => {
    const next: Task = { ...task };
    if (typeof body.name === "string" && body.name.trim()) next.name = body.name.trim();
    if ("description" in body) next.description = body.description === null || body.description === "" ? null : String(body.description);
    if (typeof body.project_id === "number") next.project_id = body.project_id;
    if (typeof body.status === "string" && body.status) next.status = body.status;
    if (typeof body.priority === "string" && body.priority) {
      next.priority = body.priority;
      next.priority_display = body.priority.charAt(0).toUpperCase() + body.priority.slice(1);
    }
    if ("due_date" in body) next.due_date = body.due_date ? String(body.due_date) : null;
    if ("estimated_hours" in body) next.estimated_hours = body.estimated_hours === null || body.estimated_hours === "" ? null : Number(body.estimated_hours);
    if ("hourly_rate" in body) next.hourly_rate = body.hourly_rate === null || body.hourly_rate === "" ? null : Number(body.hourly_rate);
    if ("tags" in body) {
      const text = body.tags === null || body.tags === undefined ? "" : String(body.tags);
      next.tags = text.trim() || null;
      next.tag_list = text.split(",").map((t) => t.trim()).filter(Boolean);
    }
    if ("color" in body) next.color = body.color ? String(body.color) : null;
    if ("default_billable" in body && typeof body.default_billable === "string") next.default_billable = body.default_billable as Task["default_billable"];
    if (Array.isArray(body.assignee_ids)) next.assignee_ids = body.assignee_ids.map(Number);
    if (typeof body.assignee_id === "number") next.assignee_ids = [body.assignee_id];
    if ("milestone_id" in body) {
      next.milestone_id = body.milestone_id === null || body.milestone_id === "" ? null : Number(body.milestone_id);
      next.milestone_name = milestones.find((m) => m.id === next.milestone_id)?.name ?? null;
    }
    if (body.custom_fields && typeof body.custom_fields === "object") {
      const base = next.custom_fields && typeof next.custom_fields === "object" ? next.custom_fields as Record<string, unknown> : {};
      const merged: Record<string, unknown> = { ...base };
      for (const [key, value] of Object.entries(body.custom_fields as Record<string, unknown>)) {
        if (value === null || value === "") delete merged[key];
        else merged[key] = value;
      }
      next.custom_fields = merged as Task["custom_fields"];
    }
    next.updated_at = NOW;
    if (next.status === "done" && !next.completed_at) next.completed_at = NOW;
    if (next.status !== "done") next.completed_at = null;
    return refresh(next);
  };

  return [
    ["GET", "/api/v1/tasks/options", () => ok(optionsOf())],
    ["GET", "/api/v1/tasks/:id", ({ params }) => {
      const task = find(params.id);
      if (!task) return missing();
      return ok(detailOf(task));
    }],
    ["GET", "/api/v1/tasks/deadlines", () => {
      const today = day(0);
      const horizon = day(2);
      const list = tasks
        .map(refresh)
        .filter((task) => task.due_date !== null && task.due_date >= today && task.due_date <= horizon && ["todo", "in_progress", "review"].includes(task.status) && projectOf(task.project_id)?.status === "active")
        .map((task) => ({
          task_id: task.id,
          task_name: task.name,
          project_id: task.project_id,
          project_name: task.project_name,
          due_date: `${task.due_date}T23:59:59Z`,
          priority: task.priority,
          status: task.status,
        }));
      return ok(list);
    }],
    ["GET", "/api/v1/tasks", ({ query }) => {
      const statusRaw = (query.get("status") ?? "").trim();
      const statusParts = statusRaw.split(",").map((s) => s.trim()).filter(Boolean);
      const wantsActive = statusParts.some((s) => ["active", "open"].includes(s.toLowerCase()));
      const exactStatuses = statusParts.filter((s) => !["active", "open"].includes(s.toLowerCase()));
      const mine = ["1", "true", "on", "yes"].includes((query.get("mine") ?? "").toLowerCase());
      const priority = query.get("priority") ?? "";
      const idList = (single: string, plural: string) => {
        const multi = (query.get(plural) ?? "").split(",").map((value) => value.trim()).filter(Boolean).map(Number);
        if (multi.length) return multi;
        return query.get(single) ? [Number(query.get(single))] : [];
      };
      const projectIds = idList("project_id", "project_ids");
      const assignedToIds = idList("assigned_to", "assigned_to_ids");
      const tag = (query.get("tags") ?? "").split(",").map((t) => t.trim()).filter(Boolean);
      const milestone = query.get("milestone_id") ? Number(query.get("milestone_id")) : null;
      const type = query.get("task_type") ?? "";
      const q = (query.get("q") ?? "").toLowerCase();
      const overdue = ["1", "true", "on", "yes"].includes((query.get("overdue") ?? "").toLowerCase());
      let rows = tasks.map(refresh).filter((task) => {
        if (wantsActive && !exactStatuses.length && (task.status === "done" || task.status === "cancelled")) return false;
        if (exactStatuses.length && !exactStatuses.includes(task.status)) return false;
        if (mine && !(task.created_by === 1 || task.assignee_ids.includes(1))) return false;
        if (priority && task.priority !== priority) return false;
        if (projectIds.length && !projectIds.includes(task.project_id)) return false;
        if (assignedToIds.length && !assignedToIds.some((id) => task.assignee_ids.includes(id))) return false;
        if (tag.length && !tag.some((t) => (task.tags ?? "").toLowerCase().includes(t.toLowerCase()))) return false;
        if (milestone !== null && task.milestone_id !== milestone) return false;
        if (type === "assigned" && !task.assignee_ids.includes(1)) return false;
        if (type === "created" && task.created_by !== 1) return false;
        if (overdue && !(task.due_date !== null && task.due_date < day(0) && ["todo", "in_progress", "review"].includes(task.status))) return false;
        if (q && !(`${task.name} ${task.description ?? ""}`.toLowerCase().includes(q))) return false;
        return true;
      });
      const sort = query.get("sort") ?? "";
      if (sort) {
        const key = sort.replace(/^-/, "") as keyof Task;
        const dir = sort.startsWith("-") ? -1 : 1;
        rows = [...rows].sort((a, b) => String(a[key] ?? "").localeCompare(String(b[key] ?? "")) * dir);
      }
      const page = Math.max(1, Number(query.get("page")) || 1);
      const perPage = Math.min(100, Number(query.get("per_page")) || 50);
      const items = rows.slice((page - 1) * perPage, page * perPage);
      const pages = rows.length ? Math.ceil(rows.length / perPage) : 1;
      const counts: Record<string, number> = { todo: 0, in_progress: 0, review: 0, done: 0, cancelled: 0 };
      for (const task of items) counts[task.status] = (counts[task.status] ?? 0) + 1;
      const reply: TaskListReply = {
        items,
        total: rows.length,
        page,
        per_page: perPage,
        tasks: items,
        pagination: {
          page,
          per_page: perPage,
          total: rows.length,
          pages,
          has_next: page * perPage < rows.length,
          has_prev: page > 1,
          next_page: page * perPage < rows.length ? page + 1 : null,
          prev_page: page > 1 ? page - 1 : null,
        },
        counts,
      };
      return ok(reply);
    }],
    ["POST", "/api/v1/tasks", ({ body }) => {
      const input = body as Record<string, unknown>;
      const projectId = Number(input.project_id);
      if (!input.name || !projectId) return problem(400, "Task name and project are required", { code: "validation_error" });
      const task = makeTask(nextTask++, projectId, String(input.name).trim(), typeof input.status === "string" && input.status ? input.status : "todo", typeof input.priority === "string" && input.priority ? input.priority : "medium", {
        description: typeof input.description === "string" && input.description ? input.description : null,
        due_date: typeof input.due_date === "string" && input.due_date ? input.due_date : null,
        estimated_hours: input.estimated_hours !== null && input.estimated_hours !== undefined && input.estimated_hours !== "" ? Number(input.estimated_hours) : null,
        hourly_rate: input.hourly_rate !== null && input.hourly_rate !== undefined && input.hourly_rate !== "" ? Number(input.hourly_rate) : null,
        assignee_ids: Array.isArray(input.assignee_ids) ? input.assignee_ids.map(Number) : [],
        tags: typeof input.tags === "string" && input.tags.trim() ? input.tags.trim() : null,
        tag_list: typeof input.tags === "string" ? input.tags.split(",").map((t) => t.trim()).filter(Boolean) : [],
        color: typeof input.color === "string" && input.color ? input.color : null,
        milestone_id: input.milestone_id ? Number(input.milestone_id) : null,
        milestone_name: input.milestone_id ? milestones.find((m) => m.id === Number(input.milestone_id))?.name ?? null : null,
        default_billable: typeof input.default_billable === "string" ? input.default_billable as Task["default_billable"] : "project",
        custom_fields: (input.custom_fields && typeof input.custom_fields === "object" ? input.custom_fields : {}) as Task["custom_fields"],
      });
      tasks = [...tasks, refresh(task)];
      return ok({ message: "Task created successfully", task: refresh(task) }, 201);
    }],
    ["PUT", "/api/v1/tasks/:id", ({ params, body }) => {
      const task = find(params.id);
      if (!task) return missing();
      const next = saveBody(task, body as Record<string, unknown>);
      tasks = tasks.map((t) => (t.id === task.id ? next : t));
      const moved = next.project_id !== task.project_id ? (entries.filter((entry) => entry.user_id === 1).length) : 0;
      return ok({ message: "Task updated successfully", task: next, entries_moved: moved, entries_stayed: 0 });
    }],
    ["PATCH", "/api/v1/tasks/:id", ({ params, body }) => {
      const task = find(params.id);
      if (!task) return missing();
      const next = saveBody(task, body as Record<string, unknown>);
      tasks = tasks.map((t) => (t.id === task.id ? next : t));
      const moved = next.project_id !== task.project_id ? (entries.filter((entry) => entry.user_id === 1).length) : 0;
      return ok({ message: "Task updated successfully", task: next, entries_moved: moved, entries_stayed: 0 });
    }],
    ["DELETE", "/api/v1/tasks/:id", ({ params }) => {
      const task = find(params.id);
      if (!task) return missing();
      tasks = tasks.filter((t) => t.id !== task.id);
      return ok({ message: "Task deleted successfully" });
    }],
    ["POST", "/api/v1/tasks/:id/status", ({ params, body }) => {
      const task = find(params.id);
      if (!task) return missing();
      const status = String((body as { status?: string }).status ?? "");
      const next = refresh({ ...task, status, updated_at: NOW });
      tasks = tasks.map((t) => (t.id === task.id ? next : t));
      return ok({ success: true, task: next });
    }],
    ["POST", "/api/v1/tasks/:id/priority", ({ params, body }) => {
      const task = find(params.id);
      if (!task) return missing();
      const priority = String((body as { priority?: string }).priority ?? task.priority);
      const next = refresh({ ...task, priority, priority_display: priority.charAt(0).toUpperCase() + priority.slice(1) });
      tasks = tasks.map((t) => (t.id === task.id ? next : t));
      return ok({ success: true, task: next });
    }],
    ["POST", "/api/v1/tasks/:id/assign", ({ params, body }) => {
      const task = find(params.id);
      if (!task) return missing();
      const ids = ((body as { assignee_ids?: unknown[] }).assignee_ids ?? []).map(Number);
      const next = refresh({ ...task, assignee_ids: ids });
      tasks = tasks.map((t) => (t.id === task.id ? next : t));
      return ok({ success: true, task: next });
    }],
    ["POST", "/api/v1/tasks/bulk-delete", ({ body }) => {
      const ids = ((body as { task_ids?: unknown[] }).task_ids ?? []).map(Number);
      tasks = tasks.filter((t) => !ids.includes(t.id));
      const result: BulkResult = { success: true, updated: ids.length, skipped: 0, errors: [], message: `Successfully deleted ${ids.length} task(s)` };
      return ok(result);
    }],
    ["POST", "/api/v1/tasks/bulk-status", ({ body }) => {
      const input = body as { task_ids?: unknown[]; status?: string };
      const ids = (input.task_ids ?? []).map(Number);
      tasks = tasks.map((t) => (ids.includes(t.id) ? refresh({ ...t, status: input.status ?? t.status }) : t));
      const result: BulkResult = { success: true, updated: ids.length, skipped: 0, errors: [], message: `Successfully updated ${ids.length} task(s)` };
      return ok(result);
    }],
    ["POST", "/api/v1/tasks/bulk-priority", ({ body }) => {
      const input = body as { task_ids?: unknown[]; priority?: string };
      const ids = (input.task_ids ?? []).map(Number);
      tasks = tasks.map((t) => (ids.includes(t.id) ? refresh({ ...t, priority: input.priority ?? t.priority }) : t));
      const result: BulkResult = { success: true, updated: ids.length, skipped: 0, errors: [], message: `Successfully updated ${ids.length} task(s)` };
      return ok(result);
    }],
    ["POST", "/api/v1/tasks/bulk-due-date", ({ body }) => {
      const input = body as { task_ids?: unknown[]; due_date?: string };
      const ids = (input.task_ids ?? []).map(Number);
      tasks = tasks.map((t) => (ids.includes(t.id) ? refresh({ ...t, due_date: input.due_date ?? t.due_date }) : t));
      const result: BulkResult = { success: true, updated: ids.length, skipped: 0, errors: [], message: `Successfully updated ${ids.length} task(s)` };
      return ok(result);
    }],
    ["POST", "/api/v1/tasks/bulk-assign", ({ body }) => {
      const input = body as { task_ids?: unknown[]; assignee_ids?: unknown[] };
      const ids = (input.task_ids ?? []).map(Number);
      const people = (input.assignee_ids ?? []).map(Number);
      tasks = tasks.map((t) => (ids.includes(t.id) ? refresh({ ...t, assignee_ids: people }) : t));
      const result: BulkResult = { success: true, updated: ids.length, skipped: 0, errors: [], message: `Successfully assigned ${ids.length} task(s)` };
      return ok(result);
    }],
    ["POST", "/api/v1/tasks/bulk-move-project", ({ body }) => {
      const input = body as { task_ids?: unknown[]; project_id?: number };
      const ids = (input.task_ids ?? []).map(Number);
      tasks = tasks.map((t) => (ids.includes(t.id) ? refresh({ ...t, project_id: Number(input.project_id) }) : t));
      const result: BulkResult = { success: true, updated: ids.length, skipped: 0, errors: [], message: `Successfully moved ${ids.length} task(s)`, entries_left: 0, entries_moved: entries.length, entries_stayed: 0 };
      return ok(result);
    }],
    ["POST", "/api/v1/tasks/:id/checklist", ({ params, body }) => {
      const task = find(params.id);
      if (!task) return missing();
      const text = String((body as { text?: string }).text ?? "").trim();
      if (!text) return problem(400, "Checklist item text is required", { code: "validation_error" });
      const items = checklists[task.id] ?? [];
      const item: ChecklistItem = { id: nextItem++, task_id: task.id, text, is_done: false, position: items.length, created_at: NOW, updated_at: NOW };
      checklists[task.id] = [...items, item];
      tasks = tasks.map((t) => (t.id === task.id ? refresh(t) : t));
      return ok({ success: true, item, checklist: checklistOf(task.id) });
    }],
    ["POST", "/api/v1/tasks/:id/checklist/reorder", ({ params, body }) => {
      const task = find(params.id);
      if (!task) return missing();
      const ids = ((body as { item_ids?: unknown[] }).item_ids ?? []).map(Number);
      const items = checklists[task.id] ?? [];
      const ordered = ids.map((id) => items.find((i) => i.id === id)).filter((i): i is ChecklistItem => i !== undefined);
      ordered.forEach((item, position) => { item.position = position; });
      return ok({ success: true, checklist: checklistOf(task.id) });
    }],
    ["POST", "/api/v1/tasks/checklist/:itemId/toggle", ({ params }) => {
      const itemId = Number(params.itemId);
      for (const list of Object.values(checklists)) {
        const item = list.find((i) => i.id === itemId);
        if (item) {
          item.is_done = !item.is_done;
          item.updated_at = NOW;
          const task = tasks.find((t) => t.id === item.task_id)!;
          tasks = tasks.map((t) => (t.id === task.id ? refresh(t) : t));
          return ok({ success: true, item, checklist: checklistOf(item.task_id) });
        }
      }
      return problem(404, "Checklist item not found");
    }],
    ["POST", "/api/v1/tasks/checklist/:itemId/edit", ({ params, body }) => {
      const itemId = Number(params.itemId);
      const text = String((body as { text?: string }).text ?? "").trim();
      for (const list of Object.values(checklists)) {
        const item = list.find((i) => i.id === itemId);
        if (item) {
          if (text) item.text = text;
          item.updated_at = NOW;
          return ok({ success: true, item, checklist: checklistOf(item.task_id) });
        }
      }
      return problem(404, "Checklist item not found");
    }],
    ["POST", "/api/v1/tasks/checklist/:itemId/delete", ({ params }) => {
      const itemId = Number(params.itemId);
      for (const [key, list] of Object.entries(checklists)) {
        const item = list.find((i) => i.id === itemId);
        if (item) {
          checklists[Number(key)] = list.filter((i) => i.id !== itemId);
          const task = tasks.find((t) => t.id === item.task_id)!;
          tasks = tasks.map((t) => (t.id === task.id ? refresh(t) : t));
          return ok({ success: true, checklist: checklistOf(item.task_id) });
        }
      }
      return problem(404, "Checklist item not found");
    }],
    ["POST", "/api/v1/tasks/:id/dependencies", ({ params, body }) => {
      const task = find(params.id);
      if (!task) return missing();
      const dependsOn = Number((body as { depends_on_id?: number }).depends_on_id);
      if (!dependsOn || dependsOn === task.id) return problem(400, "Select another task of the same project", { code: "validation_error" });
      if (dependencies.some((d) => d.task_id === task.id && d.depends_on_id === dependsOn)) return problem(409, "That dependency already exists");
      dependencies.push({ id: nextDependency++, task_id: task.id, depends_on_id: dependsOn, dependency_type: "finish_to_start", created_at: NOW });
      tasks = tasks.map((t) => (t.id === task.id ? refresh(t) : t));
      return ok({ success: true, blocked_by: blockedBy(task.id) });
    }],
    ["DELETE", "/api/v1/tasks/:id/dependencies/:depId", ({ params }) => {
      const index = dependencies.findIndex((d) => d.id === Number(params.depId) && d.task_id === Number(params.id));
      if (index < 0) return problem(404, "Dependency not found");
      dependencies.splice(index, 1);
      const task = find(params.id);
      if (task) tasks = tasks.map((t) => (t.id === task.id ? refresh(t) : t));
      return ok({ success: true });
    }],
    ["GET", "/api/v1/projects/:projectId/milestones", ({ params }) => {
      const project = projectOf(Number(params.projectId));
      if (!project) return problem(404, "Project not found");
      const list: MilestoneList = {
        project: { id: project.id, name: project.name, code: project.code, client_name: project.client_name, status: project.status },
        milestones: milestones.filter((m) => m.project_id === project.id).map(milestoneOut),
        can_edit: true,
      };
      return ok(list);
    }],
    ["POST", "/api/v1/projects/:projectId/milestones", ({ params, body }) => {
      const input = body as { name?: string; description?: string | null; due_date?: string | null; status?: string };
      const name = (input.name ?? "").trim();
      if (!name) return problem(400, "Name is required", { code: "validation_error" });
      const milestone: MockMilestone = {
        id: nextMilestone++,
        project_id: Number(params.projectId),
        name,
        description: input.description?.trim() || null,
        due_date: input.due_date || null,
        status: (input.status as MilestoneStatus) || "upcoming",
        created_by: 1,
        created_at: NOW,
        updated_at: NOW,
      };
      milestones = [...milestones, milestone];
      return ok({ milestone: milestoneOut(milestone) }, 201);
    }],
    ["GET", "/api/v1/milestones/:id", ({ params }) => {
      const milestone = milestones.find((m) => m.id === Number(params.id));
      if (!milestone) return problem(404, "Milestone not found");
      const project = projectOf(milestone.project_id)!;
      return ok({
        milestone: milestoneOut(milestone),
        project: { id: project.id, name: project.name, code: project.code, client_name: project.client_name, status: project.status },
        can_edit: true,
      });
    }],
    ["PUT", "/api/v1/milestones/:id", ({ params, body }) => {
      const milestone = milestones.find((m) => m.id === Number(params.id));
      if (!milestone) return problem(404, "Milestone not found");
      const input = body as { name?: string; description?: string | null; due_date?: string | null; status?: string };
      if (typeof input.name === "string" && input.name.trim()) milestone.name = input.name.trim();
      if ("description" in input) milestone.description = input.description?.trim() || null;
      if ("due_date" in input) milestone.due_date = input.due_date || null;
      if (typeof input.status === "string" && input.status) milestone.status = input.status as MilestoneStatus;
      milestone.updated_at = NOW;
      return ok({ milestone: milestoneOut(milestone) });
    }],
    ["DELETE", "/api/v1/milestones/:id", ({ params }) => {
      const id = Number(params.id);
      const found = milestones.find((m) => m.id === id);
      if (!found) return problem(404, "Milestone not found");
      milestones = milestones.filter((m) => m.id !== id);
      tasks = tasks.map((t) => (t.milestone_id === id ? refresh({ ...t, milestone_id: null, milestone_name: null }) : t));
      return ok({ success: true });
    }],
    ["GET", "/api/v1/timer/status", () => ok(runningTimer ? { active: true, timer: runningTimer } : { active: false, timer: null })],
    ["POST", "/api/v1/timer/start", ({ body }) => {
      const input = (body ?? {}) as { project_id?: number; task_id?: number };
      runningTimer = { id: nextTask++, task_id: input.task_id ?? null, project_id: input.project_id ?? null };
      return ok({ success: true, message: "Timer started successfully", timer: runningTimer }, 201);
    }],
    ["POST", "/api/v1/timer/stop", () => {
      runningTimer = null;
      return ok({ success: true, message: "Timer stopped successfully" });
    }],
    ["POST", "/api/v1/timer/resume/:id", ({ params }) => {
      const found = entries.find((entry) => entry.id === Number(params.id));
      runningTimer = { id: nextTask++, task_id: found ? 1 : null, project_id: 1 };
      return ok({ success: true, message: "Timer resumed", timer: runningTimer }, 201);
    }],
    ["DELETE", "/api/v1/time-entries/:id", ({ params }) => {
      entries = entries.filter((entry) => entry.id !== Number(params.id));
      return ok({ success: true, message: "Time entry deleted successfully" });
    }],
    ["GET", "/api/v1/settings/tasks", () => ok(settings)],
    ["PUT", "/api/v1/settings/tasks", ({ body }) => {
      settings = { ...settings, ...(body as Partial<typeof settings>) };
      return ok(settings);
    }],
  ];
}
