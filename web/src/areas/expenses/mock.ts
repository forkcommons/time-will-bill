// The pretend program for this area: used by `npm run dev`, the walk and tests.
import { ok, paged, problem, type MockRoute } from "../../../mock/handle.ts";
import type {
  Choices,
  Dashboard,
  Expense,
  ExpenseCategory,
  ExpenseStatus,
  Utilization,
} from "./types/index.ts";

const iso = (offset: number) => new Date(Date.now() + offset * 86400000).toISOString().slice(0, 10);
const now = () => new Date().toISOString().slice(0, 19) + "Z";

export function mock(): MockRoute[] {
  const today = iso(0);
  const monthStart = `${today.slice(0, 8)}01`;
  const util = (spent: number, budget: number, threshold: number): Utilization => ({
    spent,
    budget_amount: budget,
    utilization_percent: Math.round((spent / budget) * 10000) / 100,
    remaining_amount: Math.round((budget - spent) * 100) / 100,
    over_threshold: spent * 100 >= budget * threshold,
  });
  let categories: ExpenseCategory[] = [
    {
      id: 1,
      name: "Travel",
      description: "Flights, taxis and trains",
      code: "TRV",
      color: "#3b82f6",
      icon: "fa-plane",
      unit: null,
      unit_price: null,
      monthly_budget: 500,
      quarterly_budget: 1500,
      yearly_budget: 6000,
      budget_threshold_percent: 80,
      requires_receipt: true,
      requires_approval: true,
      default_tax_rate: 19,
      is_active: true,
      created_at: now(),
      updated_at: now(),
      monthly_utilization: util(162.5, 500, 80),
      quarterly_utilization: util(162.5, 1500, 80),
      yearly_utilization: util(162.5, 6000, 80),
    },
    {
      id: 2,
      name: "Meals",
      description: "Lunches and dinners with clients",
      code: "MEALS",
      color: "#22c55e",
      icon: "fa-utensils",
      unit: "lunch",
      unit_price: 15,
      monthly_budget: 250,
      quarterly_budget: null,
      yearly_budget: null,
      budget_threshold_percent: 80,
      requires_receipt: true,
      requires_approval: false,
      default_tax_rate: 9,
      is_active: true,
      created_at: now(),
      updated_at: now(),
      monthly_utilization: util(21.8, 250, 80),
      quarterly_utilization: null,
      yearly_utilization: null,
    },
    {
      id: 3,
      name: "Old category",
      description: null,
      code: null,
      color: null,
      icon: null,
      monthly_budget: null,
      quarterly_budget: null,
      yearly_budget: null,
      unit: null,
      unit_price: null,
      budget_threshold_percent: 80,
      requires_receipt: false,
      requires_approval: false,
      default_tax_rate: null,
      is_active: false,
      created_at: now(),
      updated_at: now(),
      monthly_utilization: null,
      quarterly_utilization: null,
      yearly_utilization: null,
    },
  ];
  const make = (
    id: number,
    over: Partial<Expense> & { title: string; category: string; amount: number },
  ): Expense => ({
    id,
    user_id: 1,
    project_id: 1,
    client_id: 1,
    description: null,
    currency_code: "EUR",
    tax_amount: 0,
    tax_rate: 0,
    quantity: null,
    unit: null,
    unit_price: null,
    total_amount: over.amount + (over.tax_amount ?? 0),
    payment_method: null,
    payment_date: null,
    status: "pending" as ExpenseStatus,
    approved_by: null,
    approved_at: null,
    rejection_reason: null,
    billable: false,
    reimbursable: true,
    invoiced: false,
    invoice_id: null,
    reimbursed: false,
    reimbursed_at: null,
    expense_date: today,
    receipt_path: null,
    receipt_number: null,
    vendor: null,
    notes: null,
    tags: [],
    created_at: now(),
    updated_at: now(),
    user: "sam",
    project: "Harbour lease",
    client: "Example Client",
    approver: null,
    ...over,
  });
  let expenses: Expense[] = [
    make(1, {
      title: "Taxi to the airport",
      category: "travel",
      amount: 42.5,
      tax_amount: 8.5,
      description: "Ride to the terminal",
      vendor: "City Taxi",
      payment_method: "credit_card",
      payment_date: today,
      billable: true,
      receipt_path: "receipts/example.png",
      receipt_number: "R-1001",
      notes: "Early morning flight",
      tags: ["client", "urgent"],
    }),
    make(2, {
      title: "Lunch with the client",
      category: "meals",
      amount: 18.2,
      tax_amount: 3.6,
      status: "approved",
      approved_by: 1,
      approved_at: now(),
      approver: "sam",
      vendor: "Cafe Central",
      billable: true,
    }),
    make(3, {
      title: "Train ticket",
      category: "travel",
      amount: 120,
      tax_amount: 0,
      status: "reimbursed",
      approved_by: 1,
      approved_at: now(),
      approver: "sam",
      reimbursed: true,
      reimbursed_at: now(),
    }),
    make(4, {
      title: "Team lunch",
      category: "meals",
      amount: 60,
      tax_amount: 5.4,
      user_id: 2,
      user: "bob",
      description: "End of project lunch",
    }),
  ];
  const choices = (): Choices => ({
    categories: ["travel", "meals", "accommodation", "supplies", "software", "equipment", "services", "marketing", "training", "other"],
    payment_methods: ["cash", "credit_card", "debit_card", "bank_transfer", "company_card", "paypal", "other"],
    statuses: [
      { value: "pending", label: "Pending" },
      { value: "approved", label: "Approved" },
      { value: "rejected", label: "Rejected" },
      { value: "reimbursed", label: "Reimbursed" },
    ],
    projects: [{ id: 1, name: "Harbour lease", client_id: 1 }],
    clients: [{ id: 1, name: "Example Client" }],
    users: [
      { id: 1, username: "sam", name: "Sam Example" },
      { id: 2, username: "bob", name: "Bob Example" },
    ],
  });
  const find = (id: string | undefined) => expenses.find((e) => e.id === Number(id));
  const missing = () => problem(404, "Expense not found");
  const filtered = (query: URLSearchParams) => {
    const q = (query.get("q") ?? query.get("search") ?? "").toLowerCase();
    return expenses.filter((e) => {
      if (query.get("status") && e.status !== query.get("status")) return false;
      if (query.get("category") && e.category !== query.get("category")) return false;
      if (query.get("project_id") && String(e.project_id) !== query.get("project_id")) return false;
      if (query.get("client_id") && String(e.client_id) !== query.get("client_id")) return false;
      if (query.get("user_id") && String(e.user_id) !== query.get("user_id")) return false;
      if (query.get("billable") && String(e.billable) !== query.get("billable")) return false;
      if (query.get("reimbursable") && String(e.reimbursable) !== query.get("reimbursable")) return false;
      if (query.get("start_date") && e.expense_date < query.get("start_date")!) return false;
      if (query.get("end_date") && e.expense_date > query.get("end_date")!) return false;
      if (q && !`${e.title} ${e.description ?? ""} ${e.vendor ?? ""} ${e.notes ?? ""}`.toLowerCase().includes(q)) return false;
      return true;
    });
  };
  const listReply = (all: Expense[], query: URLSearchParams) => {
    const page = paged(all, query);
    const total_amount = Math.round(page.items.reduce((sum, e) => sum + e.total_amount, 0) * 100) / 100;
    return ok({
      ...page,
      expenses: page.items,
      total_amount,
      pagination: {
        page: page.page,
        per_page: page.per_page,
        total: page.total,
        pages: Math.max(1, Math.ceil(page.total / page.per_page)),
        has_next: page.page * page.per_page < page.total,
        has_prev: page.page > 1,
      },
    });
  };
  const update = (id: string | undefined, body: unknown) => {
    const expense = find(id);
    if (!expense) return missing();
    Object.assign(expense, body as Partial<Expense>, { updated_at: now() });
    if (typeof (body as { amount?: unknown }).amount === "string") expense.amount = Number((body as { amount: string }).amount);
    if (typeof (body as { tax_amount?: unknown }).tax_amount === "string") expense.tax_amount = Number((body as { tax_amount: string }).tax_amount);
    expense.total_amount = Math.round((expense.amount + expense.tax_amount) * 100) / 100;
    return ok({ message: "Expense updated successfully", expense });
  };
  const categoryOf = (id: string | undefined) => categories.find((c) => c.id === Number(id));
  const routes: MockRoute[] = [
    // Expenses.
    ["GET", "/api/v1/expenses", ({ query }) => listReply(filtered(query), query)],
    ["POST", "/api/v1/expenses", ({ body }) => {
      const input = (body ?? {}) as Record<string, unknown>;
      const amount = Number(input.amount ?? 0);
      const tax = Number(input.tax_amount ?? 0);
      const created = make(Math.max(0, ...expenses.map((e) => e.id)) + 1, {
        title: String(input.title ?? "Expense"),
        category: String(input.category ?? "travel"),
        amount,
        tax_amount: tax,
        description: input.description ? String(input.description) : null,
        vendor: input.vendor ? String(input.vendor) : null,
        notes: input.notes ? String(input.notes) : null,
        expense_date: String(input.expense_date ?? today),
        currency_code: String(input.currency_code ?? "EUR"),
        billable: Boolean(input.billable),
        reimbursable: input.reimbursable === undefined ? true : Boolean(input.reimbursable),
        project_id: input.project_id ? Number(input.project_id) : null,
        client_id: input.client_id ? Number(input.client_id) : null,
        tags: Array.isArray(input.tags) ? (input.tags as string[]) : [],
      });
      expenses = [created, ...expenses];
      return ok({ message: "Expense created successfully", expense: created }, 201);
    }],
    ["GET", "/api/v1/expenses/choices", () => ok(choices())],
    ["GET", "/api/v1/expenses/approvals", ({ query }) => listReply(filtered(query).filter((e) => e.status === "pending"), query)],
    ["GET", "/api/v1/expenses/pending-count", () => ok({ pending_expense_approvals: expenses.filter((e) => e.status === "pending").length })],
    ["GET", "/api/v1/expenses/ocr-status", () => ok({ available: true })],
    ["GET", "/api/v1/expenses/dashboard", ({ query }) => {
      const start = query.get("start_date") ?? monthStart;
      const end = query.get("end_date") ?? today;
      const inRange = expenses.filter((e) => e.expense_date >= start && e.expense_date <= end);
      const count = (status: ExpenseStatus) => inRange.filter((e) => e.status === status).length;
      const byCategory = new Map<string, { category: string; total_amount: number; count: number }>();
      for (const e of inRange) {
        const row = byCategory.get(e.category) ?? { category: e.category, total_amount: 0, count: 0 };
        row.total_amount = Math.round((row.total_amount + e.total_amount) * 100) / 100;
        row.count += 1;
        byCategory.set(e.category, row);
      }
      const dashboard: Dashboard = {
        total_expenses: inRange.length,
        total_amount: Math.round(inRange.reduce((s, e) => s + e.total_amount, 0) * 100) / 100,
        pending_count: count("pending"),
        approved_count: count("approved"),
        rejected_count: count("rejected"),
        reimbursed_count: count("reimbursed"),
        pending_reimbursement: inRange.filter((e) => e.status === "approved" && e.reimbursable && !e.reimbursed).length,
        category_stats: [...byCategory.values()].sort((a, b) => a.category.localeCompare(b.category)),
        recent_expenses: [...inRange].sort((a, b) => b.expense_date.localeCompare(a.expense_date)).slice(0, 10),
        start_date: start,
        end_date: end,
      };
      return ok(dashboard);
    }],
    ["POST", "/api/v1/expenses/scan-receipt", () => ok({
      success: true,
      receipt_data: {
        vendor: "Example Store",
        date: today,
        total: 12.5,
        tax: 2,
        subtotal: 10,
        items: [],
        currency: "EUR",
        raw_text: "Example Store\nTOTAL 12.50",
      },
      suggestions: {
        vendor: "Example Store",
        title: "Receipt from Example Store",
        amount: 12.5,
        tax_amount: 2,
        expense_date: today,
        currency_code: "EUR",
      },
    })],
    ["POST", "/api/v1/expenses/bulk-approve", ({ body }) => {
      const ids = ((body as { expense_ids?: (string | number)[] } | null)?.expense_ids ?? []).map(Number);
      let approved = 0;
      for (const e of expenses) {
        if (ids.includes(e.id) && e.status === "pending") {
          e.status = "approved";
          e.approved_by = 1;
          e.approver = "sam";
          approved += 1;
        }
      }
      return ok({ approved, message: `${approved} expense(s) approved` });
    }],
    ["POST", "/api/v1/expenses/bulk-delete", ({ body }) => {
      const ids = ((body as { expense_ids?: (string | number)[] } | null)?.expense_ids ?? []).map(Number);
      const before = expenses.length;
      expenses = expenses.filter((e) => !ids.includes(e.id));
      return ok({ deleted_count: before - expenses.length, skipped_count: 0, errors: [], message: "Done" });
    }],
    ["POST", "/api/v1/expenses/bulk-status", ({ body }) => {
      const input = (body ?? {}) as { expense_ids?: (string | number)[]; status?: ExpenseStatus };
      const ids = (input.expense_ids ?? []).map(Number);
      let updated_count = 0;
      for (const e of expenses) {
        if (ids.includes(e.id) && input.status) {
          e.status = input.status;
          updated_count += 1;
        }
      }
      return ok({ updated_count, skipped_count: 0, errors: [], message: `Successfully updated ${updated_count} expense(s)` });
    }],
    ["GET", "/api/v1/expenses/:id", ({ params }) => {
      const expense = find(params.id);
      return expense ? ok({ expense }) : missing();
    }],
    ["GET", "/api/v1/expenses/:id/receipt", () => ok({})],
    ["PATCH", "/api/v1/expenses/:id", ({ params, body }) => update(params.id, body)],
    ["PUT", "/api/v1/expenses/:id", ({ params, body }) => update(params.id, body)],
    ["DELETE", "/api/v1/expenses/:id", ({ params }) => {
      const expense = find(params.id);
      if (!expense) return missing();
      expense.status = "rejected";
      return ok({ message: "Expense rejected successfully" });
    }],
    ["POST", "/api/v1/expenses/:id/delete", ({ params }) => {
      if (!find(params.id)) return missing();
      expenses = expenses.filter((e) => e.id !== Number(params.id));
      return ok({ message: "Expense deleted successfully" });
    }],
    ["POST", "/api/v1/expenses/:id/approve", ({ params, body }) => {
      const expense = find(params.id);
      if (!expense) return missing();
      if (expense.status !== "pending") return problem(400, "Only pending expenses can be approved");
      const notes = (body as { approval_notes?: string; notes?: string } | null)?.approval_notes ?? (body as { notes?: string } | null)?.notes;
      if (notes) expense.notes = `${expense.notes ?? ""}\n\nApproval notes: ${notes.trim()}`;
      expense.status = "approved";
      expense.approved_by = 1;
      expense.approver = "sam";
      expense.approved_at = now();
      return ok({ message: "Expense approved successfully", expense });
    }],
    ["POST", "/api/v1/expenses/:id/reject", ({ params, body }) => {
      const expense = find(params.id);
      if (!expense) return missing();
      if (expense.status !== "pending") return problem(400, "Only pending expenses can be rejected");
      const reason = String((body as { rejection_reason?: string; reason?: string } | null)?.rejection_reason ?? "");
      if (!reason.trim()) return problem(400, "reason is required", { fields: { reason: "reason is required" } });
      expense.status = "rejected";
      expense.rejection_reason = reason.trim();
      expense.approved_by = 1;
      expense.approver = "sam";
      expense.approved_at = now();
      return ok({ message: "Expense rejected successfully", expense });
    }],
    ["POST", "/api/v1/expenses/:id/reimburse", ({ params }) => {
      const expense = find(params.id);
      if (!expense) return missing();
      if (expense.status !== "approved") return problem(400, "Only approved expenses can be marked as reimbursed");
      if (!expense.reimbursable) return problem(400, "This expense is not marked as reimbursable");
      expense.status = "reimbursed";
      expense.reimbursed = true;
      expense.reimbursed_at = now();
      return ok({ message: "Expense marked as reimbursed", expense });
    }],
    // Categories.
    ["GET", "/api/v1/expense-categories", ({ query }) => {
      const all = ["1", "true", "yes"].includes((query.get("include_inactive") ?? "").toLowerCase());
      const rows = all ? categories : categories.filter((c) => c.is_active);
      return ok({ expense_categories: rows, count: rows.length });
    }],
    ["POST", "/api/v1/expense-categories", ({ body }) => {
      const input = (body ?? {}) as Partial<ExpenseCategory> & Record<string, unknown>;
      if (categories.some((c) => c.name.toLowerCase() === String(input.name ?? "").trim().toLowerCase())) {
        return problem(409, "There is already an expense category with this name.", { fields: { name: "This name is already used." } });
      }
      const num = (v: unknown) => (v === null || v === undefined || v === "" ? null : Number(v));
      const category: ExpenseCategory = {
        id: Math.max(0, ...categories.map((c) => c.id)) + 1,
        name: String(input.name ?? "").trim(),
        description: input.description ? String(input.description) : null,
        code: input.code ? String(input.code) : null,
        color: input.color ? String(input.color) : null,
        icon: input.icon ? String(input.icon) : null,
        monthly_budget: num(input.monthly_budget),
        quarterly_budget: num(input.quarterly_budget),
        yearly_budget: num(input.yearly_budget),
        unit: input.unit ? String(input.unit) : null,
        unit_price: num(input.unit_price),
        budget_threshold_percent: Number(input.budget_threshold_percent ?? 80),
        requires_receipt: input.requires_receipt === undefined ? true : Boolean(input.requires_receipt),
        requires_approval: input.requires_approval === undefined ? true : Boolean(input.requires_approval),
        default_tax_rate: num(input.default_tax_rate),
        is_active: input.is_active === undefined ? true : Boolean(input.is_active),
        created_at: now(),
        updated_at: now(),
        monthly_utilization: null,
        quarterly_utilization: null,
        yearly_utilization: null,
      };
      categories = [...categories, category];
      return ok({ message: "Expense category created successfully", expense_category: category }, 201);
    }],
    ["GET", "/api/v1/expense-categories/:id", ({ params }) => {
      const category = categoryOf(params.id);
      return category ? ok(category) : problem(404, "Expense category not found");
    }],
    ["PATCH", "/api/v1/expense-categories/:id", ({ params, body }) => {
      const category = categoryOf(params.id);
      if (!category) return problem(404, "Expense category not found");
      Object.assign(category, body as Partial<ExpenseCategory>, { updated_at: now() });
      return ok({ message: "Expense category updated successfully", expense_category: category });
    }],
    ["PUT", "/api/v1/expense-categories/:id", ({ params, body }) => {
      const category = categoryOf(params.id);
      if (!category) return problem(404, "Expense category not found");
      Object.assign(category, body as Partial<ExpenseCategory>, { updated_at: now() });
      return ok({ message: "Expense category updated successfully", expense_category: category });
    }],
    ["POST", "/api/v1/expense-categories/:id/delete", ({ params }) => {
      const category = categoryOf(params.id);
      if (!category) return problem(404, "Expense category not found");
      category.is_active = false;
      category.updated_at = now();
      return ok({ message: "Expense category deactivated successfully", expense_category: category });
    }],
    // Settings.
    ["GET", "/api/v1/settings/expenses", () => ok({ ui_show_expenses: true })],
    ["PUT", "/api/v1/settings/expenses", ({ body }) => ok(body)],
  ];
  return routes;
}
