// The pretend program for this area: used by `npm run dev`, the walk and tests.
import { ok, problem, type MockRoute } from "../../../mock/handle.ts";
import type { Execution, Rule, Template } from "./types/index.ts";
import type { JsonValue } from "./types/serde_json/JsonValue.ts";

const now = "2026-03-04T10:00:00Z";

function listOf(value: JsonValue | undefined): JsonValue[] {
  if (Array.isArray(value)) return value;
  if (value === null || value === undefined || value === false || value === "") return [];
  return [value];
}

function text(value: unknown): string {
  return typeof value === "string" ? value.trim() : value === null || value === undefined ? "" : String(value);
}


const ACTION_LABELS: Record<string, string> = {
  log_time: "Log Time Entry",
  send_notification: "Send Notification",
  update_status: "Update Status",
  assign_task: "Assign Task",
  create_task: "Create Task",
  update_project: "Update Project",
  send_email: "Send Email",
  webhook: "Trigger Webhook",
};

function sameValue(actual: JsonValue | undefined, expected: JsonValue | null): boolean {
  if (typeof actual === "number" || typeof expected === "number") {
    const a = Number(actual);
    const b = Number(expected);
    if (!Number.isNaN(a) && !Number.isNaN(b)) return a === b;
  }
  return actual === expected;
}

function conditionsMatch(conditions: JsonValue, data: JsonValue): boolean {
  if (!Array.isArray(conditions)) return false;
  const values = typeof data === "object" && data !== null && !Array.isArray(data) ? data : {};
  return conditions.every((raw) => {
    if (typeof raw !== "object" || raw === null || Array.isArray(raw)) return false;
    const condition = raw as Record<string, JsonValue>;
    const field = typeof condition.field === "string" ? condition.field : "";
    const operator = typeof condition.operator === "string" ? condition.operator : "";
    if (!(field in values)) return false;
    const actual = values[field];
    const expected = condition.value ?? null;
    switch (operator) {
      case "==":
        return sameValue(actual, expected);
      case "!=":
        return !sameValue(actual, expected);
      case ">":
        return Number(actual) > Number(expected);
      case ">=":
        return Number(actual) >= Number(expected);
      case "<":
        return Number(actual) < Number(expected);
      case "<=":
        return Number(actual) <= Number(expected);
      case "in":
        return Array.isArray(expected) && expected.some((item) => sameValue(actual, item));
      case "not_in":
        return Array.isArray(expected) && !expected.some((item) => sameValue(actual, item));
      case "contains":
        return String(actual ?? "").includes(String(expected ?? ""));
      default:
        return false;
    }
  });
}

