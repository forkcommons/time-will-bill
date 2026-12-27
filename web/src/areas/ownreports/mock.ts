// The pretend program for this area: used by `npm run dev`, the walk and tests.
import { ok, problem, type MockRoute } from "../../../mock/handle.ts";

type Config = {
  data_source?: string | null;
  components?: string[];
  filters?: {
    start_date?: string | null;
    end_date?: string | null;
    project_id?: string | number | null;
    unpaid_only?: boolean;
    custom_field_filter?: Record<string, string>;
  };
  columns?: string[];
  grouping?: Record<string, unknown>;
};

type View = {
  id: number;
  name: string;
  owner_id: number;
  scope: string;
  config: Config;
  iterative_report_generation: boolean;
  iterative_custom_field_name: string | null;
  created_at: string;
  updated_at: string;
};

type Link = {
  token: string;
  saved_view_id: number;
  report_name: string | null;
  snapshot: Config;
  created_by_id: number;
  expires_at: string | null;
  password: string | null;
  verified: boolean;
  view_count: number;
  last_accessed_at: string | null;
  is_active: boolean;
  created_at: string;
};

const entries = [
  { id: 1, date: "2026-03-02", project: "Website", client: "Acme", salesman: "MM", user: "sam", duration: 2, notes: "First pass", billable: true, paid: false },
  { id: 2, date: "2026-03-03", project: "Report", client: "Beta", salesman: "PB", user: "alex", duration: 1.5, notes: null, billable: true, paid: false },
  { id: 3, date: "2026-03-04", project: "Website", client: "Acme", salesman: "MM", user: "sam", duration: 1, notes: "Review", billable: false, paid: false },
];

function reportData(config: Config) {
  const source = config.data_source ?? "time_entries";
  const filters = config.filters ?? {};
  if (source === "time_entries") {
    const custom = filters.custom_field_filter ?? {};
    const unpaidOnly = Boolean(filters.unpaid_only);
    const rows = entries.filter((entry) => {
      if (unpaidOnly && (!entry.billable || entry.paid)) return false;
      if (filters.project_id && entry.project !== (String(filters.project_id) === "1" ? "Website" : "Report")) return false;
      for (const [field, value] of Object.entries(custom)) {
        const have = field === "salesman" ? entry.salesman : field === "region" ? "north" : "";
        if (have.toUpperCase() !== value.toUpperCase()) return false;
      }
      return true;
    });
    const byClient: Record<string, { hours: number; entries: unknown[] }> = {};
    for (const row of rows) {
      byClient[row.client] ??= { hours: 0, entries: [] };
      byClient[row.client].hours += row.duration;
      byClient[row.client].entries.push(row);
    }
    return {
      data: rows,
      summary: {
        total_entries: rows.length,
        total_hours: Math.round(rows.reduce((sum, row) => sum + row.duration, 0) * 100) / 100,
        unpaid_only: unpaidOnly,
        by_client: byClient,
      },
      truncated: false,
      limit: 2000,
    };
  }
  if (source === "projects") {
    return {
      data: [
        { id: 1, name: "Website", client: "Acme", status: "active", total_hours: 3 },
        { id: 2, name: "Report", client: "Beta", status: "active", total_hours: 1.5 },
      ],
      summary: { total_projects: 2 },
    };
  }
  if (source === "expenses") {
    return {
      data: [{ id: 1, date: "2026-03-02", title: "Paper", category: "office", amount: 10, total_amount: 12, currency_code: "EUR", status: "approved", project: "Website", client: "Acme", user: "sam", billable: false, vendor: "", notes: "" }],
      summary: { total_expenses: 1, total_amount: 12 },
    };
  }
  if (source === "invoices") {
    return {
      data: [{ id: 1, invoice_number: "INV-1", issue_date: "2026-03-02", due_date: "2026-03-20", client_name: "Acme", status: "sent", total_amount: 120, currency_code: "EUR", project: "Website", is_paid: false }],
      summary: { total_invoices: 1, total_amount: 120 },
    };
  }
  return { data: [], summary: {} };
}

function linkView(link: Link) {
  return {
    token: link.token,
    saved_view_id: link.saved_view_id,
    report_name: link.report_name,
    created_by_id: link.created_by_id,
    expires_at: link.expires_at,
    requires_password: Boolean(link.password),
    view_count: link.view_count,
    last_accessed_at: link.last_accessed_at,
    is_active: link.is_active,
    created_at: link.created_at,
    url: `/reports/shared/${link.token}`,
  };
}

