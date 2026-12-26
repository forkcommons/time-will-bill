// The pretend program for this area: used by `npm run dev`, the walk and tests.
import { ok, paged, problem, type MockRoute } from "../../../mock/handle.ts";
import type { Webhook, WebhookCreated, WebhookDelivery } from "./types/index.ts";

const now = "2026-03-04T10:00:00Z";

const allEvents = [
  "project.created", "project.updated", "project.deleted", "project.archived", "project.unarchived",
  "task.created", "task.updated", "task.deleted", "task.completed", "task.assigned", "task.status_changed",
  "time_entry.created", "time_entry.updated", "time_entry.deleted", "time_entry.started", "time_entry.stopped",
  "invoice.created", "invoice.updated", "invoice.deleted", "invoice.sent", "invoice.paid", "invoice.overdue",
  "credit_note.created", "payment.created", "payment.processed", "payment.failed", "payment.refunded",
  "client.created", "client.updated", "client.deleted",
  "user.created", "user.updated", "user.deleted",
  "comment.created", "comment.updated", "comment.deleted",
];

function hook(id: number, name: string, overrides: Partial<Webhook> = {}): Webhook {
  return {
    id,
    name,
    description: "A webhook for a test",
    url: "https://example.test/hook",
    events: ["project.created"],
    http_method: "POST",
    content_type: "application/json",
    headers: {},
    is_active: true,
    user_id: 1,
    max_retries: 3,
    retry_delay_seconds: 60,
    timeout_seconds: 30,
    total_deliveries: 0,
    successful_deliveries: 0,
    failed_deliveries: 0,
    last_delivery_at: null,
    last_success_at: null,
    last_failure_at: null,
    created_at: "2026-02-01T08:00:00Z",
    updated_at: "2026-02-01T08:00:00Z",
    secret_prefix: "whsec_mock_secret_12...",
    ...overrides,
  };
}

function delivery(id: number, webhook_id: number, overrides: Partial<WebhookDelivery> = {}): WebhookDelivery {
  return {
    id,
    webhook_id,
    event_type: "project.created",
    event_id: `event_${id}`,
    status: "success",
    attempt_number: 1,
    response_status_code: 200,
    error_message: null,
    error_type: null,
    started_at: "2026-03-04T09:30:00Z",
    completed_at: "2026-03-04T09:30:00Z",
    duration_ms: 120,
    retry_count: 0,
    next_retry_at: null,
    ...overrides,
  };
}

