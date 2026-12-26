// For `npm run walk` against a running program: the rows behind the sample addresses
// /expenses/1, /expenses/1/edit, /expense-categories/1 and /expense-categories/1/edit.
export async function seed(post: (path: string, body: unknown) => Promise<{ status(): number }>) {
  const category = await post("/api/v1/expense-categories", {
    name: "Travel",
    code: "TRAVEL",
    description: "Flights, taxis and trains",
    monthly_budget: "500",
    budget_threshold_percent: 80,
    requires_receipt: true,
    requires_approval: true,
    is_active: true,
  });
  if (![201, 409].includes(category.status())) {
    throw new Error(`expenses: seeding the category failed with ${category.status()}`);
  }
  const reply = await post("/api/v1/expenses", {
    title: "Walk expense",
    category: "travel",
    amount: "12.50",
    tax_amount: "2.50",
    expense_date: new Date().toISOString().slice(0, 10),
    vendor: "Walk vendor",
    billable: true,
    reimbursable: true,
  });
  if (reply.status() !== 201) {
    throw new Error(`expenses: seeding failed with ${reply.status()}`);
  }
}
