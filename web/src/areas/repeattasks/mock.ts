// The pretend program for the repeating tasks area: `npm run dev`, the walk and tests.
import { ok, paged, problem, type MockRoute } from "../../../mock/handle.ts";
import type { Options, RecurringTask } from "./types/index.ts";

const now = "2026-03-04T10:00:00Z";

export function mock(): MockRoute[] {
  const options: Options = {
    projects: [
      { id: 1, name: "Website rebuild" },
      { id: 2, name: "Mobile app" },
    ],
    users: [
      { id: 1, username: "sam", display_name: "Sam Example" },
      { id: 2, username: "ann", display_name: "Ann Example" },
    ],
  };
  const make = (
    id: number,
    name: string,
    frequency: RecurringTask["frequency"],
    next: string,
    extra: Partial<RecurringTask> = {},
  ): RecurringTask => {
    const assigneeIds = extra.assignee_ids ?? [];
    return {
      id,
      name,
      project_id: 1,
      project_name: "Website rebuild",
      frequency,
      interval: 1,
      next_run_date: next,
      end_date: null,
      task_name_template: name,
      description: null,
      priority: "medium",
      estimated_hours: null,
      assignee_ids: assigneeIds,
      assigned_to: assigneeIds[0] ?? null,
      assignees: options.users
        .filter((u) => assigneeIds.includes(u.id))
        .map((u) => ({ id: u.id, username: u.username, display_name: u.display_name })),
      is_active: true,
      auto_assign: false,
      created_by: 1,
      created_at: now,
      updated_at: now,
      last_created_at: null,
      tasks_created_count: 0,
      ...extra,
    };
  };
  let tasks: RecurringTask[] = [
    make(1, "Weekly team meeting", "weekly", "2026-03-09", {
      interval: 2,
      description: "Prepare the agenda and notes for the weekly meeting.",
      priority: "high",
      estimated_hours: 1.5,
      assignee_ids: [1, 2],
      assignees: [
        { id: 1, username: "sam", display_name: "Sam Example" },
        { id: 2, username: "ann", display_name: "Ann Example" },
      ],
      assigned_to: 1,
      last_created_at: "2026-02-23T10:00:00Z",
      tasks_created_count: 4,
    }),
    make(2, "Monthly report", "monthly", "2026-04-01", {
      description: "Send the monthly summary to the client.",
      project_name: "Mobile app",
      project_id: 2,
      task_name_template: "Report {{month}}",
      estimated_hours: 3,
    }),
    make(3, "Old checklist", "daily", "2026-05-01", {
      is_active: false,
      auto_assign: true,
      tasks_created_count: 1,
      last_created_at: "2026-01-01T10:00:00Z",
    }),
  ];
  const nextId = () => Math.max(0, ...tasks.map((t) => t.id)) + 1;
  const find = (id: string | undefined) => tasks.find((t) => t.id === Number(id));
  const missing = () => problem(404, "Recurring task not found");
  const nextDate = (date: string, frequency: RecurringTask["frequency"], interval: number) => {
    const d = new Date(`${date}T00:00:00Z`);
    if (frequency === "daily") d.setUTCDate(d.getUTCDate() + interval);
    else if (frequency === "weekly") d.setUTCDate(d.getUTCDate() + 7 * interval);
    else if (frequency === "monthly") d.setUTCMonth(d.getUTCMonth() + interval);
    else d.setUTCFullYear(d.getUTCFullYear() + interval);
    return d.toISOString().slice(0, 10);
  };
  return [
    ["GET", "/api/v1/recurring-tasks/options", () => ok(options)],
    [
      "GET",
      "/api/v1/recurring-tasks",
      ({ query }) => {
        const status = query.get("status");
        const project = query.get("project_id");
        const q = (query.get("q") ?? "").trim().toLowerCase();
        const activeOnly = query.get("active_only") !== "false";
        let list = tasks.filter((t) => {
          if (status === "active" && !t.is_active) return false;
          if (status === "inactive" && t.is_active) return false;
          if (!status && activeOnly && !t.is_active) return false;
          if (project && t.project_id !== Number(project)) return false;
          if (q && !t.name.toLowerCase().includes(q)) return false;
          return true;
        });
        const sort = query.get("sort") || "next_run_date";
        const key = sort.replace(/^-/, "") as keyof RecurringTask;
        const direction = sort.startsWith("-") ? -1 : 1;
        list = [...list].sort((a, b) => {
          const va = String(a[key] ?? "");
          const vb = String(b[key] ?? "");
          return (va < vb ? -1 : va > vb ? 1 : 0) * direction;
        });
        const page = paged(list, new URLSearchParams({ ...Object.fromEntries(query), per_page: query.get("per_page") ?? "100" }));
        return ok({ ...page, recurring_tasks: page.items });
      },
    ],
    [
      "POST",
      "/api/v1/recurring-tasks",
      ({ body }) => {
        const input = body as Partial<RecurringTask>;
        if (!input.name || !input.name.trim()) {
          return problem(400, "Enter a name for the recurring task.", {
            code: "validation_error",
            fields: { name: "Enter a name for the recurring task." },
          });
        }
        const project = options.projects.find((p) => p.id === Number(input.project_id));
        if (!project) {
          return problem(400, "Choose a project.", {
            code: "validation_error",
            fields: { project_id: "Choose a project." },
          });
        }
        const assigneeIds = input.assignee_ids ?? [];
        const task = make(nextId(), input.name.trim(), input.frequency ?? "daily", input.next_run_date ?? "2026-03-04", {
          project_id: project.id,
          project_name: project.name,
          interval: Number(input.interval ?? 1),
          end_date: input.end_date ?? null,
          task_name_template: input.task_name_template ?? input.name.trim(),
          description: input.description ?? null,
          priority: input.priority ?? "medium",
          estimated_hours: input.estimated_hours === null || input.estimated_hours === undefined ? null : Number(input.estimated_hours),
          assignee_ids: assigneeIds,
          assigned_to: assigneeIds[0] ?? null,
          assignees: options.users
            .filter((u) => assigneeIds.includes(u.id))
            .map((u) => ({ id: u.id, username: u.username, display_name: u.display_name })),
          auto_assign: Boolean(input.auto_assign),
        });
        tasks = [...tasks, task];
        return ok({ success: true, recurring_task: task }, 201);
      },
    ],
    [
      "GET",
      "/api/v1/recurring-tasks/:id",
      ({ params }) => {
        const task = find(params.id);
        return task ? ok({ recurring_task: task }) : missing();
      },
    ],
    [
      "PUT",
      "/api/v1/recurring-tasks/:id",
      ({ params, body }) => {
        const task = find(params.id);
        if (!task) return missing();
        const input = body as Partial<RecurringTask>;
        const project = options.projects.find((p) => p.id === Number(input.project_id ?? task.project_id));
        const assigneeIds = input.assignee_ids ?? task.assignee_ids;
        Object.assign(task, {
          ...input,
          interval: input.interval !== undefined ? Number(input.interval) : task.interval,
          estimated_hours:
            input.estimated_hours === null || input.estimated_hours === undefined
              ? null
              : Number(input.estimated_hours),
          project_id: project?.id ?? task.project_id,
          project_name: project?.name ?? task.project_name,
          assignee_ids: assigneeIds,
          assigned_to: assigneeIds[0] ?? null,
          assignees: options.users
            .filter((u) => assigneeIds.includes(u.id))
            .map((u) => ({ id: u.id, username: u.username, display_name: u.display_name })),
        });
        return ok({ success: true, recurring_task: task });
      },
    ],
    [
      "DELETE",
      "/api/v1/recurring-tasks/:id",
      ({ params }) => {
        if (!find(params.id)) return missing();
        tasks = tasks.filter((t) => t.id !== Number(params.id));
        return ok({ success: true });
      },
    ],
    [
      "POST",
      "/api/v1/recurring-tasks/:id/toggle",
      ({ params }) => {
        const task = find(params.id);
        if (!task) return missing();
        task.is_active = !task.is_active;
        return ok({ success: true, is_active: task.is_active, recurring_task: task });
      },
    ],
    [
      "POST",
      "/api/v1/recurring-tasks/:id/run-now",
      ({ params }) => {
        const task = find(params.id);
        if (!task) return missing();
        if (!task.is_active) return problem(400, "Recurring task is inactive");
        task.last_created_at = now;
        task.tasks_created_count += 1;
        task.next_run_date = nextDate(task.next_run_date, task.frequency, task.interval);
        return ok({
          success: true,
          task: { id: 100 + task.tasks_created_count, name: task.name },
          last_created_at: task.last_created_at,
          next_run_date: task.next_run_date,
          recurring_task: task,
        });
      },
    ],
  ];
}
