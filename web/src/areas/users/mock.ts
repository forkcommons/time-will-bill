// The pretend program for this area: used by `npm run dev`, the walk and tests.
import { ok, paged, problem, type MockRoute } from "../../../mock/handle.ts";
import type {
  ClientOption,
  ModuleOption,
  PermissionRow,
  ProfileSettings,
  RoleRow,
  UserRow,
} from "./types/index.ts";

const now = "2026-03-04T10:00:00Z";

const permissions: PermissionRow[] = [
  { id: 1, name: "view_own_time_entries", description: "View own time entries", category: "time_entries" },
  { id: 2, name: "create_time_entries", description: "Create time entries", category: "time_entries" },
  { id: 3, name: "view_projects", description: "View all projects", category: "projects" },
  { id: 4, name: "view_all_projects", description: "View all projects", category: "projects" },
  { id: 5, name: "view_clients", description: "View all clients", category: "clients" },
  { id: 6, name: "view_users", description: "View users list", category: "users" },
  { id: 7, name: "create_users", description: "Create new users", category: "users" },
  { id: 8, name: "edit_users", description: "Edit user details", category: "users" },
  { id: 9, name: "delete_users", description: "Delete users", category: "users" },
  { id: 10, name: "manage_user_roles", description: "Assign roles to users", category: "users" },
  { id: 11, name: "manage_settings", description: "Manage system settings", category: "system" },
  { id: 12, name: "manage_roles", description: "Create, edit, and delete roles", category: "administration" },
  { id: 13, name: "manage_permissions", description: "Assign permissions to roles", category: "administration" },
  { id: 14, name: "view_permissions", description: "View permissions and roles", category: "administration" },
  { id: 15, name: "see_prices", description: "See prices and amounts", category: "money" },
  { id: 16, name: "see_costs", description: "See what people and work cost", category: "money" },
];
const permById = (id: number) => permissions.find((p) => p.id === id)!;

const modules: ModuleOption[] = [
  { id: "weekly_goals", name: "Weekly Goals", description: "Weekly hour targets", category: "time" },
  { id: "calendar", name: "Calendar", description: "Calendar of work", category: "time" },
  { id: "kanban", name: "Kanban Board", description: "Tasks on a board", category: "work" },
  { id: "quotes", name: "Quotes", description: "Quotes for clients", category: "money" },
  { id: "inventory", name: "Inventory", description: "Stock and items", category: "money" },
];

interface RoleSeed {
  id: number;
  name: string;
  description: string;
  is_system_role: boolean;
  permission_ids: number[];
  hidden_module_ids: string[];
  user_count: number;
}

const roleSeeds: RoleSeed[] = [
  { id: 1, name: "super_admin", description: "Super Administrator with full system access", is_system_role: true, permission_ids: permissions.map((p) => p.id), hidden_module_ids: [], user_count: 0 },
  { id: 2, name: "admin", description: "Administrator with most privileges", is_system_role: true, permission_ids: [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 15, 16], hidden_module_ids: [], user_count: 1 },
  { id: 3, name: "manager", description: "Team Manager with oversight capabilities", is_system_role: true, permission_ids: [1, 2, 3, 6, 7, 8, 9, 10, 15, 16], hidden_module_ids: [], user_count: 1 },
  { id: 4, name: "user", description: "Standard User", is_system_role: true, permission_ids: [1, 2, 3], hidden_module_ids: [], user_count: 1 },
  { id: 5, name: "viewer", description: "Read-only User", is_system_role: true, permission_ids: [1], hidden_module_ids: [], user_count: 0 },
  { id: 6, name: "subcontractor", description: "User restricted to assigned clients and their projects", is_system_role: true, permission_ids: [1, 2], hidden_module_ids: [], user_count: 0 },
  { id: 7, name: "auditor", description: "Looks at people and prices", is_system_role: false, permission_ids: [6, 15], hidden_module_ids: ["weekly_goals"], user_count: 0 },
];

const roleRow = (seed: RoleSeed): RoleRow => ({
  id: seed.id,
  name: seed.name,
  description: seed.description,
  is_system_role: seed.is_system_role,
  hidden_module_ids: seed.hidden_module_ids,
  permission_count: seed.permission_ids.length,
  user_count: seed.user_count,
  permissions: seed.permission_ids.map(permById),
  created_at: now,
  updated_at: now,
});

