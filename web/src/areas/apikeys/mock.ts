// The pretend program for this area: used by `npm run dev`, the walk and tests.
import { ok, paged, problem, type MockRoute } from "../../../mock/handle.ts";
import type { ApiTokenCreated, ApiTokenRow, ScopeOption, ScopesReply } from "./types/index.ts";

const now = "2026-03-04T10:00:00Z";
const later = "2026-03-04T12:00:00Z";

const scopeList: ScopeOption[] = [
  { value: "*", label: "All scopes (administrators only)" },
  { value: "read:*", label: "Read access to all resources" },
  { value: "write:*", label: "Write access to all resources" },
  { value: "admin:*", label: "Administrative access to all resources" },
  { value: "admin:all", label: "Full administrative access" },
  { value: "read:projects", label: "View projects" },
  { value: "write:projects", label: "Create and change projects" },
  { value: "read:time_entries", label: "View time entries" },
  { value: "write:time_entries", label: "Create and change time entries" },
  { value: "read:invoices", label: "View bills and billing data" },
  { value: "write:invoices", label: "Create and change bills" },
  { value: "read:clients", label: "View clients" },
  { value: "write:clients", label: "Create and change clients" },
  { value: "read:tasks", label: "View tasks" },
  { value: "write:tasks", label: "Create and change tasks" },
  { value: "read:reports", label: "View reports" },
  { value: "read:webhooks", label: "View webhooks" },
  { value: "write:webhooks", label: "Create and change webhooks" },
  { value: "read:users", label: "View people" },
];

function token(id: number, name: string, description: string | null, overrides: Partial<ApiTokenRow> = {}): ApiTokenRow {
  return {
    id,
    name,
    description,
    token_prefix: `tt_mock${String(id).padStart(2, "0")}`,
    scopes: ["read:projects"],
    created_at: "2026-02-01T08:00:00Z",
    expires_at: null,
    last_used_at: null,
    is_active: true,
    usage_count: 0,
    user_id: 1,
    username: "sam",
    status: "active",
    ...overrides,
  };
}

export function mock(): MockRoute[] {
  let tokens: ApiTokenRow[] = [
    token(1, "Mobile app", "For the phone app", { scopes: ["read:projects", "write:time_entries"], last_used_at: "2026-03-04T09:40:00Z", usage_count: 42, expires_at: "2026-06-01T10:00:00Z" }),
    token(2, "Reporting", "Monthly reports", { scopes: ["read:reports"], is_active: false, status: "inactive" }),
    token(3, "Old key", "Stopped in January", { scopes: ["read:clients"], expires_at: "2026-01-31T10:00:00Z", status: "expired" }),
  ];
  let nextId = 4;

  const find = (id: string | undefined) => tokens.find((t) => t.id === Number(id));
  const missing = () => problem(404, "Token not found");

  const finishCreate = (row: ApiTokenRow): ApiTokenCreated => ({
    success: true,
    message: "API token created successfully",
    token: `tt_mock_${row.id}_abcdefghijklmnopqrstuvwxyz012345`,
    token_id: row.id,
    api_token: row,
  });

  return [
    ["GET", "/api/v1/api-tokens/scopes", ({ query }) => {
      const list = query.get("scopes");
      const reply: ScopesReply = {
        scopes: scopeList,
        valid: list === null ? null : list.split(",").every((s) => scopeList.some((o) => o.value === s.trim())),
        invalid: list === null ? [] : list.split(",").map((s) => s.trim()).filter((s) => !scopeList.some((o) => o.value === s)),
      };
      return ok(reply);
    }],
    ["GET", "/api/v1/api-tokens/expiring", ({ query }) => {
      const days = Number(query.get("days") ?? "7");
      const until = Date.parse(now) + days * 86400000;
      const soon = tokens.filter((t) => t.is_active && t.expires_at && Date.parse(t.expires_at) > Date.parse(now) && Date.parse(t.expires_at) <= until);
      return ok({ tokens: soon });
    }],
    ["GET", "/api/v1/api-tokens", ({ query }) => {
      const page = paged(tokens.map((t) => ({ ...t })), query);
      return ok({ ...page, tokens: page.items });
    }],
    ["POST", "/api/v1/api-tokens", ({ body }) => {
      const input = body as { name?: string; description?: string | null; user_id?: number; scopes?: string[]; expires_days?: number | null };
      if (!input.name?.trim()) return problem(400, "Token name is required", { fields: { name: "Token name is required" } });
      if (!input.user_id) return problem(400, "User ID is required", { fields: { user_id: "User ID is required" } });
      if (!input.scopes?.length) return problem(400, "At least one scope is required", { fields: { scopes: "At least one scope is required" } });
      const invalid = input.scopes.find((s) => !scopeList.some((o) => o.value === s));
      if (invalid) return problem(400, `Invalid scopes: ${invalid}`, { fields: { scopes: `Invalid scopes: ${invalid}` } });
      const id = nextId++;
      const row = token(id, input.name.trim(), input.description?.trim() || null, {
        scopes: [...input.scopes],
        user_id: input.user_id,
        username: input.user_id === 1 ? "sam" : "max",
        created_at: now,
        expires_at: input.expires_days ? new Date(Date.parse(now) + input.expires_days * 86400000).toISOString().replace(/\.\d{3}Z$/, "Z") : null,
      });
      tokens = [row, ...tokens];
      return ok(finishCreate(row), 201);
    }],
    ["POST", "/api/v1/api-tokens/:id/toggle", ({ params }) => {
      const found = find(params.id);
      if (!found) return missing();
      found.is_active = !found.is_active;
      found.status = found.is_active ? "active" : "inactive";
      const status = found.is_active ? "activated" : "deactivated";
      return ok({ success: true, message: `Token ${status} successfully`, is_active: found.is_active, api_token: found });
    }],
    ["POST", "/api/v1/api-tokens/:id/revoke", ({ params }) => {
      const found = find(params.id);
      if (!found) return missing();
      found.is_active = false;
      found.status = "inactive";
      return ok({ success: true, message: "Token revoked successfully", api_token: found });
    }],
    ["POST", "/api/v1/api-tokens/:id/rotate", ({ params }) => {
      const found = find(params.id);
      if (!found) return missing();
      found.is_active = false;
      found.status = "inactive";
      found.description = `${found.description ?? ""} (Rotated and replaced by tt_mock99...)`.trim();
      const id = nextId++;
      const row = token(id, `${found.name} (rotated)`, `Rotated from token ${found.token_prefix}...`, {
        scopes: [...found.scopes], user_id: found.user_id, username: found.username, created_at: later,
      });
      tokens = [row, ...tokens];
      return ok({ success: true, message: "Token rotated successfully", new_token: `tt_mock_${id}_abcdefghijklmnopqrstuvwxyz012345`, token: `tt_mock_${id}_abcdefghijklmnopqrstuvwxyz012345`, api_token: row, old_token: found, old_token_id: found.id, new_token_id: id, user_id: found.user_id });
    }],
    ["DELETE", "/api/v1/api-tokens/:id", ({ params }) => {
      if (!find(params.id)) return missing();
      tokens = tokens.filter((t) => t.id !== Number(params.id));
      return ok({ success: true, message: "Token deleted successfully" });
    }],
  ];
}
