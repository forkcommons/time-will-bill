// The pretend program for the projects area: `npm run dev`, the walk and tests.
import { ok, paged, problem, type MockRoute } from "../../../mock/handle.ts";
import type {
  Attachment, ClientOption, CustomFieldDef, Dashboard, EntriesOverview, ExpenseCategoryOption, Fee,
  Health, Milestone, PersonOption, Project, ProjectDetail, ProjectMember, ProjectCost, RateOverride,
} from "./types/index.ts";

type Body = Record<string, unknown>;

const now = "2026-03-04T10:00:00Z";
const num = (v: unknown, fallback = 0): number => (typeof v === "number" ? v : typeof v === "string" && v !== "" ? Number(v) : fallback);

function makeProject(id: number, name: string, over: Partial<Project> = {}): Project {
  return {
    id, name, code: "WEB", code_display: "WEB", client_id: 1, client: "Example Client", quote_id: null,
    description: "A sample project.", billable: true, is_fixed_fee: true, billing_type: "fixed", hourly_rate: 95,
    billing_ref: "PO-2026-1", status: "active", estimated_hours: 40, budget_amount: 5000, budget_threshold_percent: 80,
    custom_fields: { region: "North" }, created_at: now, updated_at: now, last_used_at: now, archived_at: null,
    archived_by: null, archived_reason: null, color: "#1B4D89", is_archived: false, total_hours: 12.5,
    total_billable_hours: 10.5, estimated_cost: 1000, budget_consumed_amount: 1000, budget_threshold_exceeded: false,
    total_costs: 120, total_billable_costs: 90, total_project_value: 1710, is_favorite: true, can_edit: true,
    can_delete: true, can_archive: true, ...over,
  };
}

