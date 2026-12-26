// The pretend program for this area: used by `npm run dev`, the walk and tests.
import { ok, problem, type MockRoute } from "../../../mock/handle.ts";
import type { CategoryChoice, Currency, ExchangeRate, Fee, Good, Line, PriceList, ProjectCost, RateOverride, RecurringCost } from "./types/index.ts";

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
  let recurring: RecurringCost[] = [
    { id: 1, project_id: 1, user_id: 1, user: "sam", description: "Monthly hosting", category: "hosting", category_id: 1, category_name: "Travel", amount: 20, billable: true, currency_code: "EUR", frequency: "monthly", interval: 1, next_run_date: "2026-04-01", start_date: "2026-01-01", end_date: null, is_active: true, ask_amount: false, last_generated_at: "2026-03-01T02:00:00Z", created_at: at, updated_at: at },
  ];
  let goods: Good[] = [
    { id: 1, project_id: 1, invoice_id: null, name: "Setup kit", description: "Cables and mounts", category: "product", quantity: 2, unit_price: 40, total_amount: 80, currency_code: "EUR", billable: true, sku: "KIT-1", stock_item_id: null, created_by: 1, creator: "sam", created_at: at, updated_at: at },
    { id: 2, project_id: 1, invoice_id: null, name: "Training", description: null, category: "service", quantity: 1, unit_price: 0, total_amount: 0, currency_code: "EUR", billable: false, sku: null, stock_item_id: null, created_by: 1, creator: "sam", created_at: at, updated_at: at },
  ];
  let fees: Fee[] = [
    { id: 1, project_id: 1, name: "Design stage", fee_date: "2026-01-15", amount: 1200, invoice_id: 1, invoice_item_id: 1, is_billed: true, invoice_number: "INV-2026-001", created_by: 1, created_at: at },
    { id: 2, project_id: 1, name: "Build stage", fee_date: "2026-02-15", amount: 1500, invoice_id: null, invoice_item_id: null, is_billed: false, invoice_number: null, created_by: 1, created_at: at },
  ];
  let projectRates: RateOverride[] = [
    { id: 1, project_id: 1, user_id: 2, username: "ann", user_display_name: "Ann Example", hourly_rate: 110, effective_from: "2026-01-01", effective_to: null, created_at: at, updated_at: at },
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
  const num = (v: unknown, fallback = 0) => (typeof v === "number" ? v : typeof v === "string" && v !== "" ? Number(v) : fallback);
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
    ["PATCH", "/api/v1/project-costs/:id", ({ params }) => ok({ cost: costs.find((c) => c.id === num(params.id)) })],
    ["GET", "/api/v1/projects/:id/recurring-costs", ({ params }) => ok({ recurring_costs: recurring.filter((r) => r.project_id === num(params.id)), pagination: { page: 1, per_page: 50, total: recurring.length, pages: 1, has_next: false, has_prev: false, next_page: null, prev_page: null } })],
    ["POST", "/api/v1/projects/:id/recurring-costs", ({ params, body }) => {
      const b = body as { description: string; category_id: number; amount: string; frequency: string; next_run_date: string; interval?: number; billable?: boolean; is_active?: boolean; currency_code?: string; end_date?: string };
      const cat = categories.find((c) => c.id === num(b.category_id));
      const id = Math.max(0, ...recurring.map((r) => r.id)) + 1;
      const item: RecurringCost = { id, project_id: num(params.id), user_id: 1, user: "sam", description: b.description, category: cat?.name.toLowerCase() ?? "other", category_id: cat?.id ?? null, category_name: cat?.name ?? "Other", amount: num(b.amount), billable: b.billable !== false, currency_code: b.currency_code || "EUR", frequency: b.frequency || "monthly", interval: num(b.interval, 1), next_run_date: b.next_run_date || "2026-04-01", start_date: b.next_run_date || null, end_date: b.end_date || null, is_active: b.is_active !== false, ask_amount: false, last_generated_at: null, created_at: at, updated_at: at };
      recurring = [...recurring, item];
      return ok({ recurring_cost: item }, 201);
    }],
    ["POST", "/api/v1/projects/:id/recurring-costs/:rid/generate-now", () => ok({ success: true, cost_id: costs.length + 1 })],
    ["GET", "/api/v1/recurring-costs/:id", ({ params }) => {
      const item = recurring.find((r) => r.id === num(params.id));
      return item ? ok({ recurring_cost: item }) : problem(404, "Recurring cost not found");
    }],
    ["PATCH", "/api/v1/recurring-costs/:id", ({ params, body }) => {
      const item = recurring.find((r) => r.id === num(params.id));
      if (!item) return problem(404, "Recurring cost not found");
      const b = body as { description?: string; amount?: string; frequency?: string; next_run_date?: string };
      if (b.description !== undefined) item.description = b.description;
      if (b.amount !== undefined) item.amount = num(b.amount, item.amount);
      if (b.frequency !== undefined) item.frequency = b.frequency;
      if (b.next_run_date !== undefined) item.next_run_date = b.next_run_date;
      return ok({ recurring_cost: item });
    }],
    ["DELETE", "/api/v1/recurring-costs/:id", ({ params }) => {
      recurring = recurring.filter((r) => r.id !== num(params.id));
      return ok({ message: "Recurring cost deleted successfully" });
    }],
    ["GET", "/api/v1/projects/:id/goods", ({ params }) => {
      const list = goods.filter((g) => g.project_id === num(params.id));
      return ok({ goods: list, total_amount: list.reduce((s, g) => s + g.total_amount, 0), billable_amount: list.filter((g) => g.billable).reduce((s, g) => s + g.total_amount, 0), count: list.length });
    }],
    ["POST", "/api/v1/projects/:id/goods", ({ params, body }) => {
      const b = body as { name?: string; description?: string; category?: string; quantity?: number; unit_price?: number; sku?: string; billable?: boolean; currency_code?: string };
      const id = Math.max(0, ...goods.map((g) => g.id)) + 1;
      const quantity = num(b.quantity, 1);
      const unit = num(b.unit_price);
      const g: Good = { id, project_id: num(params.id), invoice_id: null, name: String(b.name ?? "Good"), description: b.description || null, category: b.category || "product", quantity, unit_price: unit, total_amount: Math.round(quantity * unit * 100) / 100, currency_code: b.currency_code || "EUR", billable: b.billable !== false, sku: b.sku || null, stock_item_id: null, created_by: 1, creator: "sam", created_at: at, updated_at: at };
      goods = [...goods, g];
      return ok({ good: g }, 201);
    }],
    ["PUT", "/api/v1/projects/:id/goods/:good_id", ({ params, body }) => {
      const g = goods.find((x) => x.id === num(params.good_id));
      if (!g) return problem(404, "Extra good not found");
      const b = body as { name?: string; quantity?: number; unit_price?: number };
      if (typeof b.name === "string") g.name = b.name;
      if (b.quantity !== undefined) g.quantity = num(b.quantity, g.quantity);
      if (b.unit_price !== undefined) g.unit_price = num(b.unit_price, g.unit_price);
      g.total_amount = Math.round(g.quantity * g.unit_price * 100) / 100;
      return ok({ good: g });
    }],
    ["PATCH", "/api/v1/projects/:id/goods/:good_id", ({ params, body }) => {
      const g = goods.find((x) => x.id === num(params.good_id));
      if (!g) return problem(404, "Extra good not found");
      const b = body as { name?: string; quantity?: number; unit_price?: number };
      if (typeof b.name === "string") g.name = b.name;
      if (b.quantity !== undefined) g.quantity = num(b.quantity, g.quantity);
      if (b.unit_price !== undefined) g.unit_price = num(b.unit_price, g.unit_price);
      g.total_amount = Math.round(g.quantity * g.unit_price * 100) / 100;
      return ok({ good: g });
    }],
    ["DELETE", "/api/v1/projects/:id/goods/:good_id", ({ params }) => {
      goods = goods.filter((g) => g.id !== num(params.good_id));
      return ok({ message: "Extra good deleted successfully" });
    }],
    ["POST", "/api/v1/projects/:id/fees/monthly", ({ params, body }) => {
      const b = body as { name?: string; amount?: string; first_date?: string; months?: number };
      const months = num(b.months, 1);
      const first = typeof b.first_date === "string" && b.first_date ? b.first_date : "2026-01-01";
      const start = new Date(`${first}T00:00:00Z`);
      const made: Fee[] = [];
      for (let i = 0; i < months; i++) {
        const id = Math.max(0, ...fees.map((f) => f.id)) + 1 + i;
        const day = new Date(Date.UTC(start.getUTCFullYear(), start.getUTCMonth() + i, Math.min(start.getUTCDate(), 28)));
        made.push({ id, project_id: num(params.id), name: String(b.name ?? "Fee"), fee_date: day.toISOString().slice(0, 10), amount: num(b.amount), invoice_id: null, invoice_item_id: null, is_billed: false, invoice_number: null, created_by: 1, created_at: at });
      }
      fees = [...fees, ...made];
      return ok({ message: "Monthly fees added", fees: made }, 201);
    }],
    ["POST", "/api/v1/projects/:id/fees", ({ params, body }) => {
      const b = body as { name?: string; fee_date?: string; amount?: string };
      const id = Math.max(0, ...fees.map((f) => f.id)) + 1;
      const fee: Fee = { id, project_id: num(params.id), name: String(b.name ?? "Fee"), fee_date: typeof b.fee_date === "string" ? b.fee_date : "2026-03-01", amount: num(b.amount), invoice_id: null, invoice_item_id: null, is_billed: false, invoice_number: null, created_by: 1, created_at: at };
      fees = [...fees, fee];
      return ok({ message: "Fee added", fee }, 201);
    }],
    ["PUT", "/api/v1/projects/:id/fees/:fee_id", ({ params, body }) => {
      const fee = fees.find((f) => f.id === num(params.fee_id));
      if (!fee) return problem(404, "Fee not found");
      const b = body as { name?: string; fee_date?: string; amount?: string };
      if (typeof b.name === "string") fee.name = b.name;
      if (typeof b.fee_date === "string") fee.fee_date = b.fee_date;
      if (b.amount !== undefined) fee.amount = num(b.amount, fee.amount);
      return ok({ message: "Fee saved", fee });
    }],
    ["PATCH", "/api/v1/projects/:id/fees/:fee_id", ({ params, body }) => {
      const fee = fees.find((f) => f.id === num(params.fee_id));
      if (!fee) return problem(404, "Fee not found");
      const b = body as { name?: string; fee_date?: string; amount?: string };
      if (typeof b.name === "string") fee.name = b.name;
      if (typeof b.fee_date === "string") fee.fee_date = b.fee_date;
      if (b.amount !== undefined) fee.amount = num(b.amount, fee.amount);
      return ok({ message: "Fee saved", fee });
    }],
    ["DELETE", "/api/v1/projects/:id/fees/:fee_id", ({ params }) => {
      fees = fees.filter((f) => f.id !== num(params.fee_id));
      return ok({ message: "Fee deleted" });
    }],
    ["GET", "/api/v1/projects/:id/rate-overrides", ({ params }) => ok({ rate_overrides: projectRates.filter((r) => r.project_id === num(params.id)) })],
    ["POST", "/api/v1/projects/:id/rate-overrides", ({ params, body }) => {
      const b = body as { user_id?: number | string | null; hourly_rate?: string; effective_from?: string | null; effective_to?: string | null };
      const id = Math.max(0, ...projectRates.map((r) => r.id)) + 1;
      const person = people.find((p) => p.id === num(b.user_id, -1));
      const r: RateOverride = { id, project_id: num(params.id), user_id: b.user_id === null || b.user_id === undefined || b.user_id === "" ? null : num(b.user_id), username: person?.name ?? null, user_display_name: person?.name ?? null, hourly_rate: num(b.hourly_rate), effective_from: b.effective_from || null, effective_to: b.effective_to || null, created_at: at, updated_at: at };
      projectRates = [...projectRates, r];
      return ok({ rate_override: r }, 201);
    }],
    ["GET", "/api/v1/rate-overrides/:id", ({ params }) => {
      const rate = projectRates.find((r) => r.id === num(params.id));
      return rate ? ok({ rate_override: rate }) : problem(404, "Rate override not found");
    }],
    ["PUT", "/api/v1/rate-overrides/:id", ({ params, body }) => {
      const rate = projectRates.find((r) => r.id === num(params.id));
      if (!rate) return problem(404, "Rate override not found");
      const b = body as { user_id?: number | string | null; hourly_rate?: string; effective_from?: string | null; effective_to?: string | null };
      Object.assign(rate, {
        user_id: b.user_id === null || b.user_id === undefined || b.user_id === "" ? null : Number(b.user_id),
        hourly_rate: num(b.hourly_rate, rate.hourly_rate),
        effective_from: typeof b.effective_from === "string" && b.effective_from ? b.effective_from : null,
        effective_to: typeof b.effective_to === "string" && b.effective_to ? b.effective_to : null,
      });
      return ok({ rate_override: rate });
    }],
    ["PATCH", "/api/v1/rate-overrides/:id", ({ params, body }) => {
      const rate = projectRates.find((r) => r.id === num(params.id));
      if (!rate) return problem(404, "Rate override not found");
      const b = body as { user_id?: number | string | null; hourly_rate?: string; effective_from?: string | null; effective_to?: string | null };
      Object.assign(rate, {
        user_id: b.user_id === null || b.user_id === undefined || b.user_id === "" ? null : Number(b.user_id),
        hourly_rate: num(b.hourly_rate, rate.hourly_rate),
        effective_from: typeof b.effective_from === "string" && b.effective_from ? b.effective_from : null,
        effective_to: typeof b.effective_to === "string" && b.effective_to ? b.effective_to : null,
      });
      return ok({ rate_override: rate });
    }],
    ["DELETE", "/api/v1/rate-overrides/:id", ({ params }) => {
      projectRates = projectRates.filter((r) => r.id !== num(params.id));
      return ok({ message: "Rate override deleted successfully" });
    }],
    ["GET", "/api/v1/projects/:id/reprice-unbilled", () => ok({ checked: 3, changed: 2, no_rate: 0, skipped_billed: 1, old_amount: 100, new_amount: 190 })],
    ["POST", "/api/v1/projects/:id/reprice-unbilled", () => ok({ checked: 3, changed: 2, no_rate: 0, skipped_billed: 1, old_amount: 100, new_amount: 190 })],
  ];
}
