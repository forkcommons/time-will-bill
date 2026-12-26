import { ok, paged, problem, type MockRoute } from "../../../mock/handle.ts";
import type { Template, TemplatePage } from "./types/index.ts";

const now = "2026-03-04T10:00:00Z";

const projects: Record<number, string> = { 1: "Harbour lease", 2: "Pier survey" };
const tasks: Record<number, string> = { 1: "Review annexes", 2: "Draft report" };

function makeTemplate(id: number, name: string, over: Partial<Template> = {}): Template {
  const minutes = over.default_duration_minutes ?? null;
  return {
    id,
    user_id: 1,
    name,
    description: null,
    project_id: null,
    project_name: null,
    task_id: null,
    task_name: null,
    default_duration: minutes === null ? null : Math.round((minutes / 60) * 10000) / 10000,
    default_duration_minutes: minutes,
    default_notes: null,
    tags: null,
    billable: true,
    usage_count: 0,
    last_used_at: null,
    created_at: now,
    updated_at: now,
    ...over,
  };
}

export function mock(): MockRoute[] {
  let templates: Template[] = [
    makeTemplate(1, "Daily standup", {
      description: "Morning team call",
      project_id: 1,
      project_name: "Harbour lease",
      task_id: 1,
      task_name: "Review annexes",
      default_duration_minutes: 90,
      default_duration: 1.5,
      default_notes: "Standup notes",
      tags: "meeting, daily",
      usage_count: 3,
      last_used_at: "2026-03-03T09:00:00Z",
    }),
    makeTemplate(2, "Client review", {
      project_id: 2,
      project_name: "Pier survey",
      task_id: 2,
      task_name: "Draft report",
      default_duration_minutes: 60,
      default_duration: 1,
      tags: "review",
      usage_count: 1,
      last_used_at: "2026-03-01T14:00:00Z",
    }),
  ];
  let nextId = 10;
  const withNames = (input: Partial<Template>, id: number): Template => {
    const minutes = input.default_duration_minutes === undefined ? null : input.default_duration_minutes;
    return makeTemplate(id, input.name ?? "Template", {
      ...input,
      project_name: input.project_id ? (projects[input.project_id] ?? "Project") : null,
      task_name: input.task_id ? (tasks[input.task_id] ?? "Task") : null,
      default_duration: minutes === null ? null : Math.round((minutes / 60) * 10000) / 10000,
      project_id: input.project_id ?? null,
      task_id: input.task_id ?? null,
    });
  };
  const find = (id: string | undefined) => templates.find((tpl) => tpl.id === Number(id));
  const missing = () => problem(404, "Template not found");
  const settings = { ui_show_time_entry_templates: true };
  return [
    ["GET", "/api/v1/settings/hourtemplates", () => ok(settings)],
    ["PUT", "/api/v1/settings/hourtemplates", ({ body }) => {
      Object.assign(settings, body as Record<string, unknown>);
      return ok(settings);
    }],
    ["GET", "/api/v1/time-entry-templates", ({ query }) => {
      const q = (query.get("q") ?? "").toLowerCase();
      const rows = templates.filter((tpl) => !q || `${tpl.name} ${tpl.description ?? ""} ${tpl.default_notes ?? ""} ${tpl.tags ?? ""}`.toLowerCase().includes(q));
      const sort = query.get("sort") || "-last_used_at";
      const key = sort.replace(/^-/, "") as keyof Template;
      const dir = sort.startsWith("-") ? -1 : 1;
      const sorted = [...rows].sort((a, b) => String(a[key] ?? "").localeCompare(String(b[key] ?? "")) * dir);
      const page = paged(sorted, query);
      const pages = Math.max(1, Math.ceil(page.total / page.per_page));
      const reply: TemplatePage = {
        ...page,
        templates: page.items,
        pagination: {
          page: page.page,
          per_page: page.per_page,
          total: page.total,
          pages,
          has_next: page.page < pages,
          has_prev: page.page > 1,
          next_page: page.page < pages ? page.page + 1 : null,
          prev_page: page.page > 1 ? page.page - 1 : null,
        },
      };
      return ok(reply);
    }],
    ["POST", "/api/v1/time-entry-templates", ({ body }) => {
      const input = body as Partial<Template>;
      const name = String(input.name ?? "").trim();
      if (!name) return problem(400, "Template name is required", { code: "validation_error", fields: { name: "Template name is required" } });
      if (templates.some((tpl) => tpl.name === name)) return problem(409, `Template "${name}" already exists`);
      const made = withNames({ ...input, name, billable: input.billable ?? true }, nextId++);
      made.created_at = now;
      made.updated_at = now;
      templates = [made, ...templates];
      return ok({ message: "Template created successfully", template: made }, 201);
    }],
    ["GET", "/api/v1/time-entry-templates/:id", ({ params }) => {
      const tpl = find(params.id);
      return tpl ? ok({ template: tpl }) : missing();
    }],
    ["PUT", "/api/v1/time-entry-templates/:id", ({ params, body }) => {
      const tpl = find(params.id);
      if (!tpl) return missing();
      const input = body as Partial<Template>;
      const name = input.name === undefined ? tpl.name : String(input.name).trim();
      if (!name) return problem(400, "Template name is required", { code: "validation_error", fields: { name: "Template name is required" } });
      if (templates.some((other) => other.id !== tpl.id && other.name === name)) return problem(409, `Template "${name}" already exists`);
      const minutes = input.default_duration_minutes === undefined ? tpl.default_duration_minutes : input.default_duration_minutes;
      Object.assign(tpl, input, {
        name,
        description: input.description === undefined ? tpl.description : input.description,
        project_id: input.project_id === undefined ? tpl.project_id : input.project_id,
        task_id: input.task_id === undefined ? tpl.task_id : input.task_id,
        default_duration_minutes: minutes,
        default_duration: minutes === null ? null : Math.round((minutes / 60) * 10000) / 10000,
        project_name: input.project_id === undefined ? tpl.project_name : input.project_id ? (projects[input.project_id] ?? "Project") : null,
        task_name: input.task_id === undefined ? tpl.task_name : input.task_id ? (tasks[input.task_id] ?? "Task") : null,
        default_notes: input.default_notes === undefined ? tpl.default_notes : input.default_notes,
        tags: input.tags === undefined ? tpl.tags : input.tags,
        updated_at: now,
      });
      return ok({ message: "Template updated successfully", template: tpl });
    }],
    ["PATCH", "/api/v1/time-entry-templates/:id", ({ params, body }) => {
      const tpl = find(params.id);
      if (!tpl) return missing();
      Object.assign(tpl, body as Partial<Template>, { updated_at: now });
      return ok({ message: "Template updated successfully", template: tpl });
    }],
    ["DELETE", "/api/v1/time-entry-templates/:id", ({ params }) => {
      if (!find(params.id)) return missing();
      templates = templates.filter((tpl) => tpl.id !== Number(params.id));
      return ok({ message: "Template deleted successfully" });
    }],
    ["GET", "/api/templates", () => ok({ templates: [...templates].sort((a, b) => String(b.last_used_at ?? "").localeCompare(String(a.last_used_at ?? ""))) })],
    ["GET", "/api/templates/:id", ({ params }) => {
      const tpl = find(params.id);
      return tpl ? ok(tpl) : missing();
    }],
    ["POST", "/api/templates/:id/use", ({ params }) => {
      const tpl = find(params.id);
      if (!tpl) return missing();
      tpl.usage_count += 1;
      tpl.last_used_at = new Date().toISOString().replace(/\.\d+Z$/, "Z");
      return ok({ success: true, template: tpl });
    }],
  ];
}