export function mock(): MockRoute[] {
  let projects: Project[] = [
    makeProject(1, "Website rebuild"),
    makeProject(2, "Mobile app", { code: "APP", code_display: "APP", is_fixed_fee: false, billing_type: "hourly" }),
    makeProject(3, "Old intranet", { status: "archived", is_archived: true, archived_at: "2026-02-01T09:00:00Z", archived_by: 1, archived_reason: "Project completed successfully", code: "OLD", code_display: "OLD" }),
  ];

  const clients: ClientOption[] = [
    { id: 1, name: "Example Client", billable: true, default_hourly_rate: 85 },
    { id: 2, name: "Internal Work", billable: false, default_hourly_rate: null },
  ];
  const defs: CustomFieldDef[] = [
    { id: 1, field_key: "region", label: "Region", description: "Sales region", is_mandatory: false, order: 1 },
  ];
  const people: PersonOption[] = [
    { id: 1, username: "sam", name: "Sam Example" },
    { id: 2, username: "ann", name: "Ann Example" },
  ];
  const categories: ExpenseCategoryOption[] = [
    { id: 1, name: "Hosting", code: "hosting" },
    { id: 2, name: "Equipment", code: "equipment" },
    { id: 3, name: "Travel", code: "travel" },
  ];

  const costs: ProjectCost[] = [
    { id: 1, project_id: 1, user_id: 1, user: "sam", description: "Hosting", category: "hosting", category_id: 1, category_name: "Hosting", amount: 60, currency_code: "EUR", billable: true, invoiced: false, invoice_id: null, invoice_item_id: null, recurring_cost_id: 1, cost_date: "2026-03-01", notes: null, receipt_path: null, created_at: now, updated_at: now, project: "Website rebuild" },
    { id: 2, project_id: 1, user_id: 1, user: "sam", description: "Cables", category: "equipment", category_id: 2, category_name: "Equipment", amount: 60, currency_code: "EUR", billable: true, invoiced: false, invoice_id: null, invoice_item_id: null, recurring_cost_id: null, cost_date: "2026-02-20", notes: null, receipt_path: null, created_at: now, updated_at: now, project: "Website rebuild" },
    { id: 3, project_id: 1, user_id: 1, user: "sam", description: "Coffee", category: "travel", category_id: 3, category_name: "Travel", amount: 12, currency_code: "EUR", billable: false, invoiced: false, invoice_id: null, invoice_item_id: null, recurring_cost_id: null, cost_date: "2026-02-15", notes: null, receipt_path: null, created_at: now, updated_at: now, project: "Website rebuild" },
  ];
  const rates: RateOverride[] = [
    { id: 1, project_id: 1, user_id: 2, username: "ann", user_display_name: "Ann Example", hourly_rate: 110, effective_from: "2026-01-01", effective_to: null, created_at: now, updated_at: now },
  ];
  const fees: Fee[] = [
    { id: 1, project_id: 1, name: "Design stage", fee_date: "2026-01-15", amount: 1200, invoice_id: 1, invoice_item_id: 1, is_billed: true, invoice_number: "INV-2026-001", created_by: 1, created_at: now },
    { id: 2, project_id: 1, name: "Build stage", fee_date: "2026-02-15", amount: 1500, invoice_id: null, invoice_item_id: null, is_billed: false, invoice_number: null, created_by: 1, created_at: now },
  ];
  let milestones: Milestone[] = [
    { id: 1, project_id: 1, name: "Kickoff", description: null, due_date: "2026-02-01", status: "completed", created_by: 1, created_at: now, updated_at: now, is_overdue: false },
    { id: 2, project_id: 1, name: "Launch", description: null, due_date: "2026-04-15", status: "upcoming", created_by: 1, created_at: now, updated_at: now, is_overdue: false },
  ];
  let attachments: Attachment[] = [
    { id: 1, project_id: 1, filename: "project_attachments/spec.pdf", original_filename: "spec.pdf", file_size: 20480, file_size_display: "20 KB", mime_type: "application/pdf", description: "Contract", is_visible_to_client: true, uploaded_by: 1, uploader: "sam", uploaded_at: now, file_extension: ".pdf", is_image: false, is_pdf: true, is_document: false, download_url: "/api/v1/projects/attachments/1/download" },
  ];
  let members: ProjectMember[] = [
    { user_id: 1, username: "sam", full_name: "Sam Example", role: "member" },
    { user_id: 2, username: "ann", full_name: "Ann Example", role: "member" },
  ];

  const find = (id: string | undefined) => projects.find((p) => p.id === Number(id));
  const missing = () => problem(404, "Project not found");

  const detail = (p: Project): ProjectDetail => ({
    project: p,
    entries: [
      { id: 1, project_id: p.id, project_name: p.name, user_id: 1, user_name: "Sam Example", task_id: 1, task_name: "Design", work_date: "2026-03-03", start_time: "2026-03-03T09:00:00Z", end_time: "2026-03-03T11:30:00Z", duration_seconds: 9000, notes: "First pass", billable: true, billable_rate: 95, invoice_number: null, paid: false, source: "manual" },
      { id: 2, project_id: p.id, project_name: p.name, user_id: 2, user_name: "Ann Example", task_id: 2, task_name: "Build", work_date: "2026-03-02", start_time: "2026-03-02T13:00:00Z", end_time: "2026-03-02T15:00:00Z", duration_seconds: 7200, notes: null, billable: true, billable_rate: 110, invoice_number: null, paid: false, source: "manual" },
    ],
    time_entries_pagination: { page: 1, per_page: 25, total: 2, pages: 1, has_next: false, has_prev: false, next_page: null, prev_page: null },
    tasks: [
      { id: 1, name: "Design", description: "Wireframes", status: "done", priority: "high", estimated_hours: 16, hourly_rate: 95, due_date: "2026-02-20", created_at: now, assignee_ids: [1] },
      { id: 2, name: "Build", description: null, status: "in_progress", priority: "medium", estimated_hours: 24, hourly_rate: null, due_date: "2026-03-20", created_at: now, assignee_ids: [2] },
    ],
    comments: [
      { id: 1, content: "The client liked the first draft.", user_id: 1, user_name: "Sam Example", is_internal: true, is_client_comment: false, parent_id: null, created_at: now, updated_at: now },
    ],
    recent_costs: costs.filter((c) => c.project_id === p.id).slice(0, 5),
    total_costs_count: costs.filter((c) => c.project_id === p.id).length,
    user_totals: [
      { user_id: 1, name: "Sam Example", total_hours: 2.5 },
      { user_id: 2, name: "Ann Example", total_hours: 2 },
    ],
    fees: p.is_fixed_fee ? fees.filter((f) => f.project_id === p.id) : [],
    fees_total: p.is_fixed_fee ? fees.filter((f) => f.project_id === p.id).reduce((s, f) => s + f.amount, 0) : 0,
    goods_total: 80,
    goods_billable_total: 80,
    goods_count: 2,
    attachments: attachments.filter((a) => a.project_id === p.id),
    milestones: milestones.filter((m) => m.project_id === p.id),
    rate_overrides: rates.filter((r) => r.project_id === p.id),
  });

  const makeHealth = (p: Project): Health => ({
    status: "green",
    budget: { amount: p.budget_amount ?? 0, consumed: p.budget_consumed_amount, burn_percent: 20 },
    tasks: { total: 2, done: 1, overdue: 0, completion_percent: 50 },
    hours: { tracked: p.total_hours, budget: p.estimated_hours, remaining: p.estimated_hours === null ? null : Math.max(0, p.estimated_hours - p.total_hours) },
    milestones: { total: 2, upcoming: 1, missed: 0, completed: 1 },
    contributors: [{ id: 1, name: "Sam Example", hours: 2.5 }],
    overdue_tasks: [],
    weekly_spend: [{ week: "2026-W09", amount: 237.5 }, { week: "2026-W10", amount: 220 }],
  });

  const makeDashboard = (p: Project): Dashboard => ({
    project: p,
    period: "all",
    budget_data: { budget_amount: p.budget_amount ?? 0, consumed_amount: p.budget_consumed_amount, remaining_amount: (p.budget_amount ?? 0) - p.budget_consumed_amount, percentage: 20, threshold_exceeded: false, estimated_hours: p.estimated_hours ?? 0, actual_hours: p.total_hours, remaining_hours: (p.estimated_hours ?? 0) - p.total_hours, hours_percentage: 31.3 },
    task_stats: { total: 2, by_status: { done: 1, in_progress: 1 }, completed: 1, in_progress: 1, todo: 0, completion_rate: 50, overdue: 0 },
    team_contributions: [{ user_id: 1, username: "Sam Example", total_hours: 2.5, entry_count: 1, task_count: 1, percentage: 55.6 }],
    timeline_data: [{ date: "2026-03-02", hours: 2 }, { date: "2026-03-03", hours: 2.5 }],
    cost_data: { total_costs: p.total_costs, billable_costs: p.total_billable_costs, by_category: [{ category: "Hosting", total_amount: 60, count: 1 }] },
    recent_activities: [{ id: 1, action: "created", description: `Created project "${p.name}"`, user_name: "Sam Example", created_at: now }],
  });

  const makeOverview = (p: Project): EntriesOverview => ({
    groups: [
      {
        date: "2026-03-03",
        entries: [detail(p).entries[0]!],
        total_hours: 2.5,
      },
      {
        date: "2026-03-02",
        entries: [detail(p).entries[1]!],
        total_hours: 2,
      },
    ],
    total_hours: 4.5,
    total_entries: 2,
  });

  return [
    // Pickers and static routes first, so that they win over `:id`.
    ["GET", "/api/v1/projects/clients", () => ok({ clients })],
    ["GET", "/api/v1/projects/custom-fields", () => ok({ custom_fields: defs })],
    ["GET", "/api/v1/projects/people", () => ok({ people })],
    ["GET", "/api/v1/projects/expense-categories", () => ok({ expense_categories: categories })],
    ["GET", "/api/v1/projects/trackable", () => ok({ projects })],
    ["GET", "/api/v1/projects/export", () => ok({ ok: true })],
    ["GET", "/api/v1/projects", ({ query }) => {
      const status = query.get("status") ?? "active";
      const q = (query.get("q") ?? "").toLowerCase();
      const client = Number(query.get("client_id")) || 0;
      const billing = query.get("billing_type") ?? "";
      const favorites = query.get("favorites") === "true";
      const rows = projects.filter((p) =>
        (status === "all" || !status || p.status === status) &&
        (!q || p.name.toLowerCase().includes(q) || (p.description ?? "").toLowerCase().includes(q)) &&
        (!client || p.client_id === client) &&
        (!billing || p.billing_type === billing) &&
        (!favorites || p.is_favorite));
      const page = paged(rows, query);
      const pages = Math.max(1, Math.ceil(page.total / page.per_page));
      return ok({
        ...page,
        projects: page.items,
        pagination: { page: page.page, per_page: page.per_page, total: page.total, pages, has_next: page.page < pages, has_prev: page.page > 1, next_page: page.page < pages ? page.page + 1 : null, prev_page: page.page > 1 ? page.page - 1 : null },
      });
    }],
    ["POST", "/api/v1/projects", ({ body }) => {
      const b = (body ?? {}) as Body;
      const id = Math.max(0, ...projects.map((p) => p.id)) + 1;
      const p = makeProject(id, String(b.name ?? "New project"), {
        client_id: num(b.client_id, 1), client: clients.find((c) => c.id === num(b.client_id, 1))?.name ?? "Example Client",
        code: typeof b.code === "string" && b.code ? b.code.toUpperCase() : null, code_display: typeof b.code === "string" && b.code ? b.code.toUpperCase() : "NEWP",
        billing_type: (b.billing_type === "fixed" || b.billing_type === "nonbillable" ? b.billing_type : "hourly") as Project["billing_type"],
        is_fixed_fee: b.billing_type === "fixed", billable: b.billing_type !== "nonbillable",
        hourly_rate: b.hourly_rate === null || b.hourly_rate === undefined || b.hourly_rate === "" ? null : num(b.hourly_rate),
        budget_amount: b.budget_amount === null || b.budget_amount === undefined || b.budget_amount === "" ? null : num(b.budget_amount),
        description: typeof b.description === "string" ? b.description : null,
        billing_ref: typeof b.billing_ref === "string" && b.billing_ref ? b.billing_ref : null,
        color: typeof b.color === "string" && b.color ? b.color : null,
        custom_fields: (b.custom_fields ?? {}) as Record<string, unknown>,
        total_hours: 0, total_billable_hours: 0, estimated_cost: null, budget_consumed_amount: 0, total_costs: 0, total_billable_costs: 0, total_project_value: 0,
        is_favorite: false, status: "active", is_archived: false, archived_at: null, archived_by: null, archived_reason: null,
      });
      projects = [...projects, p];
      return ok({ message: "Project created successfully", project: p }, 201);
    }],
    ["POST", "/api/v1/projects/bulk-delete", ({ body }) => {
      const ids = ((body as { project_ids?: number[] }).project_ids ?? []).map(Number);
      const before = projects.length;
      projects = projects.filter((p) => !ids.includes(p.id));
      return ok({ deleted_count: before - projects.length, skipped_count: 0, errors: [] });
    }],
    ["POST", "/api/v1/projects/bulk-status-change", ({ body }) => {
      const b = body as { project_ids?: number[]; new_status?: string; archive_reason?: string };
      const ids = (b.project_ids ?? []).map(Number);
      projects = projects.map((p) => ids.includes(p.id) ? {
        ...p,
        status: (b.new_status ?? p.status) as Project["status"],
        is_archived: b.new_status === "archived",
        archived_at: b.new_status === "archived" ? now : null,
        archived_reason: b.new_status === "archived" ? (b.archive_reason || null) : null,
      } : p);
      return ok({ updated_count: ids.length, errors: [] });
    }],
    ["GET", "/api/v1/projects/attachments/:attachment_id/download", () => ok({ ok: true })],
    ["DELETE", "/api/v1/projects/attachments/:attachment_id", ({ params }) => {
      attachments = attachments.filter((a) => a.id !== Number(params.attachment_id));
      return ok({ message: "Attachment deleted successfully" });
    }],
    ["GET", "/api/v1/projects/:id", ({ params, query }) => {
      const p = find(params.id);
      if (!p) return missing();
      const page = Number(query.get("page")) || 1;
      const per = Number(query.get("per_page")) || 25;
      const d = detail(p);
      return ok({ ...d, entries: d.entries.slice((page - 1) * per, page * per), time_entries_pagination: { ...d.time_entries_pagination, page, per_page: per } });
    }],
    ["PUT", "/api/v1/projects/:id", ({ params, body }) => {
      const p = find(params.id);
      if (!p) return missing();
      const b = (body ?? {}) as Body;
      if (typeof b.name === "string") p.name = b.name;
      if (typeof b.code === "string") { p.code = b.code ? b.code.toUpperCase() : null; p.code_display = p.code ?? "PROJ"; }
      if (b.client_id !== undefined) { p.client_id = num(b.client_id, p.client_id); p.client = clients.find((c) => c.id === p.client_id)?.name ?? p.client; }
      if (b.description !== undefined) p.description = b.description === null ? null : String(b.description);
      if (typeof b.billing_type === "string") { p.billing_type = b.billing_type as Project["billing_type"]; p.is_fixed_fee = b.billing_type === "fixed"; p.billable = b.billing_type !== "nonbillable"; }
      if (b.hourly_rate !== undefined) p.hourly_rate = b.hourly_rate === null || b.hourly_rate === "" ? null : num(b.hourly_rate);
      if (b.billing_ref !== undefined) p.billing_ref = b.billing_ref === null || b.billing_ref === "" ? null : String(b.billing_ref);
      if (b.budget_amount !== undefined) p.budget_amount = b.budget_amount === null || b.budget_amount === "" ? null : num(b.budget_amount);
      if (b.budget_threshold_percent !== undefined && b.budget_threshold_percent !== null) p.budget_threshold_percent = num(b.budget_threshold_percent, p.budget_threshold_percent);
      if (b.color !== undefined) p.color = b.color === null || b.color === "" ? null : String(b.color);
      if (b.custom_fields !== undefined && b.custom_fields !== null) p.custom_fields = b.custom_fields as Record<string, unknown>;
      return ok({ message: "Project updated successfully", project: p });
    }],
    ["PATCH", "/api/v1/projects/:id", ({ params, body }) => {
      const p = find(params.id);
      if (!p) return missing();
      const b = (body ?? {}) as Body;
      if (typeof b.name === "string") p.name = b.name;
      if (typeof b.code === "string") { p.code = b.code ? b.code.toUpperCase() : null; p.code_display = p.code ?? "PROJ"; }
      if (b.client_id !== undefined) { p.client_id = num(b.client_id, p.client_id); p.client = clients.find((c) => c.id === p.client_id)?.name ?? p.client; }
      if (b.description !== undefined) p.description = b.description === null ? null : String(b.description);
      if (typeof b.billing_type === "string") { p.billing_type = b.billing_type as Project["billing_type"]; p.is_fixed_fee = b.billing_type === "fixed"; p.billable = b.billing_type !== "nonbillable"; }
      if (b.hourly_rate !== undefined) p.hourly_rate = b.hourly_rate === null || b.hourly_rate === "" ? null : num(b.hourly_rate);
      if (b.billing_ref !== undefined) p.billing_ref = b.billing_ref === null || b.billing_ref === "" ? null : String(b.billing_ref);
      if (b.budget_amount !== undefined) p.budget_amount = b.budget_amount === null || b.budget_amount === "" ? null : num(b.budget_amount);
      if (b.budget_threshold_percent !== undefined && b.budget_threshold_percent !== null) p.budget_threshold_percent = num(b.budget_threshold_percent, p.budget_threshold_percent);
      if (b.color !== undefined) p.color = b.color === null || b.color === "" ? null : String(b.color);
      if (b.custom_fields !== undefined && b.custom_fields !== null) p.custom_fields = b.custom_fields as Record<string, unknown>;
      return ok({ message: "Project updated successfully", project: p });
    }],
    ["DELETE", "/api/v1/projects/:id", ({ params }) => {
      const p = find(params.id);
      if (!p) return missing();
      Object.assign(p, { status: "archived", is_archived: true, archived_at: now, archived_reason: "Archived via API" });
      return ok({ message: "Project archived successfully", project: p });
    }],
    ["POST", "/api/v1/projects/:id/archive", ({ params, body }) => {
      const p = find(params.id);
      if (!p) return missing();
      const reason = (body as Body | null)?.reason;
      Object.assign(p, { status: "archived", is_archived: true, archived_at: now, archived_by: 1, archived_reason: typeof reason === "string" && reason ? reason : null });
      return ok({ message: "Project archived successfully", project: p });
    }],
    ["POST", "/api/v1/projects/:id/unarchive", ({ params }) => {
      const p = find(params.id);
      if (!p) return missing();
      Object.assign(p, { status: "active", is_archived: false, archived_at: null, archived_by: null, archived_reason: null });
      return ok({ message: "Project unarchived successfully", project: p });
    }],
    ["POST", "/api/v1/projects/:id/activate", ({ params }) => {
      const p = find(params.id);
      if (!p) return missing();
      Object.assign(p, { status: "active", is_archived: false, archived_at: null, archived_by: null, archived_reason: null });
      return ok({ message: "Project activated successfully", project: p });
    }],
    ["POST", "/api/v1/projects/:id/deactivate", ({ params }) => {
      const p = find(params.id);
      if (!p) return missing();
      Object.assign(p, { status: "inactive", is_archived: false });
      return ok({ message: "Project marked as inactive", project: p });
    }],
    ["POST", "/api/v1/projects/:id/delete", ({ params }) => {
      const p = find(params.id);
      if (!p) return missing();
      projects = projects.filter((x) => x.id !== p.id);
      return ok({ message: "Project deleted successfully" });
    }],
    ["POST", "/api/v1/projects/:id/favorite", ({ params }) => {
      const p = find(params.id);
      if (!p) return missing();
      p.is_favorite = true;
      return ok({ success: true, message: "Project added to favorites" });
    }],
    ["POST", "/api/v1/projects/:id/unfavorite", ({ params }) => {
      const p = find(params.id);
      if (!p) return missing();
      p.is_favorite = false;
      return ok({ success: true, message: "Project removed from favorites" });
    }],
    ["POST", "/api/v1/projects/:id/duplicate", ({ params }) => {
      const p = find(params.id);
      if (!p) return missing();
      const id = Math.max(0, ...projects.map((x) => x.id)) + 1;
      const copy = { ...p, id, name: `${p.name} (copy)`, is_favorite: false, total_hours: 0, total_billable_hours: 0, estimated_cost: null, budget_consumed_amount: 0 };
      projects = [...projects, copy];
      return ok({ message: "Project duplicated successfully", project: copy }, 201);
    }],
    ["GET", "/api/v1/projects/:id/members", () => ok({ members })],
    ["PUT", "/api/v1/projects/:id/members", ({ body }) => {
      const b = (body ?? {}) as { members?: { user_id: number; role?: string }[] };
      members = (b.members ?? []).map((m) => {
        const person = people.find((x) => x.id === Number(m.user_id));
        return { user_id: Number(m.user_id), username: person?.username ?? "user", full_name: person?.name ?? null, role: m.role ?? members.find((x) => x.user_id === Number(m.user_id))?.role ?? "member" };
      });
      return ok({ members });
    }],
    ["GET", "/api/v1/projects/:id/health", ({ params }) => {
      const p = find(params.id);
      return p ? ok({ health: makeHealth(p) }) : missing();
    }],
    ["GET", "/api/v1/projects/:id/dashboard", ({ params }) => {
      const p = find(params.id);
      return p ? ok(makeDashboard(p)) : missing();
    }],
    ["GET", "/api/v1/projects/:id/time-entries-overview", ({ params }) => {
      const p = find(params.id);
      return p ? ok(makeOverview(p)) : missing();
    }],
    ["GET", "/api/v1/projects/:id/milestones", ({ params }) => ok({ milestones: milestones.filter((m) => m.project_id === Number(params.id)) })],
    ["POST", "/api/v1/projects/:id/milestones", ({ params, body }) => {
      const b = (body ?? {}) as Body;
      const id = Math.max(0, ...milestones.map((m) => m.id)) + 1;
      const m: Milestone = { id, project_id: Number(params.id), name: String(b.name ?? "Milestone"), description: typeof b.description === "string" ? b.description : null, due_date: typeof b.due_date === "string" && b.due_date ? b.due_date : null, status: "upcoming", created_by: 1, created_at: now, updated_at: now, is_overdue: false };
      milestones = [...milestones, m];
      return ok({ milestone: m }, 201);
    }],
    ["GET", "/api/v1/projects/:id/attachments", ({ params }) => ok({ attachments: attachments.filter((a) => a.project_id === Number(params.id)) })],
    ["POST", "/api/v1/projects/:id/attachments", ({ params }) => {
      const id = Math.max(0, ...attachments.map((a) => a.id)) + 1;
      const a: Attachment = { id, project_id: Number(params.id), filename: "project_attachments/new.pdf", original_filename: "new.pdf", file_size: 1024, file_size_display: "1 KB", mime_type: "application/pdf", description: null, is_visible_to_client: false, uploaded_by: 1, uploader: "sam", uploaded_at: now, file_extension: ".pdf", is_image: false, is_pdf: true, is_document: false, download_url: `/api/v1/projects/attachments/${id}/download` };
      attachments = [...attachments, a];
      return ok({ message: "Attachment uploaded successfully", attachment: a }, 201);
    }],
  ];
}