let users: UserRow[] = [
  {
    id: 1, username: "sam", full_name: "Sam Example", email: "sam@example.test", role: "admin",
    roles: [{ id: 2, name: "admin", is_system_role: true }], is_admin: true, is_super_admin: false,
    is_active: true, anonymized_at: null, client_portal_enabled: false, client_id: null, portal_only: false,
    created_at: "2025-01-10T09:00:00Z", last_login: "2026-03-04T08:00:00Z", last_seen_at: "2026-03-04T09:58:00Z",
    total_hours: 82.5, status: "online", avatar_url: null, cost_rate: 45.5, password_change_required: false,
    two_factor_enabled: false, auth_provider: "local",
  },
  {
    id: 2, username: "max", full_name: "Max Manager", email: "max@example.test", role: "manager",
    roles: [{ id: 3, name: "manager", is_system_role: true }], is_admin: false, is_super_admin: false,
    is_active: true, anonymized_at: null, client_portal_enabled: false, client_id: null, portal_only: false,
    created_at: "2025-02-01T09:00:00Z", last_login: "2026-03-03T16:00:00Z", last_seen_at: "2026-03-03T16:00:00Z",
    total_hours: 120.25, status: "offline", avatar_url: null, cost_rate: 38, password_change_required: false,
    two_factor_enabled: false, auth_provider: "local",
  },
  {
    id: 3, username: "ann", full_name: "Ann Worker", email: "ann@example.test", role: "user",
    roles: [{ id: 4, name: "user", is_system_role: true }], is_admin: false, is_super_admin: false,
    is_active: true, anonymized_at: null, client_portal_enabled: false, client_id: null, portal_only: false,
    created_at: "2025-03-01T09:00:00Z", last_login: null, last_seen_at: null,
    total_hours: 40, status: "offline", avatar_url: null, cost_rate: null, password_change_required: false,
    two_factor_enabled: false, auth_provider: "local",
  },
  {
    id: 4, username: "oldie", full_name: "Old Colleague", email: "old@example.test", role: "user",
    roles: [{ id: 4, name: "user", is_system_role: true }], is_admin: false, is_super_admin: false,
    is_active: false, anonymized_at: null, client_portal_enabled: false, client_id: null, portal_only: false,
    created_at: "2024-06-01T09:00:00Z", last_login: "2025-12-01T10:00:00Z", last_seen_at: "2025-12-01T10:00:00Z",
    total_hours: 300, status: "offline", avatar_url: null, cost_rate: null, password_change_required: false,
    two_factor_enabled: false, auth_provider: "local",
  },
  {
    id: 5, username: "deleted_user_5", full_name: "Anonymized User #5", email: null, role: "user",
    roles: [{ id: 4, name: "user", is_system_role: true }], is_admin: false, is_super_admin: false,
    is_active: false, anonymized_at: "2026-02-10T09:00:00Z", client_portal_enabled: false, client_id: null, portal_only: false,
    created_at: "2024-01-01T09:00:00Z", last_login: null, last_seen_at: null,
    total_hours: 12, status: "offline", avatar_url: null, cost_rate: null, password_change_required: false,
    two_factor_enabled: false, auth_provider: "local",
  },
];

const clients: ClientOption[] = [
  { id: 1, name: "Harbour lease" },
  { id: 2, name: "Northwind" },
];

const costRates: Record<number, { id: number; cost_rate: number; start_date: string | null; created_at: string }[]> = {
  1: [{ id: 1, cost_rate: 45.5, start_date: null, created_at: now }],
  2: [{ id: 2, cost_rate: 38, start_date: "2025-06-01", created_at: now }],
};

const remind: Record<number, boolean> = {};
const remindTime: Record<number, string | null> = {};

const findUser = (id: string | undefined) => users.find((u) => u.id === Number(id));
const missingUser = () => problem(404, "User not found");
const findRole = (id: string | undefined) => roleSeeds.find((r) => r.id === Number(id));
const missingRole = () => problem(404, "Role not found");

