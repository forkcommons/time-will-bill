// The pretend program for the kanban area: `npm run dev`, the walk and tests.
import { ok, problem, type MockRoute } from "../../../mock/handle.ts";
import type {
  Board,
  BoardTask,
  Column,
  ColumnSpec,
  Options,
  Template,
} from "./types/index.ts";

const NOW = "2026-03-04T10:00:00Z";

export function mock(): MockRoute[] {
  const projects = [
    { id: 1, name: "Website rebuild" },
    { id: 2, name: "Mobile app" },
  ];
  const users = [
    { id: 1, username: "sam", display_name: "Sam Example" },
    { id: 2, username: "ann", display_name: "Ann Example" },
  ];
  const options: Options = { projects, users };
  const column = (
    id: number,
    project_id: number | null,
    key: string,
    label: string,
    icon: string,
    color: string,
    position: number,
    extra: Partial<Column> = {},
  ): Column => ({
    id,
    project_id,
    key,
    label,
    icon,
    color,
    position,
    is_active: true,
    is_system: false,
    is_complete_state: false,
    wip_limit: null,
    created_at: NOW,
    updated_at: NOW,
    ...extra,
  });
  let columns: Column[] = [
    column(1, null, "todo", "To Do", "fas fa-list-check", "secondary", 0, { is_system: true }),
    column(2, null, "in_progress", "In Progress", "fas fa-spinner", "warning", 1, {
      is_system: true,
      wip_limit: 2,
    }),
    column(3, null, "review", "Review", "fas fa-user-check", "info", 2),
    column(4, null, "done", "Done", "fas fa-check-circle", "success", 3, {
      is_system: true,
      is_complete_state: true,
    }),
    column(5, 2, "todo", "Backlog", "fas fa-inbox", "secondary", 0),
    column(6, 2, "in_progress", "Doing", "fas fa-spinner", "warning", 1),
    column(7, 2, "done", "Shipped", "fas fa-check-circle", "success", 2, {
      is_complete_state: true,
    }),
    column(8, null, "testing", "Testing", "fas fa-vial", "info", 4),
  ];
  const specFrom = (c: Column): ColumnSpec => ({
    key: c.key,
    label: c.label,
    icon: c.icon,
    color: c.color,
    position: c.position,
    is_complete_state: c.is_complete_state,
    wip_limit: c.wip_limit,
  });
  let templates: Template[] = [
    {
      id: 1,
      name: "Standard Board",
      description: "A simple four-column board",
      columns: columns.filter((c) => c.project_id === null && c.key !== "testing").map(specFrom),
      column_count: 4,
      created_by: 1,
      created_at: NOW,
      updated_at: NOW,
    },
  ];
  const priorityTitle = (p: string) => p.charAt(0).toUpperCase() + p.slice(1);
  const task = (
    id: number,
    project_id: number,
    name: string,
    status: string,
    priority: string,
    extra: Partial<BoardTask> = {},
  ): BoardTask => ({
    id,
    project_id,
    project_name: project_id === 1 ? "Website rebuild" : "Mobile app",
    project_code: project_id === 1 ? "WEBS" : "MOBI",
    name,
    description: "Short details about the work.",
    status,
    priority,
    priority_display: priorityTitle(priority),
    priority_class: `priority-${priority}`,
    due_date: null,
    is_overdue: false,
    estimated_hours: null,
    progress_percentage: 0,
    created_at: NOW,
    assignees: [],
    assignee_ids: [],
    checklist_total: 0,
    checklist_done: 0,
    ...extra,
  });
  const tasks: BoardTask[] = [
    task(1, 1, "Design the header", "todo", "medium", {
      due_date: "2026-03-10",
      estimated_hours: 4,
      progress_percentage: 25,
      assignee_ids: [1],
      assignees: [{ id: 1, username: "sam", display_name: "Sam Example" }],
      checklist_total: 3,
      checklist_done: 2,
    }),
    task(2, 1, "Build the form", "in_progress", "urgent", {
      due_date: "2026-03-06",
      estimated_hours: 8,
      progress_percentage: 50,
      assignee_ids: [1, 2],
      assignees: [
        { id: 1, username: "sam", display_name: "Sam Example" },
        { id: 2, username: "ann", display_name: "Ann Example" },
      ],
      checklist_total: 4,
      checklist_done: 1,
    }),
    task(3, 1, "Review copy", "review", "high", {
      due_date: "2026-03-12",
      estimated_hours: 2,
      assignee_ids: [2],
      assignees: [{ id: 2, username: "ann", display_name: "Ann Example" }],
    }),
    task(4, 2, "Set up the shop", "in_progress", "high", {
      due_date: "2026-03-08",
      estimated_hours: 6,
      progress_percentage: 60,
      assignee_ids: [1],
      assignees: [{ id: 1, username: "sam", display_name: "Sam Example" }],
    }),
    task(5, 2, "Launch checklist", "done", "low", {
      due_date: "2026-03-01",
      estimated_hours: 3,
      progress_percentage: 100,
      assignee_ids: [2],
      assignees: [{ id: 2, username: "ann", display_name: "Ann Example" }],
    }),
    task(6, 2, "Fix the banner", "todo", "urgent", {
      due_date: "2026-03-02",
      is_overdue: true,
      estimated_hours: 1,
    }),
    task(7, 1, "Check the photos", "in_progress", "medium", {
      estimated_hours: 2,
      assignee_ids: [2],
      assignees: [{ id: 2, username: "ann", display_name: "Ann Example" }],
    }),
  ];
  const nextId = (list: { id: number }[]) => Math.max(0, ...list.map((x) => x.id)) + 1;
  const findColumn = (id: string | undefined) => columns.find((c) => c.id === Number(id));
  const scopeColumns = (projectId: number | null) =>
    columns.filter((c) => c.project_id === projectId).sort((a, b) => a.position - b.position);

  return [
    ["GET", "/api/v1/kanban/options", () => ok(options)],
    [
      "GET",
      "/api/v1/kanban/board",
      ({ query }) => {
        const pids = (query.get("project_ids") ?? "")
          .split(",")
          .map((x) => Number(x.trim()))
          .filter((x) => x > 0);
        const uids = (query.get("user_ids") ?? "")
          .split(",")
          .map((x) => Number(x.trim()))
          .filter((x) => x > 0);
        let cols =
          pids.length === 1
            ? columns.filter((c) => c.project_id === pids[0] && c.is_active)
            : columns.filter((c) => c.project_id === null && c.is_active);
        if (cols.length === 0) cols = columns.filter((c) => c.project_id === null && c.is_active);
        cols = [...cols].sort((a, b) => a.position - b.position);
        const weight: Record<string, number> = { urgent: 4, high: 3, medium: 2, low: 1 };
        const list = tasks
          .filter((t) => (!pids.length || pids.includes(t.project_id)))
          .filter((t) => (!uids.length || t.assignee_ids.some((id) => uids.includes(id))))
          .sort(
            (a, b) =>
              (weight[b.priority] ?? 0) - (weight[a.priority] ?? 0) ||
              (a.due_date ?? "9999").localeCompare(b.due_date ?? "9999"),
          );
        const board: Board = {
          columns: cols,
          tasks: list,
          projects,
          users,
          active_timer_task_id: 2,
        };
        return ok(board);
      },
    ],
    [
      "GET",
      "/api/v1/kanban/columns",
      ({ query }) => {
        const project = query.get("project_id");
        const projectId = project ? Number(project) : null;
        return ok({ columns: scopeColumns(projectId) });
      },
    ],
    [
      "GET",
      "/api/v1/kanban/columns/:id",
      ({ params }) => {
        const found = findColumn(params.id);
        return found ? ok({ column: found }) : problem(404, "Kanban column not found");
      },
    ],
    [
      "POST",
      "/api/v1/kanban/columns",
      ({ body }) => {
        const input = body as Partial<Column>;
        const label = String(input.label ?? "").trim();
        const key = String(input.key ?? "").trim().toLowerCase().replace(/ /g, "_");
        if (!label || !key) {
          return problem(400, "Enter a label and a key for the column.", {
            code: "validation_error",
            fields: { label: "Enter a label for the column.", key: "Enter a key for the column." },
          });
        }
        const projectId = input.project_id === null || input.project_id === undefined ? null : Number(input.project_id);
        if (columns.some((c) => c.project_id === projectId && c.key === key)) {
          return problem(409, `A column with key "${key}" already exists`, { code: "conflict" });
        }
        const scope = scopeColumns(projectId);
        const made = column(
          nextId(columns),
          projectId,
          key,
          label,
          input.icon || "fas fa-circle",
          input.color || "secondary",
          input.position ?? (scope.length ? Math.max(...scope.map((c) => c.position)) + 1 : 0),
          {
            wip_limit: input.wip_limit && Number(input.wip_limit) >= 1 ? Number(input.wip_limit) : null,
            is_complete_state: Boolean(input.is_complete_state),
          },
        );
        columns = [...columns, made];
        return ok({ message: "Column created successfully", column: made }, 201);
      },
    ],
    [
      "PATCH",
      "/api/v1/kanban/columns/:id",
      ({ params, body }) => {
        const found = findColumn(params.id);
        if (!found) return problem(404, "Kanban column not found");
        const input = body as Partial<Column>;
        if (input.label !== undefined && !input.label.trim()) {
          return problem(400, "Enter a label for the column.", {
            code: "validation_error",
            fields: { label: "Enter a label for the column." },
          });
        }
        if (input.label !== undefined) found.label = input.label.trim();
        if (input.key !== undefined) found.key = String(input.key).trim().toLowerCase().replace(/ /g, "_");
        if (input.icon !== undefined) found.icon = input.icon;
        if (input.color !== undefined) found.color = input.color;
        if (input.position !== undefined && input.position !== null) found.position = Number(input.position);
        if (input.is_active !== undefined && input.is_active !== null) found.is_active = Boolean(input.is_active);
        if (input.is_complete_state !== undefined && input.is_complete_state !== null)
          found.is_complete_state = Boolean(input.is_complete_state);
        if (input.wip_limit !== undefined) {
          found.wip_limit = input.wip_limit && Number(input.wip_limit) >= 1 ? Number(input.wip_limit) : null;
        }
        found.updated_at = NOW;
        return ok({ message: "Column updated successfully", column: found });
      },
    ],
    [
      "POST",
      "/api/v1/kanban/columns/:id/toggle",
      ({ params }) => {
        const found = findColumn(params.id);
        if (!found) return problem(404, "Kanban column not found");
        found.is_active = !found.is_active;
        return ok({ success: true, is_active: found.is_active, column: found });
      },
    ],
    [
      "DELETE",
      "/api/v1/kanban/columns/:id",
      ({ params }) => {
        const found = findColumn(params.id);
        if (!found) return problem(404, "Kanban column not found");
        if (found.is_system) return problem(400, "Cannot delete system column", { code: "validation_error" });
        const used = tasks.filter(
          (t) => t.status === found.key && (found.project_id === null || t.project_id === found.project_id),
        ).length;
        if (used > 0) {
          return problem(
            409,
            `Cannot delete column with ${used} task(s). Move or delete tasks first.`,
            { code: "conflict" },
          );
        }
        columns = columns.filter((c) => c.id !== found.id);
        return ok({ message: "Column deleted successfully" });
      },
    ],
    [
      "POST",
      "/api/v1/kanban/columns/reorder",
      ({ body }) => {
        const input = body as { column_ids?: number[]; project_id?: number | null };
        const ids = input.column_ids ?? [];
        if (!ids.length) return problem(400, "column_ids must be a non-empty list", { code: "validation_error" });
        const projectId = input.project_id === undefined || input.project_id === null ? null : Number(input.project_id);
        ids.forEach((id, position) => {
          const found = columns.find((c) => c.id === id && c.project_id === projectId);
          if (found) found.position = position;
        });
        return ok({ success: true, message: "Columns reordered successfully" });
      },
    ],
    ["GET", "/api/v1/kanban/templates", () => ok({ templates })],
    [
      "POST",
      "/api/v1/kanban/templates",
      ({ body }) => {
        const input = body as { name?: string; description?: string | null; project_id?: number | null };
        const name = String(input.name ?? "").trim();
        if (!name) {
          return problem(400, "Enter a name for the template.", {
            code: "validation_error",
            fields: { name: "Enter a name for the template." },
          });
        }
        if (templates.some((t) => t.name.toLowerCase() === name.toLowerCase())) {
          return problem(409, "A template with that name already exists", { code: "conflict" });
        }
        const projectId = input.project_id === undefined || input.project_id === null ? null : Number(input.project_id);
        const source = scopeColumns(projectId);
        if (!source.length) {
          return problem(400, "There are no columns to save for this board", { code: "validation_error" });
        }
        const made: Template = {
          id: nextId(templates),
          name,
          description: input.description?.trim() || null,
          columns: source.map(specFrom),
          column_count: source.length,
          created_by: 1,
          created_at: NOW,
          updated_at: NOW,
        };
        templates = [...templates, made];
        return ok(
          { success: true, message: `Template "${name}" saved with ${source.length} columns`, template: made },
          201,
        );
      },
    ],
    [
      "POST",
      "/api/v1/kanban/templates/:id/apply",
      ({ params, body }) => {
        const template = templates.find((t) => t.id === Number(params.id));
        if (!template) return problem(404, "Board template not found");
        const input = body as { project_id?: number | null; replace?: boolean };
        const projectId = input.project_id === undefined || input.project_id === null ? null : Number(input.project_id);
        if (input.replace) columns = columns.filter((c) => c.project_id !== projectId);
        const existing = new Set(scopeColumns(projectId).map((c) => c.key));
        let created = 0;
        template.columns.forEach((spec, index) => {
          if (!spec.key || existing.has(spec.key)) return;
          const made = column(
            nextId(columns),
            projectId,
            spec.key,
            spec.label || spec.key,
            spec.icon || "fas fa-circle",
            spec.color || "secondary",
            spec.position ?? index,
            { is_complete_state: spec.is_complete_state, wip_limit: spec.wip_limit },
          );
          columns = [...columns, made];
          existing.add(spec.key);
          created += 1;
        });
        return ok({
          success: true,
          created,
          message: created
            ? `Applied template: ${created} columns added`
            : "Template applied; no new columns were needed",
          template: { ...template, columns: undefined },
        });
      },
    ],
    [
      "DELETE",
      "/api/v1/kanban/templates/:id",
      ({ params }) => {
        const template = templates.find((t) => t.id === Number(params.id));
        if (!template) return problem(404, "Board template not found");
        templates = templates.filter((t) => t.id !== template.id);
        return ok({ success: true, message: `Template "${template.name}" deleted` });
      },
    ],
  ];
}
