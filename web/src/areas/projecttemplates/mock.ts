// The pretend program for the project templates area.
import { ok, paged, problem, type MockRoute } from "../../../mock/handle.ts";
import type { Template, TemplateConfig, TemplateTask } from "./types/index.ts";

type Body = Record<string, unknown>;
const now = "2026-03-04T10:00:00Z";

export function mock(): MockRoute[] {
  let templates: Template[] = [
    {
      id: 1,
      name: "Web development",
      description: "A standard website project with design and build tasks.",
      config: {
        description: "A standard website project.",
        billable: true,
        billing_type: "hourly",
        hourly_rate: 90,
        billing_ref: "PO-WEB",
        code: "WEB",
        estimated_hours: 40,
        budget_amount: 5000,
        budget_threshold_percent: 80,
      },
      tasks: [
        { name: "Plan", description: null, priority: "high", status: "todo", estimated_hours: 4 },
        { name: "Build", description: null, priority: "medium", status: "todo", estimated_hours: 20 },
      ],
      category: "Web",
      tags: ["web", "design"],
      is_public: true,
      created_by: 1,
      usage_count: 3,
      last_used_at: "2026-02-20T10:00:00Z",
      created_at: now,
      updated_at: now,
    },
    {
      id: 2,
      name: "Monthly retainer",
      description: "A recurring support retainer.",
      config: {
        description: null,
        billable: true,
        billing_type: "fixed",
        hourly_rate: null,
        billing_ref: null,
        code: null,
        estimated_hours: null,
        budget_amount: null,
        budget_threshold_percent: 80,
      },
      tasks: [{ name: "Monthly report", description: null, priority: "low", status: "todo", estimated_hours: 2 }],
      category: "Support",
      tags: [],
      is_public: false,
      created_by: 1,
      usage_count: 1,
      last_used_at: null,
      created_at: now,
      updated_at: now,
    },
  ];
  let showTemplates = true;

  const make = (id: number, body: Body): Template => {
    const config: TemplateConfig = {
      description: typeof body.description === "string" && body.description ? body.description : null,
      billable: body.billing_type !== "nonbillable",
      billing_type: typeof body.billing_type === "string" ? body.billing_type : "hourly",
      hourly_rate: body.hourly_rate === null || body.hourly_rate === undefined || body.hourly_rate === "" ? null : Number(body.hourly_rate),
      billing_ref: typeof body.billing_ref === "string" && body.billing_ref ? body.billing_ref : null,
      code: typeof body.code === "string" && body.code ? body.code.toUpperCase() : null,
      estimated_hours: body.estimated_hours === null || body.estimated_hours === undefined || body.estimated_hours === "" ? null : Number(body.estimated_hours),
      budget_amount: body.budget_amount === null || body.budget_amount === undefined || body.budget_amount === "" ? null : Number(body.budget_amount),
      budget_threshold_percent: body.budget_threshold_percent === null || body.budget_threshold_percent === undefined ? 80 : Number(body.budget_threshold_percent),
    };
    const rawTasks = Array.isArray(body.tasks) ? (body.tasks as Partial<TemplateTask>[]) : [];
    const tasks: TemplateTask[] = rawTasks.filter((t) => String(t.name ?? "").trim()).map((t) => ({
      name: String(t.name),
      description: t.description ?? null,
      priority: t.priority ?? "medium",
      status: t.status ?? "todo",
      estimated_hours: t.estimated_hours === null || t.estimated_hours === undefined ? null : Number(t.estimated_hours),
    }));
    return {
      id,
      name: String(body.name ?? "Template"),
      description: typeof body.description === "string" && body.description ? body.description : null,
      config,
      tasks,
      category: typeof body.category === "string" && body.category ? body.category : null,
      tags: Array.isArray(body.tags) ? (body.tags as unknown[]).map(String) : [],
      is_public: Boolean(body.is_public),
      created_by: 1,
      usage_count: 0,
      last_used_at: null,
      created_at: now,
      updated_at: now,
    };
  };

  return [
    ["GET", "/api/v1/settings/projecttemplates", () => ok({ ui_show_project_templates: showTemplates })],
    ["PUT", "/api/v1/settings/projecttemplates", ({ body }) => {
      showTemplates = Boolean((body as Body).ui_show_project_templates);
      return ok({ ui_show_project_templates: showTemplates });
    }],
    ["GET", "/api/v1/project-templates", ({ query }) => {
      const q = (query.get("q") ?? "").toLowerCase();
      const category = query.get("category") ?? "";
      const isPublic = query.get("public") === "true";
      const rows = templates.filter((t) =>
        (!q || t.name.toLowerCase().includes(q) || (t.description ?? "").toLowerCase().includes(q)) &&
        (!category || t.category === category) &&
        (!isPublic || t.is_public));
      const sort = query.get("sort") ?? "-usage_count";
      const key = sort.replace(/^-/, "") as keyof Template;
      const text = (x: Template) => String(x[key] ?? "");
      const sorted = sort ? [...rows].sort((a, b) => (text(a) < text(b) ? -1 : text(a) > text(b) ? 1 : 0) * (sort.startsWith("-") ? -1 : 1)) : rows;
      const page = paged(sorted, query);
      const categories = [...new Set(templates.map((t) => t.category).filter((c): c is string => Boolean(c)))].sort();
      return ok({ ...page, project_templates: page.items, categories });
    }],
    ["POST", "/api/v1/project-templates", ({ body }) => {
      const id = Math.max(0, ...templates.map((t) => t.id)) + 1;
      const template = make(id, (body ?? {}) as Body);
      templates = [...templates, template];
      return ok({ success: true, message: "Template created successfully.", template_id: id, template_name: template.name, created_by: 1, template }, 201);
    }],
    ["POST", "/api/v1/project-templates/:id/create-project", ({ params }) => {
      const template = templates.find((t) => t.id === Number(params.id));
      if (!template) return problem(404, "Project template not found");
      template.usage_count += 1;
      template.last_used_at = now;
      return ok({ success: true, message: "Project created from template successfully.", project: { id: 1, name: template.name }, template }, 201);
    }],
    ["GET", "/api/v1/project-templates/:id", ({ params }) => {
      const template = templates.find((t) => t.id === Number(params.id));
      return template ? ok({ project_template: template }) : problem(404, "Project template not found");
    }],
    ["PUT", "/api/v1/project-templates/:id", ({ params, body }) => {
      const index = templates.findIndex((t) => t.id === Number(params.id));
      if (index < 0) return problem(404, "Template not found");
      const old = templates[index]!;
      const b = (body ?? {}) as Body;
      const fresh = make(old.id, b);
      const updated: Template = {
        ...fresh,
        created_by: old.created_by,
        usage_count: old.usage_count,
        last_used_at: old.last_used_at,
        created_at: old.created_at,
        is_public: b.is_public === undefined ? old.is_public : Boolean(b.is_public),
      };
      templates = templates.map((t) => (t.id === old.id ? updated : t));
      return ok({ success: true, message: "Template updated successfully.", template: updated });
    }],
    ["PATCH", "/api/v1/project-templates/:id", ({ params, body }) => {
      const old = templates.find((t) => t.id === Number(params.id));
      if (!old) return problem(404, "Template not found");
      const b = (body ?? {}) as Body;
      if (typeof b.name === "string") old.name = b.name;
      if (b.description !== undefined) { old.description = b.description === null ? null : String(b.description); old.config.description = old.description; }
      if (b.category !== undefined) old.category = b.category === null ? null : String(b.category);
      if (Array.isArray(b.tags)) old.tags = (b.tags as unknown[]).map(String);
      if (b.is_public !== undefined) old.is_public = Boolean(b.is_public);
      if (typeof b.billing_type === "string") { old.config.billing_type = b.billing_type; old.config.billable = b.billing_type !== "nonbillable"; }
      if (b.hourly_rate !== undefined) old.config.hourly_rate = b.hourly_rate === null ? null : Number(b.hourly_rate);
      if (b.estimated_hours !== undefined) old.config.estimated_hours = b.estimated_hours === null ? null : Number(b.estimated_hours);
      if (b.budget_amount !== undefined) old.config.budget_amount = b.budget_amount === null ? null : Number(b.budget_amount);
      if (b.budget_threshold_percent !== undefined && b.budget_threshold_percent !== null) old.config.budget_threshold_percent = Number(b.budget_threshold_percent);
      if (b.billing_ref !== undefined) old.config.billing_ref = b.billing_ref === null ? null : String(b.billing_ref);
      if (b.code !== undefined) old.config.code = b.code === null ? null : String(b.code).toUpperCase();
      if (Array.isArray(b.tasks)) {
        const raw = b.tasks as Partial<TemplateTask>[];
        old.tasks = raw.filter((t) => String(t.name ?? "").trim()).map((t) => ({
          name: String(t.name), description: t.description ?? null, priority: t.priority ?? "medium", status: t.status ?? "todo",
          estimated_hours: t.estimated_hours === null || t.estimated_hours === undefined ? null : Number(t.estimated_hours),
        }));
      }
      return ok({ success: true, message: "Template updated successfully.", template: old });
    }],
    ["DELETE", "/api/v1/project-templates/:id", ({ params }) => {
      templates = templates.filter((t) => t.id !== Number(params.id));
      return ok({ success: true, message: "Template deleted successfully." });
    }],
  ];
}