export function mock(): MockRoute[] {
  let rules: Rule[] = [
    {
      id: 1,
      name: "Notify on task completion",
      description: "Sends a note when a task is done",
      trigger_type: "task_completed",
      trigger_conditions: [{ field: "status", operator: "==", value: "done" }],
      actions: [{ type: "send_notification", title: "Task done", message: "{{task.name}} is complete" }],
      enabled: true,
      priority: 10,
      user_id: 1,
      created_by: 1,
      created_at: "2026-02-01T09:00:00Z",
      updated_at: "2026-02-01T09:00:00Z",
      last_executed_at: "2026-03-03T12:00:00Z",
      execution_count: 3,
    },
    {
      id: 3,
      name: "Saved extras",
      description: null,
      trigger_type: "task_created",
      trigger_conditions: [{ field: "status", operator: "custom_op", value: "x", extra_key: "keep" }],
      actions: [
        { type: "mystery_action", foo: "bar" },
        { type: "send_notification", title: "Hi", message: "There", priority: "urgent", extra_flag: "keep" },
      ],
      enabled: true,
      priority: 0,
      user_id: 1,
      created_by: 1,
      created_at: "2026-02-06T09:00:00Z",
      updated_at: "2026-02-06T09:00:00Z",
      last_executed_at: null,
      execution_count: 0,
    },
    {
      id: 2,
      name: "Log time on invoice paid",
      description: null,
      trigger_type: "invoice_paid",
      trigger_conditions: [],
      actions: [{ type: "webhook", url: "https://example.test/hook", method: "POST", payload: {} }],
      enabled: false,
      priority: 0,
      user_id: 1,
      created_by: 1,
      created_at: "2026-02-05T09:00:00Z",
      updated_at: "2026-02-05T09:00:00Z",
      last_executed_at: null,
      execution_count: 0,
    },
  ];
  let templates: Template[] = [
    {
      id: 1,
      name: "Welcome task",
      description: "Make a first task when a project gets work",
      category: "Onboarding",
      tags: ["tasks", "onboarding"],
      trigger_type: "task_created",
      trigger_conditions: [],
      actions: [{ type: "create_task", project_id: "{{project_id}}", name: "Welcome call" }],
      is_public: true,
      created_by: 1,
      usage_count: 2,
      last_used_at: "2026-02-20T10:00:00Z",
      created_at: "2026-02-01T09:00:00Z",
      updated_at: "2026-02-01T09:00:00Z",
    },
    {
      id: 2,
      name: "Monthly reminder",
      description: "A note on the first logged hour",
      category: "Time",
      tags: ["time"],
      trigger_type: "time_logged",
      trigger_conditions: [],
      actions: [{ type: "send_notification", title: "Time logged", message: "{{duration_seconds}} seconds" }],
      is_public: false,
      created_by: 1,
      usage_count: 0,
      last_used_at: null,
      created_at: "2026-02-03T09:00:00Z",
      updated_at: "2026-02-03T09:00:00Z",
    },
  ];
  let executions: Execution[] = [
    {
      id: 2,
      rule_id: 1,
      executed_at: "2026-03-03T12:00:00Z",
      success: true,
      error_message: null,
      result: [{ action: { type: "send_notification" }, success: true, result: { sent: true, user_id: 1, pushed: 0 } }],
      trigger_event: { type: "task_completed", data: { task_id: 5 } },
      execution_time_ms: 4,
    },
    {
      id: 1,
      rule_id: 1,
      executed_at: "2026-03-01T09:00:00Z",
      success: false,
      error_message: "Some actions failed",
      result: [{ action: { type: "send_notification" }, success: false, error: "Action execution failed" }],
      trigger_event: { type: "task_completed", data: { task_id: 4 } },
      execution_time_ms: 6,
    },
  ];
  const findRule = (id: string | undefined) => rules.find((r) => r.id === Number(id));
  const findTemplate = (id: string | undefined) => templates.find((t) => t.id === Number(id));

  return [
    ["GET", "/api/workflows", () => ok({ workflows: rules })],
    ["POST", "/api/workflows", ({ body }) => {
      const input = body as Record<string, unknown>;
      const name = text(input.name);
      const triggerType = text(input.trigger_type);
      if (!name) return problem(400, "Workflow name is required", { fields: { name: "Workflow name is required" } });
      if (!triggerType) return problem(400, "Choose a trigger", { fields: { trigger_type: "Choose a trigger" } });
      const rule: Rule = {
        id: Math.max(0, ...rules.map((r) => r.id)) + 1,
        name,
        description: text(input.description) || null,
        trigger_type: triggerType,
        trigger_conditions: listOf(input.trigger_conditions as JsonValue) as JsonValue,
        actions: listOf(input.actions as JsonValue) as JsonValue,
        enabled: input.enabled === undefined ? true : Boolean(input.enabled),
        priority: Number(input.priority) || 0,
        user_id: 1,
        created_by: 1,
        created_at: now,
        updated_at: now,
        last_executed_at: null,
        execution_count: 0,
      };
      rules = [...rules, rule];
      return ok({ success: true, workflow: rule }, 201);
    }],
    ["GET", "/api/workflows/:workflow_id", ({ params }) => {
      const rule = findRule(params.workflow_id);
      if (!rule) return problem(404, "Workflow not found");
      return ok({ workflow: rule });
    }],
    ["PUT", "/api/workflows/:workflow_id", ({ params, body }) => {
      const rule = findRule(params.workflow_id);
      if (!rule) return problem(404, "Workflow not found");
      const input = body as Record<string, unknown>;
      if ("name" in input && text(input.name)) rule.name = text(input.name);
      if ("description" in input) rule.description = text(input.description) || null;
      if ("trigger_type" in input && text(input.trigger_type)) rule.trigger_type = text(input.trigger_type);
      if ("trigger_conditions" in input) rule.trigger_conditions = listOf(input.trigger_conditions as JsonValue) as JsonValue;
      if ("actions" in input) rule.actions = listOf(input.actions as JsonValue) as JsonValue;
      if ("enabled" in input) rule.enabled = Boolean(input.enabled);
      if ("priority" in input) rule.priority = Number(input.priority) || 0;
      rule.updated_at = now;
      return ok({ success: true, workflow: rule });
    }],
    ["DELETE", "/api/workflows/:workflow_id", ({ params }) => {
      if (!findRule(params.workflow_id)) return problem(404, "Workflow not found");
      rules = rules.filter((r) => r.id !== Number(params.workflow_id));
      executions = executions.filter((e) => e.rule_id !== Number(params.workflow_id));
      return ok({ success: true });
    }],
    ["POST", "/api/workflows/:workflow_id/test", ({ params, body }) => {
      const rule = findRule(params.workflow_id);
      if (!rule) return problem(404, "Workflow not found");
      const input = (body ?? {}) as Record<string, unknown>;
      const given = input.event as { type?: string; data?: Record<string, JsonValue> } | undefined;
      if (given && given.type && given.type !== rule.trigger_type) {
        return ok({ success: false, message: "Trigger conditions not met", execution_time_ms: 0, results: [], executed: false });
      }
      const actions = Array.isArray(rule.actions) ? rule.actions : [];
      const results = actions.map((action) => ({
        action: { type: (action as { type?: string }).type ?? "" },
        success: true,
      }));
      const run: Execution = {
        id: Math.max(0, ...executions.map((e) => e.id)) + 1,
        rule_id: rule.id,
        executed_at: now,
        success: true,
        error_message: null,
        result: results,
        trigger_event: given ?? { type: rule.trigger_type, data: {} },
        execution_time_ms: 2,
      };
      executions = [run, ...executions];
      rule.execution_count += 1;
      rule.last_executed_at = now;
      return ok({ success: true, message: "Workflow executed successfully", execution_time_ms: 2, results });
    }],
    ["GET", "/api/v1/workflows/executions", ({ query }) => {
      const ruleId = query.get("rule_id");
      const limit = Math.max(1, Math.min(Number(query.get("limit")) || 50, 200));
      const list = executions
        .filter((e) => !ruleId || e.rule_id === Number(ruleId))
        .slice()
        .sort((a, b) => String(b.executed_at).localeCompare(String(a.executed_at)) || b.id - a.id)
        .slice(0, limit);
      return ok({ executions: list });
    }],
    ["POST", "/api/v1/workflows/:workflow_id/toggle", ({ params }) => {
      const rule = findRule(params.workflow_id);
      if (!rule) return problem(404, "Workflow not found");
      rule.enabled = !rule.enabled;
      return ok({ success: true, enabled: rule.enabled });
    }],
    ["POST", "/api/v1/workflows/:workflow_id/builder", ({ params, body }) => {
      const rule = findRule(params.workflow_id);
      if (!rule) return problem(404, "Workflow not found");
      const input = body as Record<string, unknown>;
      if ("trigger_type" in input && text(input.trigger_type)) rule.trigger_type = text(input.trigger_type);
      if ("trigger_conditions" in input) rule.trigger_conditions = listOf(input.trigger_conditions as JsonValue) as JsonValue;
      if ("actions" in input) rule.actions = listOf(input.actions as JsonValue) as JsonValue;
      rule.updated_at = now;
      return ok({ success: true, workflow: rule });
    }],
    ["POST", "/api/v1/workflows/try", ({ body }) => {
      const input = (body ?? {}) as Record<string, unknown>;
      if (!text(input.trigger_type)) return problem(400, "Choose a trigger", { fields: { trigger_type: "Choose a trigger" } });
      const conditions = listOf(input.trigger_conditions as JsonValue);
      const actions = listOf(input.actions as JsonValue);
      const matched = conditionsMatch(conditions, (input.data ?? {}) as JsonValue);
      const list = matched
        ? actions
            .filter((action): action is Record<string, JsonValue> => typeof action === "object" && action !== null && !Array.isArray(action))
            .map((action) => {
              const type = typeof action.type === "string" ? action.type : "";
              return { type, label: ACTION_LABELS[type] ?? type };
            })
        : [];
      return ok({ ok: true, matched, error: null, actions: list });
    }],
    ["GET", "/api/v1/workflows/templates", () =>
      ok({ templates: [...templates].sort((a, b) => `${a.category ?? ""}${a.name}`.localeCompare(`${b.category ?? ""}${b.name}`)) }),
    ],
    ["GET", "/api/v1/workflows/templates/:template_id", ({ params }) => {
      const template = findTemplate(params.template_id);
      if (!template) return problem(404, "Workflow template not found");
      return ok({ template });
    }],
    ["POST", "/api/v1/workflows/templates", ({ body }) => {
      const input = body as Record<string, unknown>;
      const name = text(input.name);
      const triggerType = text(input.trigger_type);
      if (!name) return problem(400, "Template name is required", { fields: { name: "Template name is required" } });
      if (!triggerType) return problem(400, "Choose a trigger", { fields: { trigger_type: "Choose a trigger" } });
      const tags = Array.isArray(input.tags)
        ? input.tags.map((tag) => text(tag)).filter(Boolean)
        : text(input.tags).split(",").map((tag) => tag.trim()).filter(Boolean);
      const template: Template = {
        id: Math.max(0, ...templates.map((t) => t.id)) + 1,
        name,
        description: text(input.description) || null,
        category: text(input.category) || null,
        tags,
        trigger_type: triggerType,
        trigger_conditions: listOf(input.trigger_conditions as JsonValue) as JsonValue,
        actions: listOf(input.actions as JsonValue) as JsonValue,
        is_public: Boolean(input.is_public),
        created_by: 1,
        usage_count: 0,
        last_used_at: null,
        created_at: now,
        updated_at: now,
      };
      templates = [...templates, template];
      return ok({ success: true, template }, 201);
    }],
    ["PUT", "/api/v1/workflows/templates/:template_id", ({ params, body }) => {
      const template = findTemplate(params.template_id);
      if (!template) return problem(404, "Workflow template not found");
      const input = body as Record<string, unknown>;
      if ("name" in input && text(input.name)) template.name = text(input.name);
      if ("description" in input) template.description = text(input.description) || null;
      if ("category" in input) template.category = text(input.category) || null;
      if ("tags" in input) {
        template.tags = Array.isArray(input.tags)
          ? input.tags.map((tag) => text(tag)).filter(Boolean)
          : text(input.tags).split(",").map((tag) => tag.trim()).filter(Boolean);
      }
      if ("trigger_type" in input && text(input.trigger_type)) template.trigger_type = text(input.trigger_type);
      if ("trigger_conditions" in input) template.trigger_conditions = listOf(input.trigger_conditions as JsonValue) as JsonValue;
      if ("actions" in input) template.actions = listOf(input.actions as JsonValue) as JsonValue;
      if ("is_public" in input) template.is_public = Boolean(input.is_public);
      template.updated_at = now;
      return ok({ success: true, template });
    }],
    ["DELETE", "/api/v1/workflows/templates/:template_id", ({ params }) => {
      if (!findTemplate(params.template_id)) return problem(404, "Workflow template not found");
      templates = templates.filter((t) => t.id !== Number(params.template_id));
      return ok({ success: true });
    }],
    ["POST", "/api/v1/workflows/templates/:template_id/use", ({ params, body }) => {
      const template = findTemplate(params.template_id);
      if (!template) return problem(404, "Workflow template not found");
      const input = (body ?? {}) as Record<string, unknown>;
      const rule: Rule = {
        id: Math.max(0, ...rules.map((r) => r.id)) + 1,
        name: text(input.name) || template.name,
        description: template.description,
        trigger_type: template.trigger_type,
        trigger_conditions: template.trigger_conditions,
        actions: template.actions,
        enabled: true,
        priority: 0,
        user_id: 1,
        created_by: 1,
        created_at: now,
        updated_at: now,
        last_executed_at: null,
        execution_count: 0,
      };
      rules = [...rules, rule];
      template.usage_count += 1;
      template.last_used_at = now;
      return ok({ success: true, workflow: rule, workflow_id: rule.id }, 201);
    }],
  ];
}
