// The pretend program for this area: used by `npm run dev`, the walk and tests.
import { ok, problem, type MockRoute } from "../../../mock/handle.ts";
import type { ActivityEntry, AuditLogEntry } from "./types/index.ts";

const instantAgo = (minutes: number) => new Date(Date.now() - minutes * 60_000).toISOString().slice(0, 19) + "Z";

export function mock(): MockRoute[] {
  let showFeed = true;
  const activities: ActivityEntry[] = [
    {
      id: 1, user_id: 1, username: "sam", display_name: "Sam Example", action: "created", entity_type: "project",
      entity_id: 1, entity_name: "Harbour lease", description: "Created project \"Harbour lease\"",
      extra_data: null, metadata: null, created_at: instantAgo(3),
    },
    {
      id: 2, user_id: 2, username: "ann", display_name: "Ann Example", action: "updated", entity_type: "task",
      entity_id: 4, entity_name: "Review annexes", description: null,
      extra_data: { old_status: "todo", new_status: "in_progress" }, metadata: { old_status: "todo", new_status: "in_progress" },
      created_at: instantAgo(25),
    },
    {
      id: 3, user_id: 1, username: "sam", display_name: "Sam Example", action: "completed", entity_type: "time_entry",
      entity_id: 9, entity_name: "Harbour lease", description: "Stopped the timer",
      extra_data: null, metadata: null, created_at: instantAgo(70),
    },
    {
      id: 4, user_id: 2, username: "ann", display_name: "Ann Example", action: "sent", entity_type: "invoice",
      entity_id: 12, entity_name: "INV-1001", description: "Sent invoice INV-1001",
      extra_data: null, metadata: null, created_at: instantAgo(60 * 5),
    },
    {
      id: 5, user_id: 1, username: "sam", display_name: "Sam Example", action: "deleted", entity_type: "time_entry_template",
      entity_id: 3, entity_name: "Weekly review", description: "Deleted template Weekly review",
      extra_data: null, metadata: null, created_at: instantAgo(60 * 26),
    },
    {
      id: 6, user_id: 2, username: "ann", display_name: "Ann Example", action: "created", entity_type: "client",
      entity_id: 5, entity_name: "Example Client", description: "Created client Example Client",
      extra_data: null, metadata: null, created_at: instantAgo(60 * 50),
    },
    {
      id: 7, user_id: 1, username: "sam", display_name: "Sam Example", action: "updated", entity_type: "user",
      entity_id: 2, entity_name: "ann", description: "Changed the e-mail address",
      extra_data: null, metadata: null, created_at: instantAgo(60 * 80),
    },
  ];
  const auditLogs: AuditLogEntry[] = [
    {
      id: 1, user_id: 1, username: "sam", display_name: "Sam Example", entity_type: "project", entity_id: 1,
      entity_name: "Harbour lease", action: "created", field_name: null, old_value: null, new_value: null,
      change_description: "Created project \"Harbour lease\"", reason: null, entity_metadata: null,
      full_old_state: null, full_new_state: { id: 1, name: "Harbour lease", status: "active" },
      ip_address: "127.0.0.1", user_agent: "Example browser", request_path: "/api/v1/projects", created_at: instantAgo(4),
    },
    {
      id: 2, user_id: 2, username: "ann", display_name: "Ann Example", entity_type: "project", entity_id: 1,
      entity_name: "Harbour lease", action: "updated", field_name: "name", old_value: "Harbour lease", new_value: "Harbour lease 2026",
      change_description: "Updated project 'Harbour lease': name", reason: "New address", entity_metadata: null,
      full_old_state: { id: 1, name: "Harbour lease" }, full_new_state: { id: 1, name: "Harbour lease 2026" },
      ip_address: "127.0.0.1", user_agent: "Example browser", request_path: "/api/v1/projects/1", created_at: instantAgo(30),
    },
    {
      id: 3, user_id: 1, username: "sam", display_name: "Sam Example", entity_type: "task", entity_id: 4,
      entity_name: "Review annexes", action: "deleted", field_name: null, old_value: null, new_value: null,
      change_description: "Deleted task 'Review annexes'", reason: null, entity_metadata: null,
      full_old_state: { id: 4, name: "Review annexes", status: "done" }, full_new_state: null,
      ip_address: "127.0.0.1", user_agent: "Example browser", request_path: "/api/v1/tasks/4", created_at: instantAgo(60 * 4),
    },
  ];
  const page = <T,>(all: T[], query: URLSearchParams) => {
    const pg = Math.max(1, Number(query.get("page")) || 1);
    const size = Math.min(100, Math.max(1, Number(query.get("limit") || query.get("per_page")) || 25));
    const items = all.slice((pg - 1) * size, pg * size);
    return { items, total: all.length, page: pg, per_page: size, pages: all.length ? Math.ceil(all.length / size) : 0 };
  };
  const filterActivities = (query: URLSearchParams) => {
    const entity = query.get("entity_type") ?? "";
    const action = query.get("action") ?? "";
    const user = query.get("user_id") ?? "";
    return activities.filter(
      (a) => (!entity || a.entity_type === entity) && (!action || a.action === action) && (!user || String(a.user_id) === user),
    );
  };
  const filterAudit = (query: URLSearchParams) => {
    const entity = query.get("entity_type") ?? "";
    const entityId = query.get("entity_id") ?? "";
    const user = query.get("user_id") ?? "";
    const action = query.get("action") ?? "";
    const days = Number(query.get("days") || 0);
    const cutoff = days > 0 ? Date.now() - days * 86_400_000 : 0;
    return auditLogs.filter(
      (l) =>
        (!entity || l.entity_type === entity) &&
        (!entityId || String(l.entity_id) === entityId) &&
        (!user || String(l.user_id) === user) &&
        (!action || l.action === action) &&
        (!cutoff || Date.parse(l.created_at) >= cutoff),
    );
  };
  return [
    ["GET", "/api/v1/settings/activity", () => ok({ ui_show_activity_feed: showFeed })],
    ["PUT", "/api/v1/settings/activity", ({ body }) => {
      const input = body as { ui_show_activity_feed?: boolean };
      if (typeof input.ui_show_activity_feed === "boolean") showFeed = input.ui_show_activity_feed;
      return ok({ ui_show_activity_feed: showFeed });
    }],
    ["GET", "/api/v1/activity/filters", () => ok({
      entity_types: [...new Set(activities.map((a) => a.entity_type))].sort(),
      actions: [...new Set(activities.map((a) => a.action))].sort(),
    })],
    ["GET", "/api/v1/activity", ({ query }) => {
      const p = page(filterActivities(query), query);
      return ok({
        ...p,
        activities: p.items,
        pagination: { ...p, has_next: p.page < p.pages, has_prev: p.page > 1 },
      });
    }],
    ["GET", "/api/v1/activities", ({ query }) => {
      const p = page(filterActivities(query), query);
      return ok({
        ...p,
        activities: p.items,
        pages: p.pages,
        current_page: p.page,
        has_next: p.page < p.pages,
        has_prev: p.page > 1,
      });
    }],
    ["GET", "/api/v1/activities/stats", ({ query }) => {
      const days = Number(query.get("days")) || 7;
      const entityCounts: Record<string, number> = {};
      const actionCounts: Record<string, number> = {};
      for (const a of activities) {
        entityCounts[a.entity_type] = (entityCounts[a.entity_type] ?? 0) + 1;
        actionCounts[a.action] = (actionCounts[a.action] ?? 0) + 1;
      }
      return ok({
        total_activities: activities.length,
        entity_counts: entityCounts,
        action_counts: actionCounts,
        user_activity: [{ username: "sam", display_name: "Sam Example", count: 4 }, { username: "ann", display_name: "Ann Example", count: 3 }],
        period_days: days,
      });
    }],
    ["GET", "/api/v1/activities/timeline", () => ok({
      success: true,
      activities: activities.slice(0, 5).map((a) => ({
        id: a.id, type: a.entity_type, action: a.action, description: a.description ?? "Activity", created_at: a.created_at,
      })),
    })],
    ["GET", "/api/v1/audit-logs/filters", () => ok({
      entity_types: [...new Set(auditLogs.map((l) => l.entity_type))].sort(),
      users: [{ id: 1, username: "sam", display_name: "Sam Example" }, { id: 2, username: "ann", display_name: "Ann Example" }],
      entity_ids: [...new Set(auditLogs.map((l) => l.entity_id))].sort((a, b) => b - a),
      actions: ["created", "updated", "deleted"],
    })],
    ["GET", "/api/v1/audit-logs/status", () => ok({
      table_exists: true,
      enabled: true,
      total_logs: auditLogs.length,
      recent_logs: [...auditLogs].sort((a, b) => b.id - a.id).slice(0, 5),
    })],
    ["GET", "/api/v1/audit-logs/entity/:entity_type/:entity_id", ({ params, query }) => {
      const rows = auditLogs.filter((l) => l.entity_type === params.entity_type && String(l.entity_id) === params.entity_id);
      const p = page(rows, query);
      return ok({ ...p, audit_logs: p.items, entity_name: rows[0]?.entity_name ?? null });
    }],
    ["GET", "/api/v1/audit-logs/:id", ({ params }) => {
      const log = auditLogs.find((l) => l.id === Number(params.id));
      return log ? ok({ audit_log: log }) : problem(404, "Audit log entry not found");
    }],
    ["GET", "/api/v1/audit-logs", ({ query }) => {
      const p = page(filterAudit(query), query);
      return ok({ ...p, audit_logs: p.items, count: p.items.length });
    }],
  ];
}
