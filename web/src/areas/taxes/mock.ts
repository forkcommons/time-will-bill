// The pretend program for this area: used by `npm run dev`, the walk and tests.
import { ok, problem, paged, type MockRoute } from "../../../mock/handle.ts";
import type { TaxRule } from "./types/index.ts";

export function mock(): MockRoute[] {
  const choices = {
    clients: [{ id: 1, name: "Example Client" }, { id: 2, name: "Example Harbour Company" }],
    projects: [{ id: 1, name: "Harbour lease" }],
  };
  const make = (id: number, name: string, rate: number, extra: Partial<TaxRule> = {}): TaxRule => ({
    id, name, country: null, region: null, client_id: null, client_name: null, project_id: null, project_name: null, tax_code: null,
    rate_percent: rate, compound: false, inclusive: false, start_date: null, end_date: null, active: true,
    created_at: "2026-03-01T08:00:00Z", updated_at: "2026-03-01T08:00:00Z", ...extra,
  });
  let rules = [
    make(1, "VAT standard rate", 21, { client_id: 1, client_name: "Example Client", tax_code: "VAT", country: "BE" }),
    make(2, "Sales tax of the harbour project with a rather long name", 8.875, { project_id: 1, project_name: "Harbour lease", start_date: "2026-01-01", end_date: "2026-12-31" }),
    make(3, "Old reduced rate", 6, { active: false }),
  ];
  const find = (id: string | undefined) => rules.find((r) => r.id === Number(id));
  const missing = () => problem(404, "Tax rule not found");
  const fill = (rule: TaxRule, body: unknown) => {
    const input = body as Record<string, unknown>;
    Object.assign(rule, input, { rate_percent: Number(input.rate_percent ?? rule.rate_percent) });
    rule.client_id = input.client_id ? Number(input.client_id) : null;
    rule.project_id = input.project_id ? Number(input.project_id) : null;
    rule.client_name = choices.clients.find((c) => c.id === rule.client_id)?.name ?? null;
    rule.project_name = choices.projects.find((p) => p.id === rule.project_id)?.name ?? null;
  };
  return [
    ["GET", "/api/v1/tax-rules", ({ query }) => ok(paged(rules, query))],
    ["GET", "/api/v1/tax-rules/choices", () => ok(choices)],
    ["GET", "/api/v1/tax-rules/:id", ({ params }) => {
      const rule = find(params.id);
      return rule ? ok(rule) : missing();
    }],
    ["POST", "/api/v1/tax-rules", ({ body }) => {
      const rule = make(Math.max(0, ...rules.map((r) => r.id)) + 1, "", 0);
      fill(rule, body);
      rules = [rule, ...rules];
      return ok({ message: "Tax rule created successfully", tax_rule: { id: rule.id } }, 201);
    }],
    ["PUT", "/api/v1/tax-rules/:id", ({ params, body }) => {
      const rule = find(params.id);
      if (!rule) return missing();
      fill(rule, body);
      return ok({ message: "Tax rule updated successfully" });
    }],
    ["DELETE", "/api/v1/tax-rules/:id", ({ params }) => {
      if (!find(params.id)) return missing();
      rules = rules.filter((r) => r.id !== Number(params.id));
      return ok({ message: "Tax rule deleted successfully" });
    }],
  ];
}
