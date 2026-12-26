// The pretend program for this area: used by `npm run dev`, the walk and tests.
import { ok, problem, type MockRoute } from "../../../mock/handle.ts";
import type { Policy, PolicyLevel } from "./types/index.ts";

const NOW = "2026-03-04T10:00:00Z";

export function mock(): MockRoute[] {
  const level = (id: number, policy_id: number, offset: number, fee: string | null, value: number | null, sort: number, active = true): PolicyLevel => ({
    id,
    policy_id,
    days_offset: offset,
    template_name: offset < 0 ? "upcoming" : "reminder",
    late_fee_type: fee,
    late_fee_value: value,
    sort_order: sort,
    active,
  });
  let nextPolicy = 3;
  let nextLevel = 5;
  let policies: Policy[] = [
    {
      id: 1,
      name: "Standard",
      active: true,
      is_default: true,
      created_at: NOW,
      updated_at: NOW,
      levels: [level(1, 1, -5, null, null, 1), level(2, 1, 0, "fixed", 5, 2), level(3, 1, 15, "percent_annual", 10, 3, false)],
    },
    {
      id: 2,
      name: "Second reminder",
      active: false,
      is_default: false,
      created_at: NOW,
      updated_at: NOW,
      levels: [],
    },
  ];
  const find = (id: string | undefined) => policies.find((p) => p.id === Number(id));
  const missing = () => problem(404, "Reminder policy not found");
  const makeLevels = (policyId: number, body: Record<string, unknown>): PolicyLevel[] => {
    const list = Array.isArray(body.levels) ? (body.levels as Record<string, unknown>[]) : [];
    return list.map((row, index) => ({
      id: nextLevel++,
      policy_id: policyId,
      days_offset: Number(row.days_offset ?? 0),
      template_name: row.template_name ? String(row.template_name) : null,
      late_fee_type: row.late_fee_type ? String(row.late_fee_type) : null,
      late_fee_value: row.late_fee_value === null || row.late_fee_value === undefined || row.late_fee_value === "" ? null : Number(row.late_fee_value),
      sort_order: Number(row.sort_order ?? index),
      active: row.active === undefined ? true : Boolean(row.active),
    }));
  };
  return [
    ["GET", "/api/v1/reminder-policies", () => ok({ policies, reminder_policies: policies })],
    ["POST", "/api/v1/reminder-policies", ({ body }) => {
      const input = (body ?? {}) as Record<string, unknown>;
      if (!input.name || !String(input.name).trim()) {
        return problem(400, "Policy name is required.", { code: "validation_error", fields: { name: "Policy name is required." } });
      }
      const id = nextPolicy++;
      const isDefault = Boolean(input.is_default);
      if (isDefault) for (const p of policies) p.is_default = false;
      const policy: Policy = {
        id,
        name: String(input.name).trim(),
        active: input.active === undefined ? true : Boolean(input.active),
        is_default: isDefault,
        created_at: NOW,
        updated_at: NOW,
        levels: makeLevels(id, input),
      };
      policies = [policy, ...policies];
      return ok({ message: `Reminder policy '${policy.name}' created.`, policy }, 201);
    }],
    ["GET", "/api/v1/reminder-policies/:id", ({ params }) => {
      const policy = find(params.id);
      return policy ? ok({ policy }) : missing();
    }],
    ["PUT", "/api/v1/reminder-policies/:id", ({ params, body }) => {
      const policy = find(params.id);
      if (!policy) return missing();
      const input = (body ?? {}) as Record<string, unknown>;
      if (input.name !== undefined && !String(input.name).trim()) {
        return problem(400, "Policy name is required.", { code: "validation_error", fields: { name: "Policy name is required." } });
      }
      if (input.is_default !== undefined && Boolean(input.is_default) && !policy.is_default) {
        for (const p of policies) p.is_default = false;
      }
      policy.name = input.name === undefined ? policy.name : String(input.name).trim();
      policy.active = input.active === undefined ? policy.active : Boolean(input.active);
      policy.is_default = input.is_default === undefined ? policy.is_default : Boolean(input.is_default);
      policy.updated_at = NOW;
      if (Array.isArray(input.levels)) policy.levels = makeLevels(policy.id, input);
      return ok({ message: `Reminder policy '${policy.name}' updated.`, policy });
    }],
    ["DELETE", "/api/v1/reminder-policies/:id", ({ params }) => {
      const policy = find(params.id);
      if (!policy) return missing();
      policies = policies.filter((p) => p.id !== policy.id);
      return ok({ message: `Reminder policy '${policy.name}' deleted.` });
    }],
  ];
}
