// The pretend program for this area: used by `npm run dev`, the walk and tests.
import { ok, problem, type MockRoute } from "../../../mock/handle.ts";
import type { SavedFilter } from "./types/index.ts";

const instant = (minutesAgo: number) => new Date(Date.now() - minutesAgo * 60_000).toISOString().slice(0, 19) + "Z";
const now = () => new Date().toISOString().slice(0, 19) + "Z";

export function mock(): MockRoute[] {
  let filters: SavedFilter[] = [
    {
      id: 1,
      user_id: 1,
      name: "Billable travel",
      scope: "reports",
      payload: { billable: "true", tag: "travel" },
      is_shared: true,
      created_at: instant(300),
      updated_at: instant(300),
    },
    {
      id: 2,
      user_id: 1,
      name: "My open tasks",
      scope: "tasks",
      payload: { status: "todo" },
      is_shared: false,
      created_at: instant(240),
      updated_at: instant(240),
    },
    {
      id: 3,
      user_id: 1,
      name: "Last month travel",
      scope: "time_entries",
      payload: { project_id: "1", tag: "travel" },
      is_shared: false,
      created_at: instant(180),
      updated_at: instant(180),
    },
    {
      id: 4,
      user_id: 1,
      name: "Active projects",
      scope: "projects",
      payload: { status: "active" },
      is_shared: true,
      created_at: instant(120),
      updated_at: instant(120),
    },
    {
      id: 5,
      user_id: 1,
      name: "Everything",
      scope: "global",
      payload: {},
      is_shared: false,
      created_at: instant(60),
      updated_at: instant(60),
    },
  ];
  const nextId = () => Math.max(0, ...filters.map((f) => f.id)) + 1;
  const find = (id: number) => filters.find((f) => f.id === id);

  return [
    ["GET", "/api/v1/saved-filters", ({ query }) => {
      const scope = query.get("scope");
      const q = (query.get("q") ?? "").toLowerCase();
      const sort = query.get("sort") ?? "-created_at";
      const desc = sort.startsWith("-");
      const key = sort.replace(/^-/, "");
      const page = Math.max(1, Number(query.get("page")) || 1);
      const per_page = Math.min(100, Math.max(1, Number(query.get("per_page")) || 50));
      const rows = filters
        .filter((f) => (!scope || f.scope === scope) && (!q || f.name.toLowerCase().includes(q) || f.scope.toLowerCase().includes(q)))
        .sort((a, b) => {
          const av = String((a as unknown as Record<string, unknown>)[key] ?? "");
          const bv = String((b as unknown as Record<string, unknown>)[key] ?? "");
          const order = av < bv ? -1 : av > bv ? 1 : 0;
          return desc ? -order : order;
        });
      const items = rows.slice((page - 1) * per_page, page * per_page);
      const pages = Math.max(1, Math.ceil(rows.length / per_page));
      return ok({
        items,
        filters: items,
        total: rows.length,
        page,
        per_page,
        pagination: {
          page,
          per_page,
          total: rows.length,
          pages,
          has_next: page < pages,
          has_prev: page > 1,
          next_page: page < pages ? page + 1 : null,
          prev_page: page > 1 ? page - 1 : null,
        },
      });
    }],
    ["POST", "/api/v1/saved-filters", ({ body }) => {
      const input = body as { name?: string; scope?: string; payload?: Record<string, unknown>; is_shared?: boolean };
      const name = (input.name ?? "").trim();
      const scope = (input.scope ?? "").trim();
      if (!name) return problem(400, "Filter name is required", { fields: { name: "Filter name is required" } });
      if (!scope) return problem(400, "Filter scope is required", { fields: { scope: "Filter scope is required" } });
      if (input.payload !== undefined && (typeof input.payload !== "object" || input.payload === null || Array.isArray(input.payload))) {
        return problem(400, "Filter values must be a list of names and values.", {
          fields: { payload: "Filter values must be a list of names and values." },
        });
      }
      if (filters.some((f) => f.name === name && f.scope === scope)) {
        return problem(409, `Filter "${name}" already exists for ${scope}`, { fields: { name: `Filter "${name}" already exists for ${scope}` } });
      }
      const created: SavedFilter = {
        id: nextId(),
        user_id: 1,
        name,
        scope,
        payload: input.payload ?? {},
        is_shared: input.is_shared ?? false,
        created_at: now(),
        updated_at: now(),
      };
      filters = [...filters, created];
      return ok({ success: true, message: "Saved filter created successfully", filter: created }, 201);
    }],
    ["GET", "/api/v1/saved-filters/:id", ({ params }) => {
      const found = find(Number(params.id));
      return found ? ok({ filter: found }) : problem(404, "Saved filter not found");
    }],
    ["PUT", "/api/v1/saved-filters/:id", ({ params, body }) => {
      const found = find(Number(params.id));
      if (!found) return problem(404, "Saved filter not found");
      const input = body as { name?: string; scope?: string; payload?: Record<string, unknown>; is_shared?: boolean };
      const name = input.name !== undefined ? input.name.trim() : found.name;
      const scope = input.scope !== undefined ? input.scope.trim() : found.scope;
      if (!name) return problem(400, "Filter name is required", { fields: { name: "Filter name is required" } });
      if (!scope) return problem(400, "Filter scope is required", { fields: { scope: "Filter scope is required" } });
      if (filters.some((f) => f.id !== found.id && f.name === name && f.scope === scope)) {
        return problem(409, `Filter "${name}" already exists for ${scope}`, { fields: { name: `Filter "${name}" already exists for ${scope}` } });
      }
      Object.assign(found, {
        name,
        scope,
        payload: input.payload ?? found.payload,
        is_shared: input.is_shared ?? found.is_shared,
        updated_at: now(),
      });
      return ok({ success: true, message: "Saved filter updated successfully", filter: found });
    }],
    ["PATCH", "/api/v1/saved-filters/:id", ({ params, body }) => {
      const found = find(Number(params.id));
      if (!found) return problem(404, "Saved filter not found");
      Object.assign(found, body as Partial<SavedFilter>, { updated_at: now() });
      return ok({ success: true, message: "Saved filter updated successfully", filter: found });
    }],
    ["DELETE", "/api/v1/saved-filters/:id", ({ params }) => {
      const id = Number(params.id);
      if (!filters.some((f) => f.id === id)) return problem(404, "Saved filter not found");
      filters = filters.filter((f) => f.id !== id);
      return ok({ success: true, message: "Saved filter deleted successfully" });
    }],
  ];
}