const profileSettings: ProfileSettings = {
  username: "sam",
  full_name: "Sam Example",
  email: "sam@example.test",
  slack_user_id: null,
  preferred_language: "en",
  theme_preference: null,
  expand_time_entry_details: false,
  email_notifications: true,
  notification_overdue_invoices: true,
  notification_task_assigned: true,
  notification_task_comments: true,
  notification_weekly_summary: false,
  notification_remind_to_log: false,
  reminder_to_log_time: null,
  notification_missed_clock_in: false,
  smart_notifications_enabled: false,
  smart_notify_no_tracking: true,
  smart_notify_long_timer: true,
  smart_notify_daily_summary: true,
  smart_notify_browser: false,
  smart_notify_break_reminder: false,
  smart_notify_break_interval_minutes: 60,
  smart_notify_end_of_day: false,
  smart_notify_end_of_day_time: null,
  smart_notify_missed_clock_in: false,
  smart_notify_missed_clock_in_at: null,
  smart_notify_no_tracking_after: null,
  smart_notify_summary_at: null,
  timezone: null,
  timezone_source: "auto",
  date_format: null,
  time_format: null,
  week_start_day: 1,
  calendar_default_view: null,
  time_rounding_enabled: true,
  time_rounding_minutes: 1,
  time_rounding_method: "nearest",
  time_rounding_minimum_minutes: 0,
  pomodoro_length: 25,
  pomodoro_short_break: 5,
  pomodoro_long_break: 15,
  pomodoro_long_break_interval: 4,
  standard_hours_per_day: 8,
  standard_hours_per_week: null,
  overtime_calculation_mode: "daily",
  overtime_include_weekends: true,
  daily_hour_limit_override: null,
  weekly_hour_limit_override: null,
  has_other_employers: false,
  other_employers_note: null,
  other_employers_declared_at: null,
  compliance_jurisdiction_preset: null,
  compliance_standard_daily_hours: null,
  compliance_standard_weekly_hours: null,
};

function profileView() {
  const sam = users[0]!;
  return {
    id: sam.id,
    username: sam.username,
    full_name: sam.full_name,
    email: sam.email,
    role: sam.role,
    roles: sam.roles,
    primary_role_name: sam.roles[0]?.name ?? sam.role,
    is_admin: sam.is_admin,
    is_super_admin: sam.is_super_admin,
    created_at: sam.created_at,
    last_login: sam.last_login,
    last_seen_at: sam.last_seen_at,
    avatar_url: sam.avatar_url,
    status: sam.status,
    total_hours: sam.total_hours,
    has_password: true,
    auth_provider: sam.auth_provider,
    password_change_required: sam.password_change_required,
    two_factor_enabled: sam.two_factor_enabled,
    standard_hours_per_day: profileSettings.standard_hours_per_day,
    overtime_include_weekends: profileSettings.overtime_include_weekends,
    timezone: profileSettings.timezone,
    resolved_timezone: "Europe/Amsterdam",
    date_format: profileSettings.date_format,
    time_format: profileSettings.time_format,
    week_start_day: profileSettings.week_start_day,
    preferred_language: profileSettings.preferred_language,
    theme_preference: profileSettings.theme_preference,
    slack_user_id: profileSettings.slack_user_id,
  };
}

function userPermissions(id: number) {
  const user = users.find((u) => u.id === id);
  if (!user) return null;
  const roleIds = user.roles.map((r) => r.id);
  const ids = new Set<number>();
  for (const seed of roleSeeds) {
    if (roleIds.includes(seed.id)) seed.permission_ids.forEach((p) => ids.add(p));
  }
  return {
    user_id: user.id,
    username: user.username,
    roles: user.roles,
    permissions: permissions.filter((p) => ids.has(p.id)),
  };
}

let enabled = false;
let recoveryCodes: string[] = [];

function seeAs(id: number) {
  const user = users.find((u) => u.id === id);
  const perms = userPermissions(id);
  if (!user || !perms) return null;
  const names = new Set(perms.permissions.map((p) => p.name));
  const hidden = new Set<string>();
  for (const seed of roleSeeds) {
    if (user.roles.some((r) => r.id === seed.id)) seed.hidden_module_ids.forEach((m) => hidden.add(m));
  }
  const shown = modules.filter((m) => !hidden.has(m.id));
  return {
    user_id: user.id,
    username: user.username,
    full_name: user.full_name,
    role: user.role,
    roles: user.roles,
    permissions: [...names],
    modules: shown.map((m) => m.id),
    module_names: shown.map((m) => m.name),
    see_prices: names.has("see_prices"),
    see_costs: names.has("see_costs"),
    is_admin: user.is_admin,
    is_super_admin: user.is_super_admin,
  };
}

