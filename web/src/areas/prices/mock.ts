// The pretend program for this area: used by `npm run dev`, the walk and tests.
import { ok, problem, type MockRoute } from "../../../mock/handle.ts";
import type { CategoryChoice, Currency, ExchangeRate, Line, PriceList, ProjectCost } from "./types/index.ts";

const at = "2026-03-01T08:00:00Z";
const people = [{ id: 1, name: "Alex Example" }, { id: 2, name: "Sam Sample" }];
const categories: CategoryChoice[] = [{ id: 1, name: "Travel", is_active: true }, { id: 2, name: "Materials", is_active: true }];

export function mock(): MockRoute[] {
  const line = (id: number, user: number | null, rate: number, from: string | null, to: string | null, client: number | null = null): Line => ({
    id, project_id: null, client_id: client, user_id: user, username: null, user_display_name: people.find((p) => p.id === user)?.name ?? null,
    hourly_rate: rate, effective_from: from, effective_to: to, created_at: at, updated_at: at,
  });
  let personLines = [line(1, 1, 90, null, "2025-12-31"), line(2, 1, 95, "2026-01-01", null), line(3, 2, 70, null, null)];
  let clientLines = [line(1, null, 110, "2026-01-01", null, 1), line(2, 2, 85, null, null, 1)];
  const list = (lines: Line[], client: boolean): PriceList => ({
    lines, currency_code: "EUR", own_currency: client ? "EUR" : null, people, currencies: ["CHF", "EUR", "USD"],
    name: client ? "Example Client" : null, default_hourly_rate: client ? 100 : null,
  });
  const make = (id: number, description: string, category: number, amount: number, date: string, extra: Partial<ProjectCost> = {}): ProjectCost => ({
    id, project_id: 1, user_id: 1, description, category: categories[category - 1]!.name.toLowerCase(), category_id: category,
    category_name: categories[category - 1]!.name, amount, currency_code: "EUR", billable: true, invoiced: false, invoice_id: null,
    invoice_item_id: null, recurring_cost_id: null, cost_date: date, notes: null, receipt_path: null, created_at: at, updated_at: at,
    project: "Harbour lease", user: "Alex Example", ...extra,
  });
  let costs = [
    make(1, "Train to the site visit and back, second class", 1, 84.5, "2026-02-26"),
    make(2, "Sample boards", 2, 210, "2026-02-12", { invoiced: true, invoice_id: 4 }),
    make(3, "Printing", 2, 18, "2026-02-03", { billable: false }),
  ];
  let currencies: Currency[] = [
    { code: "CHF", name: "Swiss franc", symbol: "CHF", decimal_places: 2, is_active: true },
    { code: "EUR", name: "Euro", symbol: "€", decimal_places: 2, is_active: true },
    { code: "USD", name: "US dollar", symbol: "$", decimal_places: 2, is_active: false },
  ];
  let rates: ExchangeRate[] = [{ id: 1, base_code: "EUR", quote_code: "CHF", rate: 0.9412, date: "2026-03-02", source: "exchangerate.host" }];
  let costRows = [{ id: 1, user_id: 1, cost_rate: 42, start_date: null }, { id: 2, user_id: 1, cost_rate: 46.5, start_date: "2026-01-01" }];
  const sum = (rows: ProjectCost[]) => Math.round(rows.reduce((s, c) => s + c.amount, 0) * 100) / 100;
  const effect = { changed_entries: 12, changed_hours: 31.5 };
  const num = (v: unknown) => Number(v);
  const lineFrom = (body: unknown, id: number, client: number | null) => {
    const b = body as { user_id: number | null; hourly_rate: string; effective_from: string; effective_to: string };
    return line(id, b.user_id, num(b.hourly_rate), b.effective_from || null, b.effective_to || null, client);
  };

  return [
    ["GET", "/api/v1/price-lists/person", () => ok(list(personLines, false))],
    ["POST", "/api/v1/price-lists/person", ({ body }) => {
      const made = lineFrom(body, personLines.length + 10, null);
      personLines = [...personLines, made];
      return ok({ line: made, repriced: null }, 201);
    }],
    ["PUT", "/api/v1/price-lists/person/:id", ({ params }) => ok({ line: personLines.find((l) => l.id === num(params.id)), repriced: null })],
    ["DELETE", "/api/v1/price-lists/person/:id", ({ params }) => ((personLines = personLines.filter((l) => l.id !== num(params.id))), ok(null, 204))],
    ["GET", "/api/v1/price-lists/clients", () => ok({ clients: [{ id: 1, name: "Example Client" }, { id: 2, name: "Other Sample" }] })],
    ["GET", "/api/v1/price-lists/clients/:id", () => ok(list(clientLines, true))],
    ["POST", "/api/v1/price-lists/clients/:id", ({ body }) => {
      const made = lineFrom(body, clientLines.length + 10, 1);
      clientLines = [...clientLines, made];
      return ok({ line: made, repriced: null }, 201);
    }],
    ["PUT", "/api/v1/price-lists/client-lines/:id", ({ params }) => ok({ line: clientLines.find((l) => l.id === num(params.id)), repriced: null })],
    ["DELETE", "/api/v1/price-lists/client-lines/:id", ({ params }) => ((clientLines = clientLines.filter((l) => l.id !== num(params.id))), ok(null, 204))],
    ["GET", "/api/v1/clients/:id/prepaid", () => ok({
      client_name: "Example Client", plan_hours: 20, reset_day: 1,
      periods: [
        { month: "2026-03-01", plan_hours: 20, consumed_hours: 6.5, remaining_hours: 13.5 },
        { month: "2026-02-01", plan_hours: 20, consumed_hours: 20, remaining_hours: 0 },
      ],
    })],
    ["PUT", "/api/v1/clients/:id/price-currency", ({ body }) => ok(body)],
    ["PUT", "/api/v1/projects/:id/price-currency", ({ body }) => ok(body)],
    ["POST", "/api/v1/prices/reprice", () => ok({ checked: 40, changed: 7, no_rate: 1, skipped_billed: 3, old_amount: 1200, new_amount: 1380 })],
    ["GET", "/api/v1/price-lists/people", () => ok({ people })],
    ["GET", "/api/v1/users/:id/cost-rates", ({ params }) => ok({ cost_rates: costRows.filter((r) => r.user_id === num(params.id)) })],
    ["POST", "/api/v1/users/:id/cost-rates/preview", () => ok(effect)],
    ["POST", "/api/v1/users/:id/cost-rates/apply", ({ params, body }) => {
      const b = body as { action: string; row_id?: number; cost_rate?: string; start_date?: string };
      costRows = b.action === "delete"
        ? costRows.filter((r) => r.id !== b.row_id)
        : [...costRows, { id: costRows.length + 10, user_id: num(params.id), cost_rate: num(b.cost_rate), start_date: (b.start_date || null) as string }];
      return ok(effect);
    }],
    ["GET", "/api/v1/projects/:id/costs", ({ query }) => {
      const rows = costs.filter((c) => !query.get("category_id") || c.category_id === num(query.get("category_id")));
      return ok({
        project_name: "Harbour lease", costs: rows, count: rows.length, total_costs: sum(rows), billable_costs: sum(rows.filter((c) => c.billable)),
        pagination: { page: 1, per_page: 50, total: rows.length, pages: 1, has_next: false, has_prev: false, next_page: null, prev_page: null },
        category_breakdown: categories.map((c) => ({ category: c.name, category_id: c.id, total_amount: sum(rows.filter((r) => r.category_id === c.id)), count: rows.filter((r) => r.category_id === c.id).length })),
        categories, currency_code: "EUR", currencies: ["CHF", "EUR"],
      });
    }],
    ["POST", "/api/v1/projects/:id/costs", ({ body }) => {
      const b = body as { description: string; category_id: number; amount: string; cost_date: string };
      const made = make(costs.length + 10, b.description, b.category_id, num(b.amount), b.cost_date);
      costs = [made, ...costs];
      return ok({ message: "Project cost created successfully", cost: made }, 201);
    }],
    ["PUT", "/api/v1/project-costs/:id", ({ params }) => ok({ cost: costs.find((c) => c.id === num(params.id)) })],
    ["DELETE", "/api/v1/project-costs/:id", ({ params }) => {
      if (costs.find((c) => c.id === num(params.id))?.invoiced) return problem(409, "Cannot delete cost that has been invoiced");
      costs = costs.filter((c) => c.id !== num(params.id));
      return ok({ message: "Project cost deleted successfully" });
    }],
    ["GET", "/api/v1/currencies", () => ok({ currencies, choices: ["CHF", "EUR"] })],
    ["POST", "/api/v1/currencies", ({ body }) => {
      const b = body as Currency;
      currencies = [...currencies, { ...b, code: b.code.toUpperCase() }];
      return ok({ message: "Currency created successfully", currency: { code: b.code } }, 201);
    }],
    ["PUT", "/api/v1/currencies/:code", () => ok({ message: "Currency updated successfully" })],
    ["GET", "/api/v1/exchange-rates", () => ok({ exchange_rates: rates })],
    ["POST", "/api/v1/exchange-rates", ({ body }) => {
      const b = body as ExchangeRate;
      rates = [...rates, { ...b, id: rates.length + 10, rate: num(b.rate) }];
      return ok({ message: "Exchange rate created successfully" }, 201);
    }],
    ["PUT", "/api/v1/exchange-rates/:id", () => ok({ message: "Exchange rate updated successfully" })],
    ["POST", "/api/v1/exchange-rates/fetch", () => ok({ updated: 2 })],
  ];
}