export function mock(): MockRoute[] {
  const now = "2026-03-04T10:00:00Z";
  let nextViewId = 2;
  let nextLink = 2;
  let views: View[] = [
    {
      id: 1,
      name: "March work",
      owner_id: 1,
      scope: "private",
      config: {
        data_source: "time_entries",
        components: ["table", "summary"],
        filters: { start_date: "2026-03-01", end_date: "2026-03-04" },
      },
      iterative_report_generation: false,
      iterative_custom_field_name: null,
      created_at: now,
      updated_at: now,
    },
  ];
  let links: Link[] = [
    {
      token: "demo-token",
      saved_view_id: 1,
      report_name: "March work",
      snapshot: views[0]!.config,
      created_by_id: 1,
      expires_at: null,
      password: null,
      verified: true,
      view_count: 3,
      last_accessed_at: now,
      is_active: true,
      created_at: now,
    },
  ];

  const viewOut = (view: View) => ({
    id: view.id,
    name: view.name,
    owner_id: view.owner_id,
    scope: view.scope,
    config: view.config,
    iterative_report_generation: view.iterative_report_generation,
    iterative_custom_field_name: view.iterative_custom_field_name,
    created_at: view.created_at,
    updated_at: view.updated_at,
  });

  const deleteView = (id: string) => {
    const num = Number(id);
    if (!views.some((v) => v.id === num)) return problem(404, "Report not found");
    views = views.filter((v) => v.id !== num);
    links = links.filter((l) => l.saved_view_id !== num);
    return ok({ success: true });
  };

  return [
    ["GET", "/api/v1/reports/builder/options", () => ok({
      data_sources: [
        { id: "time_entries", name: "Time Entries", icon: "clock" },
        { id: "projects", name: "Projects", icon: "folder" },
        { id: "tasks", name: "Tasks", icon: "tasks" },
        { id: "invoices", name: "Invoices", icon: "file-invoice" },
        { id: "expenses", name: "Expenses", icon: "receipt" },
      ],
      components: [
        { id: "table", name: "Table" },
        { id: "chart", name: "Chart" },
        { id: "chart-doughnut", name: "Doughnut Chart" },
        { id: "chart-bar", name: "Bar Chart" },
        { id: "summary", name: "Summary" },
      ],
      custom_field_keys: ["salesman", "region"],
      scopes: ["private", "team", "public"],
      expiries: ["7d", "30d", "never"],
      limit: 2000,
    })],
    ["POST", "/api/v1/reports/builder/save", ({ body }) => {
      const input = (body ?? {}) as {
        name?: string;
        config?: Config;
        scope?: string;
        view_id?: number | null;
        iterative_report_generation?: boolean;
        iterative_custom_field_name?: string | null;
      };
      const name = (input.name ?? "").trim();
      if (!name) return problem(400, "Report name is required", { fields: { name: "Report name is required" } });
      const config = input.config && typeof input.config === "object" ? input.config : {};
      const scope = input.scope ?? "private";
      let existing = input.view_id ? views.find((v) => v.id === Number(input.view_id)) : views.find((v) => v.name === name);
      let action = "updated";
      if (existing) {
        existing.name = name;
        existing.scope = scope;
        existing.config = config;
        if (input.view_id) {
          existing.iterative_report_generation = Boolean(input.iterative_report_generation);
          existing.iterative_custom_field_name = input.iterative_custom_field_name ?? null;
        }
        existing.updated_at = now;
      } else {
        existing = {
          id: nextViewId++,
          name,
          owner_id: 1,
          scope,
          config,
          iterative_report_generation: Boolean(input.iterative_report_generation),
          iterative_custom_field_name: input.iterative_custom_field_name ?? null,
          created_at: now,
          updated_at: now,
        };
        views = [existing, ...views];
        action = "created";
      }
      return ok({ success: true, message: `Report ${action} successfully`, view_id: existing.id, action, saved_view: viewOut(existing) });
    }],
    ["GET", "/api/v1/reports/builder/saved", () => ok({
      saved_views: views.map((view) => ({
        view: viewOut(view),
        active_links: links.filter((l) => l.saved_view_id === view.id && l.is_active).map(linkView),
      })),
    })],
    ["POST", "/api/v1/reports/builder/preview", ({ body }) => {
      const input = (body ?? {}) as { config?: Config };
      if (!input.config || typeof input.config !== "object" || Array.isArray(input.config)) {
        return problem(400, "Config must be a dictionary", { fields: { config: "Config must be a dictionary" } });
      }
      return ok({ success: true, data: reportData(input.config) });
    }],
    ["GET", "/api/v1/reports/builder/custom-field-values", ({ query }) => {
      const field = (query.get("field_name") ?? "").trim();
      if (!field) return problem(400, "field_name parameter is required");
      const values = field === "salesman" ? ["MM", "PB"] : field === "region" ? ["north"] : [];
      return ok({ success: true, field_name: field, values });
    }],
    ["GET", "/api/v1/reports/builder/:id", ({ params }) => {
      const view = views.find((v) => v.id === Number(params.id));
      if (!view) return problem(404, "Report not found");
      const config = view.config;
      if (view.iterative_report_generation && view.iterative_custom_field_name) {
        const field = view.iterative_custom_field_name;
        const values = field === "salesman" ? ["MM", "PB"] : ["north"];
        const reports: Record<string, unknown> = {};
        for (const value of values) {
          reports[value] = reportData({
            ...config,
            filters: { ...(config.filters ?? {}), custom_field_filter: { [field]: value } },
          });
        }
        return ok({ saved_view: viewOut(view), config, report_data: null, iterative: { custom_field_name: field, reports } });
      }
      return ok({ saved_view: viewOut(view), config, report_data: reportData(config), iterative: null });
    }],
    ["GET", "/api/v1/reports/builder/:id/data", ({ params }) => {
      const view = views.find((v) => v.id === Number(params.id));
      if (!view) return problem(404, "Report not found");
      return ok(reportData(view.config));
    }],
    ["DELETE", "/api/v1/reports/builder/:id", ({ params }) => deleteView(params.id ?? "")],
    ["POST", "/api/v1/reports/builder/:id/delete", ({ params }) => deleteView(params.id ?? "")],
    ["POST", "/api/v1/reports/builder/:id/share", ({ params, body }) => {
      const view = views.find((v) => v.id === Number(params.id));
      if (!view) return problem(404, "Report not found");
      const input = (body ?? {}) as { expiry?: string; password?: string };
      const expiry = (input.expiry ?? "never").toLowerCase();
      if (!["7d", "30d", "never", ""].includes(expiry)) return problem(400, "Invalid expiry option");
      const password = (input.password ?? "").trim() || null;
      const token = `demo-link-${nextLink++}`;
      const link: Link = {
        token,
        saved_view_id: view.id,
        report_name: view.name,
        snapshot: view.config,
        created_by_id: 1,
        expires_at: expiry === "7d" ? "2026-03-11T10:00:00Z" : expiry === "30d" ? "2026-04-03T10:00:00Z" : null,
        password,
        verified: false,
        view_count: 0,
        last_accessed_at: null,
        is_active: true,
        created_at: now,
      };
      links = [link, ...links];
      return ok({ success: true, message: "Share link created successfully", link: linkView(link), url: `/reports/shared/${token}` }, 201);
    }],
    ["DELETE", "/api/v1/reports/builder/:id/share/:token", ({ params }) => {
      const link = links.find((l) => l.saved_view_id === Number(params.id) && l.token === params.token);
      if (!link) return problem(404, "Share link not found");
      link.is_active = false;
      return ok({ success: true, message: "Share link revoked successfully" });
    }],
    ["GET", "/api/v1/reports/shared/:token", ({ params }) => {
      const link = links.find((l) => l.token === params.token);
      if (!link) return problem(404, "Link not found");
      if (!link.is_active) return problem(404, "Link has been revoked");
      return ok({
        token: link.token,
        report_name: link.report_name,
        requires_password: Boolean(link.password),
        needs_password: Boolean(link.password) && !link.verified,
        expires_at: link.expires_at,
      });
    }],
    ["POST", "/api/v1/reports/shared/:token/verify", ({ params, body }) => {
      const link = links.find((l) => l.token === params.token);
      if (!link) return problem(404, "Link not found");
      if (!link.is_active) return problem(404, "Link has been revoked");
      const input = (body ?? {}) as { password?: string };
      if (link.password && input.password !== link.password) return problem(403, "Invalid password");
      link.verified = true;
      return ok({ success: true });
    }],
    ["GET", "/api/v1/reports/shared/:token/data", ({ params }) => {
      const link = links.find((l) => l.token === params.token);
      if (!link) return problem(404, "Link not found");
      if (!link.is_active) return problem(404, "Link has been revoked");
      if (link.password && !link.verified) return problem(403, "Password required");
      link.view_count += 1;
      return ok(reportData(link.snapshot));
    }],
    ["GET", "/api/reports/shared/:token/data", ({ params }) => {
      const link = links.find((l) => l.token === params.token);
      if (!link) return problem(404, "Link not found");
      if (!link.is_active) return problem(404, "Link has been revoked");
      if (link.password && !link.verified) return problem(403, "Password required");
      return ok(reportData(link.snapshot));
    }],
  ];
}