export function mock(): MockRoute[] {
  return [
    ["GET", "/api/v1/users/stats", () => ok({
      total_users: users.length,
      active_users: users.filter((u) => u.is_active).length,
      admin_users: users.filter((u) => u.is_admin).length,
      total_hours: Math.round(users.reduce((sum, u) => sum + u.total_hours, 0) * 100) / 100,
    })],
    ["GET", "/api/v1/users", ({ query }) => {
      const q = (query.get("q") ?? "").toLowerCase();
      const active = query.get("active");
      const rows = users.filter((u) => {
        const text = `${u.username} ${u.full_name ?? ""} ${u.email ?? ""}`.toLowerCase();
        const activeOk = active === "true" ? u.is_active : active === "false" ? !u.is_active : true;
        return text.includes(q) && activeOk;
      });
      const page = paged(rows, query);
      return ok({ ...page, users: page.items, pagination: { page: page.page, per_page: page.per_page, total: page.total, pages: 1 } });
    }],
    ["GET", "/api/v1/users/choices", () => {
      const items = users.filter((u) => u.is_active).map((u) => ({ id: u.id, username: u.username, name: u.full_name ?? u.username }));
      return ok({ items, users: items });
    }],
    ["GET", "/api/v1/users/clients", () => ok({ items: clients })],
    ["GET", "/api/v1/users/:id/roles", ({ params }) => {
      const user = findUser(params.id);
      if (!user) return missingUser();
      const perms = userPermissions(user.id)!;
      return ok({
        user_id: user.id,
        username: user.username,
        roles: roleSeeds.filter((r) => r.name !== "super_admin").map(roleRow),
        assigned: user.roles.map((r) => r.id),
        permissions: perms.permissions,
      });
    }],
    ["PUT", "/api/v1/users/:id/roles", ({ params, body }) => {
      const user = findUser(params.id);
      if (!user) return missingUser();
      const input = body as { roles: (number | string)[] };
      const chosen = roleSeeds.filter((r) => input.roles.some((x) => String(x) === String(r.id) || x === r.name));
      user.roles = chosen.map((r) => ({ id: r.id, name: r.name, is_system_role: r.is_system_role }));
      if (user.roles[0]) user.role = user.roles[0].name;
      user.is_admin = user.roles.some((r) => r.name === "admin" || r.name === "super_admin");
      return ok({ user });
    }],
    ["GET", "/api/v1/users/:id/permissions", ({ params }) => {
      const perms = userPermissions(Number(params.id));
      return perms ? ok(perms) : missingUser();
    }],
    ["GET", "/api/v1/users/:id/see-as", ({ params }) => {
      const view = seeAs(Number(params.id));
      return view ? ok(view) : missingUser();
    }],
    ["POST", "/api/v1/users/:id/archive", ({ params }) => {
      const user = findUser(params.id);
      if (!user) return missingUser();
      user.is_active = false;
      return ok({ user });
    }],
    ["POST", "/api/v1/users/:id/restore", ({ params }) => {
      const user = findUser(params.id);
      if (!user) return missingUser();
      user.is_active = true;
      return ok({ user });
    }],
    ["POST", "/api/v1/users/:id/erase", ({ params }) => {
      const user = findUser(params.id);
      if (!user) return missingUser();
      user.username = `deleted_user_${user.id}`;
      user.email = null;
      user.full_name = `Anonymized User #${user.id}`;
      user.is_active = false;
      user.anonymized_at = now;
      return ok({ success: true, message: "User anonymized successfully", user_id: user.id, username: user.username });
    }],
    ["POST", "/api/v1/users/:id/invite", () => ok({ ok: true })],
    ["PUT", "/api/v1/users/:id", ({ params, body }) => {
      const user = findUser(params.id);
      if (!user) return missingUser();
      const input = body as Record<string, unknown>;
      if (typeof input.username === "string") user.username = input.username;
      if (typeof input.full_name === "string") user.full_name = input.full_name;
      if (input.full_name === null) user.full_name = null;
      if (typeof input.email === "string") user.email = input.email;
      if (input.email === null) user.email = null;
      if (typeof input.is_active === "boolean") user.is_active = input.is_active;
      if (typeof input.notification_remind_to_log === "boolean") remind[Number(params.id)] = input.notification_remind_to_log;
      if ("reminder_to_log_time" in input) remindTime[Number(params.id)] = input.reminder_to_log_time === null ? null : String(input.reminder_to_log_time);
      if (typeof input.role === "string") {
        user.role = input.role;
        const seed = roleSeeds.find((r) => r.name === input.role);
        if (seed) user.roles = [{ id: seed.id, name: seed.name, is_system_role: seed.is_system_role }];
      }
      return ok({ user, password_changed: false });
    }],
    ["DELETE", "/api/v1/users/:id", ({ params }) => {
      const user = findUser(params.id);
      if (!user) return missingUser();
      users = users.filter((u) => u.id !== user.id);
      return ok({ ok: true });
    }],
    ["GET", "/api/v1/users/:id", ({ params }) => {
      const user = findUser(params.id);
      if (!user) return missingUser();
      return ok({
        user,
        assigned_client_ids: user.role === "subcontractor" ? [1] : [],
        cost_rates: costRates[user.id] ?? [],
        has_password: true,
        slack_user_id: null,
        notification_remind_to_log: remind[user.id] ?? false,
        reminder_to_log_time: remindTime[user.id] ?? null,
      });
    }],
    ["GET", "/api/v1/users/:id/cost-rates", ({ params }) => ok({ cost_rates: (costRates[Number(params.id)] ?? []).map((r) => ({ ...r, user_id: Number(params.id), updated_at: now })) })],
    ["POST", "/api/v1/users/:id/cost-rates/preview", () => ok({ changed_entries: 1, changed_hours: 2 })],
    ["POST", "/api/v1/users/:id/cost-rates/apply", ({ params, body }) => {
      const id = Number(params.id);
      const input = (body ?? {}) as Record<string, unknown>;
      const rows = costRates[id] ?? [];
      if (input.action === "delete") {
        costRates[id] = rows.filter((r) => r.id !== Number(input.row_id));
      } else {
        const start = typeof input.start_date === "string" && input.start_date !== "" ? input.start_date : null;
        const rate = Number(input.cost_rate);
        const existing = rows.find((r) => r.start_date === start);
        if (existing) existing.cost_rate = rate;
        else rows.push({ id: Math.max(0, ...rows.map((r) => r.id)) + 1, cost_rate: rate, start_date: start, created_at: now });
        costRates[id] = rows;
      }
      return ok({ changed_entries: 1, changed_hours: 1.5 });
    }],
    ["POST", "/api/v1/users", ({ body }) => {
      const input = body as Record<string, unknown>;
      const seed = roleSeeds.find((r) => r.name === (input.role ?? "user"));
      const id = Math.max(0, ...users.map((u) => u.id)) + 1;
      const user: UserRow = {
        id, username: String(input.username ?? "").toLowerCase(), full_name: (input.full_name as string | null) ?? null,
        email: (input.email as string | null) ?? null, role: seed?.name ?? "user",
        roles: seed ? [{ id: seed.id, name: seed.name, is_system_role: seed.is_system_role }] : [],
        is_admin: false, is_super_admin: false, is_active: input.is_active !== false, anonymized_at: null,
        client_portal_enabled: false, client_id: null, portal_only: false, created_at: now, last_login: null,
        last_seen_at: null, total_hours: 0, status: "offline", avatar_url: null, cost_rate: null,
        password_change_required: Boolean(input.force_password_change), two_factor_enabled: false, auth_provider: "local",
      };
      users = [...users, user];
      return ok({ user }, 201);
    }],
    ["GET", "/api/v1/roles/options", () => ok({
      items: roleSeeds.filter((r) => r.name !== "super_admin").map((r) => ({ id: r.id, name: r.name, description: r.description, is_system_role: r.is_system_role })),
    })],
    ["GET", "/api/v1/modules/options", () => ok({ items: modules })],
    ["GET", "/api/v1/roles/:id/permissions", ({ params }) => {
      const seed = findRole(params.id);
      if (!seed) return missingRole();
      return ok({ role_id: seed.id, name: seed.name, description: seed.description, is_system_role: seed.is_system_role, permissions: seed.permission_ids.map(permById) });
    }],
    ["GET", "/api/v1/roles/:id", ({ params }) => {
      const seed = findRole(params.id);
      if (!seed) return missingRole();
      const row = roleRow(seed);
      return ok({
        ...row,
        users: users.filter((u) => u.roles.some((r) => r.id === seed.id)).map((u) => ({ id: u.id, username: u.username, full_name: u.full_name, is_active: u.is_active })),
      });
    }],
    ["PUT", "/api/v1/roles/:id", ({ params, body }) => {
      const seed = findRole(params.id);
      if (!seed) return missingRole();
      const input = body as { name?: string; description?: string; permissions?: (number | string)[]; hidden_modules?: string[] };
      if (input.name !== undefined && !seed.is_system_role) seed.name = input.name;
      if (input.description !== undefined) seed.description = input.description;
      if (Array.isArray(input.permissions)) {
        seed.permission_ids = input.permissions
          .map((p) => permissions.find((x) => x.name === p || x.id === Number(p))?.id)
          .filter((x): x is number => x !== undefined);
      }
      if (Array.isArray(input.hidden_modules)) seed.hidden_module_ids = input.hidden_modules;
      return ok({ role: roleRow(seed) });
    }],
    ["DELETE", "/api/v1/roles/:id", ({ params }) => {
      const seed = findRole(params.id);
      if (!seed) return missingRole();
      if (seed.is_system_role) return problem(409, "System roles cannot be deleted");
      if (seed.user_count > 0) return problem(409, "Cannot delete role that is assigned to users. Please reassign users first.");
      const idx = roleSeeds.findIndex((r) => r.id === seed.id);
      roleSeeds.splice(idx, 1);
      return ok({ ok: true });
    }],
    ["POST", "/api/v1/roles", ({ body }) => {
      const input = body as { name?: string; description?: string; permissions?: (number | string)[]; hidden_modules?: string[] };
      const name = (input.name ?? "").trim();
      if (!name) return problem(400, "Role name is required", { fields: { name: "Role name is required" } });
      if (roleSeeds.some((r) => r.name === name)) return problem(400, "A role with this name already exists", { fields: { name: "A role with this name already exists" } });
      const seed: RoleSeed = {
        id: Math.max(0, ...roleSeeds.map((r) => r.id)) + 1,
        name,
        description: input.description ?? "",
        is_system_role: false,
        permission_ids: (input.permissions ?? [])
          .map((p) => permissions.find((x) => x.name === p || x.id === Number(p))?.id)
          .filter((x): x is number => x !== undefined),
        hidden_module_ids: input.hidden_modules ?? [],
        user_count: 0,
      };
      roleSeeds.push(seed);
      return ok({ role: roleRow(seed) }, 201);
    }],
    ["GET", "/api/v1/permissions", () => ok({ items: permissions, total: permissions.length })],
    ["GET", "/api/v1/roles", ({ query }) => {
      const q = (query.get("q") ?? "").toLowerCase();
      const rows = roleSeeds.filter((r) => `${r.name} ${r.description}`.toLowerCase().includes(q)).map(roleRow);
      const page = paged(rows, query);
      return ok({
        ...page,
        roles: page.items,
        stats: {
          total_roles: roleSeeds.length,
          system_roles: roleSeeds.filter((r) => r.is_system_role).length,
          custom_roles: roleSeeds.filter((r) => !r.is_system_role).length,
          assigned_users: users.reduce((sum, u) => sum + u.roles.length, 0),
        },
      });
    }],
    ["GET", "/api/v1/profile", () => ok(profileView())],
    ["PUT", "/api/v1/profile", ({ body }) => {
      const input = body as Record<string, unknown>;
      if (typeof input.full_name === "string") profileSettings.full_name = input.full_name || null;
      if (typeof input.preferred_language === "string") profileSettings.preferred_language = input.preferred_language || null;
      users[0]!.full_name = profileSettings.full_name;
      return ok({ profile: profileView(), ok: true });
    }],
    ["PATCH", "/api/v1/profile", ({ body }) => {
      const input = body as Record<string, unknown>;
      if (typeof input.full_name === "string") profileSettings.full_name = input.full_name || null;
      users[0]!.full_name = profileSettings.full_name;
      return ok({ profile: profileView(), ok: true });
    }],
    ["GET", "/api/v1/settings/users", () => ok({ allow_self_register: false, admin_usernames: "admin", password_reset_token_max_age_seconds: 3600, require_2fa_for_admins: false })],
    ["GET", "/api/v1/settings/profile", () => ok(profileSettings)],
    ["PUT", "/api/v1/settings/profile", ({ body }) => {
      const input = body as Record<string, unknown>;
      for (const key of Object.keys(input)) {
        if (key in profileSettings) {
          (profileSettings as Record<string, unknown>)[key] = input[key];
        }
      }
      return ok(profileSettings);
    }],
    ["PATCH", "/api/v1/preferences", () => ok({ success: true, message: "Preferences updated" })],
    ["POST", "/api/v1/profile/theme", ({ body }) => {
      const theme = (body as { theme?: string }).theme ?? "system";
      profileSettings.theme_preference = theme === "system" ? null : theme;
      return ok({ ok: true, theme });
    }],
    ["GET", "/api/v1/theme", () => ok({
      ok: true,
      current: { theme_name: "default", accent_color: null, sidebar_style: "default", font_size: "base", border_radius: "default" },
      themes: [
        { name: "default", label: "Default", description: "Steel blue primary with slate neutrals." },
        { name: "ocean", label: "Ocean", description: "Cool blues inspired by deep water." },
      ],
      accent_presets: ["#1b4d89", "#3b82f6"],
      css: "<style id=\"tt-theme-vars\">\n  --color-accent: #1b4d89;\n</style>",
    })],
    ["POST", "/api/v1/theme", () => ok({
      ok: true,
      current: { theme_name: "ocean", accent_color: "#3b82f6", sidebar_style: "default", font_size: "lg", border_radius: "default" },
      themes: [{ name: "ocean", label: "Ocean", description: "Cool blues inspired by deep water." }],
      accent_presets: ["#1b4d89", "#3b82f6"],
      css: "<style id=\"tt-theme-vars\">\n  --color-accent: #3b82f6;\n</style>",
    })],
    ["POST", "/api/v1/timezone", ({ body }) => {
      const zone = (body as { timezone?: string }).timezone ?? "";
      profileSettings.timezone = zone;
      return ok({ success: true, timezone: zone, changed: true });
    }],
    ["POST", "/api/v1/profile/avatar", () => {
      users[0]!.avatar_url = "/api/v1/avatars/mock.png";
      return ok({ ok: true, avatar_url: "/api/v1/avatars/mock.png" });
    }],
    ["DELETE", "/api/v1/profile/avatar", () => {
      users[0]!.avatar_url = null;
      return ok({ ok: true });
    }],
    ["GET", "/api/v1/profile/2fa", () => ok({
      enabled,
      confirmed_at: enabled ? now : null,
      secret: enabled ? null : "JBSWY3DPEHPK3PXPJBSWY3DPEHPK3PXP",
      provisioning_uri: enabled ? null : "otpauth://totp/Time%20Will%20Bill:sam?secret=JBSWY3DPEHPK3PXPJBSWY3DPEHPK3PXP&issuer=Time%20Will%20Bill",
      recovery_codes_remaining: recoveryCodes.length,
    })],
    ["POST", "/api/v1/profile/2fa", ({ body }) => {
      const input = body as { action: string; code?: string };
      if (!input.code) return problem(401, "Invalid authentication code.", { code: "wrong_code", fields: { code: "Invalid authentication code." } });
      if (input.action === "enable") {
        enabled = true;
        recoveryCodes = ["ABCD-EFGH", "IJKL-MNOP", "QRST-UVWX", "YZ23-4567", "8901-2345"];
        return ok({ ok: true, enabled: true, recovery_codes: recoveryCodes });
      }
      enabled = false;
      recoveryCodes = [];
      return ok({ ok: true, enabled: false });
    }],
    ["POST", "/api/v1/auth/change-password", () => ok({ ok: true })],
    ["POST", "/api/v1/auth/2fa/verify", () => ok({ token: "tt_mock_token" })],
    ["GET", "/api/v1/auth/reset/:token", () => ok({ valid: true, username: "sam" })],
    ["POST", "/api/v1/auth/reset/:token", () => ok({ ok: true })],
  ];
}
