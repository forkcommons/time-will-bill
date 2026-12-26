// The pretend program for this area: used by `npm run dev`, the walk and tests.
import { ok, problem, type MockRoute } from "../../../mock/handle.ts";
import type {
  ClientOption,
  Issue,
  IssueDetail,
  IssueEditView,
  IssueListReply,
  IssueOptions,
  IssueStats,
  ProjectOption,
  RelatedTask,
  UserOption,
} from "./types/index.ts";

const NOW = "2026-03-04T10:00:00Z";

const STATUS_DISPLAY: Record<string, string> = {
  open: "Open",
  in_progress: "In Progress",
  resolved: "Resolved",
  closed: "Closed",
  cancelled: "Cancelled",
};

const PRIORITY_DISPLAY: Record<string, string> = {
  low: "Low",
  medium: "Medium",
  high: "High",
  urgent: "Urgent",
};

function refresh(issue: Issue): Issue {
  issue.status_display = STATUS_DISPLAY[issue.status] ?? issue.status;
  issue.priority_display = PRIORITY_DISPLAY[issue.priority] ?? issue.priority;
  issue.priority_class = ["low", "medium", "high", "urgent"].includes(issue.priority)
    ? `priority-${issue.priority}`
    : "priority-medium";
  issue.is_open = issue.status === "open" || issue.status === "in_progress";
  issue.is_resolved = issue.status === "resolved";
  issue.is_closed = issue.status === "closed";
  return issue;
}