export function mock(): MockRoute[] {
  let hooks: Webhook[] = [
    hook(1, "Project events", {
      description: "Send new projects to the team chat",
      url: "https://hooks.example.test/projects",
      events: ["project.created", "task.created", "invoice.paid"],
      total_deliveries: 2,
      successful_deliveries: 1,
      failed_deliveries: 1,
      last_delivery_at: "2026-03-04T09:30:00Z",
      last_success_at: "2026-03-04T09:30:00Z",
      last_failure_at: "2026-03-04T09:20:00Z",
    }),
    hook(2, "Client sync", {
      description: "Inactive test hook",
      url: "https://hooks.example.test/clients",
      events: ["client.created"],
      is_active: false,
      max_retries: 1,
      retry_delay_seconds: 15,
      timeout_seconds: 10,
    }),
  ];
  let deliveries: WebhookDelivery[] = [
    delivery(1, 1),
    delivery(2, 1, {
      event_type: "task.created",
      status: "failed",
      response_status_code: 500,
      error_message: "HTTP 500: Server error",
      error_type: "http_error",
      started_at: "2026-03-04T09:20:00Z",
      completed_at: "2026-03-04T09:20:00Z",
      duration_ms: 340,
    }),
  ];
  let nextHook = 3;
  let nextDelivery = 3;

  const find = (id: string | undefined) => hooks.find((h) => h.id === Number(id));
  const missing = () => problem(404, "Webhook not found");

  const secretFor = (id: number) => `whsec_mock_${id}_abcdefghijklmnopqrstuvwxyz012345`;
  const prefixFor = (secret: string) => `${secret.slice(0, 20)}...`;

  const setSecret = (found: Webhook, secret: string) => {
    found.secret_prefix = prefixFor(secret);
  };

  return [
    ["GET", "/api/v1/webhooks/events", () => ok({ events: allEvents })],
    ["GET", "/api/v1/webhooks", ({ query }) => {
      const active = query.get("is_active");
      const rows = hooks.filter((h) => active === null || (active === "true" ? h.is_active : !h.is_active));
      const page = paged(rows.map((h) => ({ ...h })), query);
      return ok({ ...page, webhooks: page.items });
    }],
    ["POST", "/api/v1/webhooks", ({ body }) => {
      const input = body as Partial<Webhook> & { generate_secret?: boolean };
      if (!input.name?.trim()) return problem(400, "name is required", { fields: { name: "name is required" } });
      if (!input.url?.trim()) return problem(400, "url is required", { fields: { url: "url is required" } });
      if (!input.events?.length) return problem(400, "events must be a non-empty list", { fields: { events: "events must be a non-empty list" } });
      const id = nextHook++;
      const secret = secretFor(id);
      const created = hook(id, input.name.trim(), {
        description: input.description?.trim() || null,
        url: input.url.trim(),
        events: [...input.events],
        http_method: input.http_method ?? "POST",
        content_type: input.content_type ?? "application/json",
        headers: input.headers ?? {},
        is_active: input.is_active ?? true,
        max_retries: input.max_retries ?? 3,
        retry_delay_seconds: input.retry_delay_seconds ?? 60,
        timeout_seconds: input.timeout_seconds ?? 30,
        created_at: now,
        updated_at: now,
        secret_prefix: input.generate_secret === false ? null : prefixFor(secret),
      });
      hooks = [created, ...hooks];
      const reply: WebhookCreated = {
        webhook: { ...created, ...(input.generate_secret === false ? {} : { secret }) },
        message: "Webhook created successfully",
      };
      return ok(reply, 201);
    }],
    ["GET", "/api/v1/webhooks/:id", ({ params }) => {
      const found = find(params.id);
      return found ? ok({ webhook: found }) : missing();
    }],
    ["PUT", "/api/v1/webhooks/:id", ({ params, body }) => applyUpdate(params.id, body)],
    ["PATCH", "/api/v1/webhooks/:id", ({ params, body }) => applyUpdate(params.id, body)],
    ["DELETE", "/api/v1/webhooks/:id", ({ params }) => {
      const found = find(params.id);
      if (!found) return missing();
      hooks = hooks.filter((h) => h.id !== found.id);
      deliveries = deliveries.filter((d) => d.webhook_id !== found.id);
      return ok({ success: true, message: "Webhook deleted successfully" });
    }],
    ["GET", "/api/v1/webhooks/:id/deliveries", ({ params, query }) => {
      const found = find(params.id);
      if (!found) return missing();
      const status = query.get("status");
      const rows = deliveries
        .filter((d) => d.webhook_id === found.id && (!status || d.status === status))
        .sort((a, b) => b.started_at.localeCompare(a.started_at) || b.id - a.id);
      const page = paged(rows.map((d) => ({ ...d })), query);
      return ok({ ...page, deliveries: page.items });
    }],
    ["POST", "/api/v1/webhooks/:id/test", ({ params }) => {
      const found = find(params.id);
      if (!found) return missing();
      if (!found.is_active) return problem(400, "Webhook is not active");
      const id = nextDelivery++;
      const sent = delivery(id, found.id, {
        event_type: "webhook.test",
        event_id: `test_${found.id}_${id}`,
        started_at: now,
        completed_at: now,
        duration_ms: 45,
      });
      deliveries = [sent, ...deliveries];
      found.total_deliveries += 1;
      found.successful_deliveries += 1;
      found.last_delivery_at = now;
      found.last_success_at = now;
      return ok({ success: true, delivery: sent, message: "Test webhook sent successfully" });
    }],
  ];

  function applyUpdate(id: string | undefined, body: unknown) {
    const found = find(id);
    if (!found) return missing();
    const input = body as Partial<Webhook> & { generate_secret?: boolean; regenerate_secret?: boolean };
    if (input.name !== undefined) {
      if (!input.name.trim()) return problem(400, "name is required", { fields: { name: "name is required" } });
      found.name = input.name.trim();
    }
    if (input.description !== undefined) found.description = input.description?.trim() || null;
    if (input.url !== undefined) found.url = input.url.trim();
    if (input.events !== undefined) found.events = [...input.events];
    if (input.http_method !== undefined) found.http_method = input.http_method;
    if (input.content_type !== undefined) found.content_type = input.content_type;
    if (input.headers !== undefined) found.headers = { ...input.headers };
    if (input.is_active !== undefined) found.is_active = input.is_active;
    if (input.max_retries !== undefined) found.max_retries = input.max_retries;
    if (input.retry_delay_seconds !== undefined) found.retry_delay_seconds = input.retry_delay_seconds;
    if (input.timeout_seconds !== undefined) found.timeout_seconds = input.timeout_seconds;
    if (input.generate_secret || input.regenerate_secret) {
      setSecret(found, `${secretFor(found.id).slice(0, 24)}${Math.random().toString(36).slice(2, 10)}`);
    }
    found.updated_at = now;
    return ok({ webhook: found, message: "Webhook updated successfully" });
  }
}