export function mock(): MockRoute[] {
  const clients: ClientOption[] = [
    { id: 1, name: "Example Client" },
    { id: 2, name: "Harbour Works" },
  ];
  const projects: ProjectOption[] = [
    { id: 1, name: "Harbour lease", client_id: 1, client_name: "Example Client" },
    { id: 2, name: "Pier works", client_id: 1, client_name: "Example Client" },
    { id: 3, name: "Depot", client_id: 2, client_name: "Harbour Works" },
  ];
  const users: UserOption[] = [
    { id: 1, username: "sam", display_name: "Sam Example" },
    { id: 2, username: "ann", display_name: "Ann Example" },
  ];
  const relatedTasks: Record<number, RelatedTask[]> = {
    1: [
      { id: 2, name: "Fix gate", status: "in_progress", status_display: "In Progress" },
      { id: 1, name: "Check latch", status: "todo", status_display: "To Do" },
    ],
  };
  const make = (id: number, title: string, extra: Partial<Issue> = {}): Issue =>
    refresh({
      id,
      client_id: 1,
      client_name: "Example Client",
      project_id: 1,
      project_name: "Harbour lease",
      task_id: null,
      task_name: null,
      title,
      description: "The gate sticks and the latch is loose.",
      status: "open",
      status_display: "Open",
      priority: "medium",
      priority_display: "Medium",
      priority_class: "priority-medium",
      submitted_by_client: false,
      client_submitter_name: null,
      client_submitter_email: null,
      assigned_to: 2,
      assigned_user: "Ann Example",
      created_by: 1,
      creator: "Sam Example",
      created_at: NOW,
      updated_at: NOW,
      resolved_at: null,
      closed_at: null,
      is_open: true,
      is_resolved: false,
      is_closed: false,
      ...extra,
    });
  let issues: Issue[] = [
    make(1, "Broken gate", { priority: "high", priority_display: "High", priority_class: "priority-high" }),
    make(2, "Leaking roof", {
      client_id: 2,
      client_name: "Harbour Works",
      project_id: 3,
      project_name: "Depot",
      status: "resolved",
      status_display: "Resolved",
      resolved_at: "2026-03-03T15:00:00Z",
      priority: "low",
      priority_display: "Low",
      priority_class: "priority-low",
      assigned_to: null,
      assigned_user: null,
      is_open: false,
      is_resolved: true,
    }),
  ];
  let nextId = 3;
  const find = (id: string | undefined) => issues.find((i) => i.id === Number(id));
  const missing = () => problem(404, "Issue not found");
  const stats = (): IssueStats => ({
    total_issues: issues.length,
    open_issues: issues.filter((i) => i.status === "open" || i.status === "in_progress").length,
    resolved_issues: issues.filter((i) => i.status === "resolved").length,
    closed_issues: issues.filter((i) => i.status === "closed").length,
  });
  const options = (): IssueOptions => ({ clients, projects, users, locked_client: null });
  const projectsOf = (clientId: number) => projects.filter((p) => p.client_id === clientId);
  const transitionError = (from: string, to: string): string | null => {
    if (to === "in_progress" && (from === "closed" || from === "cancelled")) {
      return "Cannot mark a closed or cancelled issue as in progress";
    }
    if (to === "resolved" && (from === "closed" || from === "cancelled")) {
      return "Cannot resolve a closed or cancelled issue";
    }
    if (to === "cancelled" && from === "closed") return "Cannot cancel a closed issue";
    return null;
  };
  return [
    ["GET", "/api/v1/issues/options", () => ok(options())],
    ["GET", "/api/v1/issues/stats", () => ok(stats())],
    ["GET", "/api/v1/issues/manage", ({ query }) => {
      const q = (query.get("q") ?? "").trim().toLowerCase();
      const status = query.get("status");
      const priority = query.get("priority");
      const clientId = query.get("client_id");
      const projectId = query.get("project_id");
      const assigned = query.get("assigned_to");
      const sort = query.get("sort") ?? "";
      let rows = issues.filter(
        (i) =>
          (!q || i.title.toLowerCase().includes(q) || (i.description ?? "").toLowerCase().includes(q)) &&
          (!status || i.status === status) &&
          (!priority || i.priority === priority) &&
          (!clientId || String(i.client_id) === clientId) &&
          (!projectId || String(i.project_id) === projectId) &&
          (!assigned || String(i.assigned_to) === assigned),
      );
      if (sort) {
        const key = sort.replace(/^-/, "") as keyof Issue;
        const value = (row: Issue) => String(row[key] ?? "");
        rows = [...rows].sort(
          (a, b) => (value(a) < value(b) ? -1 : value(a) > value(b) ? 1 : 0) * (sort.startsWith("-") ? -1 : 1),
        );
      }
      const page = Number(query.get("page")) || 1;
      const perPage = Math.min(Number(query.get("per_page")) || 25, 100);
      const items = rows.slice((page - 1) * perPage, page * perPage);
      const reply: IssueListReply = { items, total: rows.length, page, per_page: perPage, issues: items, stats: stats() };
      return ok(reply);
    }],
    ["POST", "/api/v1/issues/create", ({ body }) => {
      const input = (body ?? {}) as { title?: string; description?: string; client_id?: number; project_id?: number | null; priority?: string; assigned_to?: number | null };
      const title = (input.title ?? "").trim();
      if (!title) return problem(400, "Title is required.", { fields: { title: "Title is required." } });
      if (!input.client_id) return problem(400, "Client is required.", { fields: { client_id: "Client is required." } });
      const client = clients.find((c) => c.id === Number(input.client_id));
      if (!client) return problem(400, "Invalid client selected.", { fields: { client_id: "Invalid client selected." } });
      const project = input.project_id ? projects.find((p) => p.id === Number(input.project_id)) : null;
      if (input.project_id && (!project || project.client_id !== client.id)) {
        return problem(400, "Invalid project selected.", { fields: { project_id: "Invalid project selected." } });
      }
      const user = input.assigned_to ? users.find((u) => u.id === Number(input.assigned_to)) : null;
      const issue = make(nextId++, title, {
        description: (input.description ?? "").trim() || null,
        client_id: client.id,
        client_name: client.name,
        project_id: project?.id ?? null,
        project_name: project?.name ?? null,
        priority: input.priority ?? "medium",
        assigned_to: user?.id ?? null,
        assigned_user: user?.display_name ?? null,
        created_by: 1,
        creator: "Sam Example",
      });
      issues = [issue, ...issues];
      return ok({ message: "Issue created successfully.", issue }, 201);
    }],
    ["GET", "/api/v1/issues/:id/detail", ({ params }) => {
      const issue = find(params.id);
      if (!issue) return missing();
      const detail: IssueDetail = {
        issue,
        related_tasks: issue.project_id ? relatedTasks[issue.project_id] ?? [] : [],
        projects: projectsOf(issue.client_id),
        users,
      };
      return ok(detail);
    }],
    ["GET", "/api/v1/issues/:id/edit", ({ params }) => {
      const issue = find(params.id);
      if (!issue) return missing();
      const view: IssueEditView = { issue, projects: projectsOf(issue.client_id), users };
      return ok(view);
    }],
    ["POST", "/api/v1/issues/:id/edit", ({ params, body }) => {
      const issue = find(params.id);
      if (!issue) return missing();
      const input = (body ?? {}) as { title?: string; description?: string | null; status?: string; priority?: string; project_id?: number | null; assigned_to?: number | null };
      const title = (input.title ?? "").trim();
      if (!title) return problem(400, "Title is required.", { fields: { title: "Title is required." } });
      if (input.project_id && input.project_id !== issue.project_id) {
        const project = projects.find((p) => p.id === Number(input.project_id));
        if (!project || project.client_id !== issue.client_id) {
          return problem(400, "Project must belong to the same client.", { fields: { project_id: "Project must belong to the same client." } });
        }
      }
      issue.title = title;
      issue.description = (input.description ?? "").trim() || null;
      issue.status = input.status || "open";
      issue.priority = input.priority || "medium";
      issue.project_id = input.project_id ?? null;
      issue.project_name = projects.find((p) => p.id === issue.project_id)?.name ?? null;
      const assigned = input.assigned_to ? users.find((u) => u.id === Number(input.assigned_to)) : null;
      issue.assigned_to = assigned?.id ?? null;
      issue.assigned_user = assigned?.display_name ?? null;
      if (issue.status === "resolved" && !issue.resolved_at) issue.resolved_at = NOW;
      if (issue.status === "closed" && !issue.closed_at) issue.closed_at = NOW;
      issue.updated_at = NOW;
      refresh(issue);
      return ok({ message: "Issue updated successfully.", issue });
    }],
    ["POST", "/api/v1/issues/:id/status", ({ params, body }) => {
      const issue = find(params.id);
      if (!issue) return missing();
      const status = String((body as { status?: string } | null)?.status ?? "").trim();
      if (!status) return problem(400, "Status is required.");
      const conflict = transitionError(issue.status, status);
      if (conflict) return problem(409, conflict);
      issue.status = status;
      if (status === "resolved" && !issue.resolved_at) issue.resolved_at = NOW;
      if (status === "closed" && !issue.closed_at) issue.closed_at = NOW;
      issue.updated_at = NOW;
      refresh(issue);
      return ok({ message: "Issue status updated successfully.", issue });
    }],
    ["POST", "/api/v1/issues/:id/priority", ({ params, body }) => {
      const issue = find(params.id);
      if (!issue) return missing();
      const priority = String((body as { priority?: string } | null)?.priority ?? "").trim();
      if (!priority) return problem(400, "Priority is required.");
      if (!["low", "medium", "high", "urgent"].includes(priority)) {
        return problem(400, "Invalid priority. Must be one of: low, medium, high, urgent");
      }
      issue.priority = priority;
      issue.updated_at = NOW;
      refresh(issue);
      return ok({ message: "Issue priority updated successfully.", issue });
    }],
    ["POST", "/api/v1/issues/:id/assign", ({ params, body }) => {
      const issue = find(params.id);
      if (!issue) return missing();
      const userId = (body as { user_id?: number | null } | null)?.user_id ?? null;
      const user = userId ? users.find((u) => u.id === Number(userId)) : null;
      issue.assigned_to = user?.id ?? null;
      issue.assigned_user = user?.display_name ?? null;
      issue.updated_at = NOW;
      return ok({ message: "Issue assigned successfully.", issue });
    }],
    ["POST", "/api/v1/issues/:id/link-task", ({ params, body }) => {
      const issue = find(params.id);
      if (!issue) return missing();
      const taskId = (body as { task_id?: number } | null)?.task_id;
      if (!taskId) return problem(400, "Please select a task.");
      const task = (relatedTasks[issue.project_id ?? 0] ?? []).find((t) => t.id === Number(taskId));
      if (!task) return problem(400, "Task not found");
      issue.task_id = task.id;
      issue.task_name = task.name;
      issue.updated_at = NOW;
      return ok({ message: "Issue linked to task successfully.", issue });
    }],
    ["POST", "/api/v1/issues/:id/create-task", ({ params, body }) => {
      const issue = find(params.id);
      if (!issue) return missing();
      const projectId = (body as { project_id?: number } | null)?.project_id;
      if (!projectId) return problem(400, "Please select a project.");
      const project = projects.find((p) => p.id === Number(projectId));
      if (!project || project.client_id !== issue.client_id) {
        return problem(400, "Project must belong to the same client");
      }
      issue.task_id = 1;
      issue.task_name = `Issue: ${issue.title}`;
      issue.updated_at = NOW;
      return ok({ message: "Task created from issue successfully.", task_id: 1, issue });
    }],
    ["POST", "/api/v1/issues/:id/delete", ({ params }) => {
      if (!find(params.id)) return missing();
      issues = issues.filter((i) => i.id !== Number(params.id));
      return ok({ message: "Issue deleted successfully." });
    }],
  ];
}
