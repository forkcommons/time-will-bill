// The shared office for `npm run walk` against the real program: people, clients, projects,
// tasks, prices, hours, expenses, bills, quotes, payments, credits and repeat bills, made in
// that order through the public API. A row that cannot be made is recorded and the walk goes on.

export const MEMBER = { username: "walk-member", password: "walk-member-pass-1", name: "Walk Member" };
export const APPROVER = { username: "walk-approver", password: "walk-approver-pass-1", name: "Walk Approver" };
export const PORTAL = { username: "walk-client", password: "walk-portal-pass-1" };

function reason(body) {
  if (!body || typeof body !== "object") return "";
  const error = typeof body.error === "string" ? body.error : "";
  const fields = body.fields && typeof body.fields === "object" ? Object.values(body.fields).join("; ") : "";
  return [error, fields].filter(Boolean).join(" ");
}

export async function makeOffice(call, base) {
  const failures = [];
  const ids = {};
  const samples = new Map();
  let office = null;
  const post = (path, body) => call("POST", path, body);
  const get = (path) => call("GET", path);

  function fail(message) {
    failures.push(`seed: ${office?.area ? `${office.area}: ` : ""}${message}`);
  }

  async function need(reply, what, allowed = [200, 201]) {
    const body = await reply.json().catch(() => null);
    if (allowed.includes(reply.status())) return body;
    const why = reason(body);
    fail(`${what}: reply ${reply.status()}${why ? ` (${why})` : ""}`);
    return null;
  }

  function pick(body, ...keys) {
    let cur = body;
    for (const key of keys) {
      if (!cur || typeof cur !== "object" || Array.isArray(cur)) return null;
      cur = cur[key];
    }
    return typeof cur === "number" ? cur : null;
  }

  const today = new Date();
  const day = (offset) => {
    const d = new Date(today);
    d.setUTCDate(d.getUTCDate() + offset);
    return d.toISOString().slice(0, 10);
  };

  /** Makes one row and gives its id, or null after recording the failure. */
  async function create(what, path, body, keys, allowed = [200, 201]) {
    const reply = await post(path, body);
    const data = await need(reply, what, allowed);
    if (!data || !keys.length) return data ? 0 : null;
    const id = pick(data, ...keys);
    if (id === null) fail(`${what}: the reply has no number at ${keys.join(".")} (it has: ${Object.keys(data).join(", ")})`);
    return id;
  }
  /** Makes a row only when its parent id is there; otherwise records that it was skipped. */
  async function child(what, dep, depName, path, make, keys, allowed) {
    if (!dep) {
      fail(`${what}: skipped (no ${depName})`);
      return null;
    }
    return create(what, typeof path === "function" ? path(dep) : path, make(dep), keys, allowed);
  }

  // All parts of the program on, also those that are off by default: every page gets walked.
  await need(await call("PUT", "/api/v1/admin/modules", { disabled_module_ids: [] }), "modules: switching all on");

  await need(await call("PUT", "/api/v1/settings/office", { app_base_url: base }), "settings: the web address of the program");

  // ---------------------------------------------------------------- 1. people
  const me = await need(await get("/api/v1/me"), "people: the signed-in administrator");
  ids.admin = pick(me, "user", "id");
  ids.approverRole = await create(
    "people: the approver role",
    "/api/v1/roles",
    {
      name: "Walk approver",
      description: "Approves time and expenses",
      permissions: ["view_all_time_entries", "approve_expenses", "view_all_invoices", "view_projects", "view_clients"],
    },
    ["role", "id"],
  );
  if (!ids.approverRole) fail("people: the approver: skipped (no approver role)");
  else {
    ids.approver = await create(
      "people: the approver",
      "/api/v1/users",
      { username: APPROVER.username, password: APPROVER.password, full_name: APPROVER.name, role: "Walk approver" },
      ["user", "id"],
    );
  }
  ids.member = await create(
    "people: the member",
    "/api/v1/users",
    { username: MEMBER.username, password: MEMBER.password, full_name: MEMBER.name, role: "user" },
    ["user", "id"],
  );

  // ---------------------------------------------------------------- 2. clients
  ids.client = await create(
    "clients: the portal client",
    "/api/v1/clients",
    {
      name: "Walk Client",
      email: "walk-client@example.test",
      billable: true,
      default_hourly_rate: "80",
      prepaid_reset_day: 1,
    },
    ["client", "id"],
  );
  if (ids.client) {
    await need(
      await call("PATCH", `/api/v1/clients/${ids.client}`, {
        portal_enabled: true,
        portal_issues_enabled: true,
        portal_username: PORTAL.username,
        portal_password: PORTAL.password,
      }),
      "clients: the portal sign-in",
      [200],
    );
  }
  ids.client2 = await create(
    "clients: the second client",
    "/api/v1/clients",
    { name: "Walk Client Two", email: "walk-client-two@example.test", billable: true, default_hourly_rate: "70" },
    ["client", "id"],
  );

  // ---------------------------------------------------------------- 3. projects
  ids.project = await child(
    "projects: the working project",
    ids.client,
    "client",
    "/api/v1/projects",
    (client) => ({
      name: "Walk Project",
      client_id: client,
      billing_type: "hourly",
      hourly_rate: "80",
      estimated_hours: "40",
      budget_amount: "1000",
      budget_threshold_percent: 80,
    }),
    ["project", "id"],
  );
  ids.project2 = await child(
    "projects: the retainer project",
    ids.client,
    "client",
    "/api/v1/projects",
    (client) => ({ name: "Walk Retainer", client_id: client, billing_type: "hourly", hourly_rate: "80" }),
    ["project", "id"],
  );

  ids.projectFixed = await child(
    "projects: the fixed fee project",
    ids.client,
    "client",
    "/api/v1/projects",
    (client) => ({ name: "Walk Fixed Fee", client_id: client, billing_type: "fixed_fee", budget_amount: "500" }),
    ["project", "id"],
  );

  // ---------------------------------------------------------------- 4. tasks
  ids.task = await child(
    "tasks: the working task",
    ids.project,
    "project",
    "/api/v1/tasks",
    (project) => ({
      name: "Walk task",
      project_id: project,
      status: "todo",
      priority: "medium",
      estimated_hours: "2",
      ...(ids.member ? { assignee_id: ids.member } : {}),
    }),
    ["task", "id"],
  );

  // ---------------------------------------------------------------- 5. prices
  ids.clientRate = await child(
    "prices: the client rate",
    ids.client,
    "client",
    (client) => `/api/v1/price-lists/clients/${client}`,
    () => ({ hourly_rate: "80", effective_from: day(-60) }),
    ["line", "id"],
  );
  ids.projectRate = await child(
    "prices: the project rate override",
    ids.project,
    "project",
    (project) => `/api/v1/projects/${project}/rate-overrides`,
    () => ({ user_id: ids.admin, hourly_rate: "80", effective_from: day(-60) }),
    ["rate_override", "id"],
  );
  ids.cost = await child(
    "prices: the project cost",
    ids.project,
    "project",
    (project) => `/api/v1/projects/${project}/costs`,
    () => ({ description: "Walk cost", category: "travel", amount: "25", cost_date: day(-5), billable: true }),
    ["cost", "id"],
  );
  ids.good = await child(
    "prices: the project good",
    ids.project,
    "project",
    (project) => `/api/v1/projects/${project}/goods`,
    () => ({ name: "Walk good", quantity: "1", unit_price: "10", billable: true }),
    ["good", "id"],
  );
  ids.fee = await child(
    "prices: the project fee",
    ids.projectFixed,
    "fixed fee project",
    (project) => `/api/v1/projects/${project}/fees`,
    () => ({ name: "Walk fee", fee_date: day(-5), amount: "50" }),
    ["fee", "id"],
  );
  if (ids.admin) {
    await need(
      await post(`/api/v1/users/${ids.admin}/cost-rates/apply`, { cost_rate: "40", start_date: day(-60) }),
      "prices: the person cost rate",
      [200, 201],
    );
  } else {
    fail("prices: the person cost rate: skipped (no admin)");
  }

  // ---------------------------------------------------------------- 6. hours
  ids.timeEntry = await child(
    "time: the billable hour entry",
    ids.project,
    "project",
    "/api/v1/time-entries",
    (project) => ({
      project_id: project,
      ...(ids.task ? { task_id: ids.task } : {}),
      start_time: `${day(-1)}T09:00:00Z`,
      end_time: `${day(-1)}T11:00:00Z`,
      notes: "Walk work",
      billable: true,
    }),
    ["time_entry", "id"],
  );
  ids.timeEntry2 = await child(
    "time: the hour entry for approval",
    ids.project,
    "project",
    "/api/v1/time-entries",
    (project) => ({
      project_id: project,
      start_time: `${day(-2)}T09:00:00Z`,
      end_time: `${day(-2)}T10:00:00Z`,
      notes: "Walk work for approval",
      billable: true,
    }),
    ["time_entry", "id"],
  );

  // ---------------------------------------------------------------- 7. expenses
  ids.expenseCategory = await create(
    "expenses: the travel category",
    "/api/v1/expense-categories",
    {
      name: "Travel",
      code: "TRAVEL",
      description: "Flights, taxis and trains",
      monthly_budget: "500",
      budget_threshold_percent: 80,
      requires_receipt: true,
      requires_approval: true,
      is_active: true,
    },
    ["expense_category", "id"],
  );
  ids.expense = await child(
    "expenses: the walk expense",
    ids.expenseCategory,
    "expense category",
    "/api/v1/expenses",
    () => ({
      title: "Walk expense",
      category: "travel",
      amount: "12.50",
      tax_amount: "2.50",
      expense_date: day(-2),
      vendor: "Walk vendor",
      billable: true,
      reimbursable: true,
      ...(ids.project ? { project_id: ids.project } : {}),
      ...(ids.client ? { client_id: ids.client } : {}),
    }),
    ["expense", "id"],
  );

  // ---------------------------------------------------------------- 8. bills
  async function bill(what, extra) {
    return child(what, ids.client, "client", "/api/v1/invoices", (client) => ({
      client_id: client,
      ...(ids.project ? { project_id: ids.project } : {}),
      tax_rate: "0",
      lines: [{ description: "Walk line", quantity: "2", unit_price: "50" }],
      ...extra,
    }), ["invoice", "id"]);
  }
  async function setStatus(what, id, new_status, extra = {}) {
    if (!id) {
      fail(`${what}: skipped (no bill)`);
      return false;
    }
    const reply = await post(`/api/v1/invoices/${id}/status`, { new_status, ...extra });
    return (await need(reply, what)) !== null;
  }
  ids.bill = await bill("bills: the draft bill", { issue_date: day(0), due_date: day(30) });
  ids.billSent = await bill("bills: the sent bill", { issue_date: day(-5), due_date: day(30) });
  if (ids.billSent) await setStatus("bills: sending the bill", ids.billSent, "sent");
  ids.billForPayment = await bill("bills: the bill for payment", { issue_date: day(-10), due_date: day(20) });
  if (ids.billForPayment) await setStatus("bills: sending the bill for payment", ids.billForPayment, "sent");
  ids.billOverdue = await bill("bills: the overdue bill", { issue_date: day(-40), due_date: day(-10) });
  if (ids.billOverdue) {
    await setStatus("bills: sending the overdue bill", ids.billOverdue, "sent");
    await setStatus("bills: marking the bill overdue", ids.billOverdue, "overdue");
  }
  ids.billCancelled = await bill("bills: the cancelled bill", { issue_date: day(0), due_date: day(30) });
  if (ids.billCancelled) await setStatus("bills: cancelling the bill", ids.billCancelled, "cancelled");

  // ---------------------------------------------------------------- 9. quotes
  async function quote(what, extra) {
    return child(what, ids.client, "client", "/api/v1/quotes", (client) => ({
      client_id: client,
      title: what.split(": ").pop(),
      description: "Made by the walk.",
      items: [{ description: "Consulting", quantity: 2, unit_price: 100 }],
      ...extra,
    }), ["quote", "id"]);
  }
  ids.quote = await quote("quotes: the draft quote", {});
  ids.quoteSent = await quote("quotes: the sent quote", { visible_to_client: true });
  if (ids.quoteSent) {
    await need(await post(`/api/v1/quotes/${ids.quoteSent}/send`, {}), "quotes: sending the quote", [200]);
  }

  // ---------------------------------------------------------------- 10. payments
  ids.payment = await child(
    "payments: the payment on the bill",
    ids.billForPayment,
    "bill",
    "/api/v1/payments",
    (invoice_id) => ({
      invoice_id,
      amount: "60",
      payment_date: day(0),
      method: "bank_transfer",
      status: "completed",
    }),
    ["payment", "id"],
  );

  // ---------------------------------------------------------------- 11. credits
  ids.creditNote = await child(
    "credits: the credit note",
    ids.billForPayment,
    "bill",
    "/api/v1/credit-notes",
    (invoice_id) => ({
      invoice_id,
      kind: "amount",
      amount: "10",
      reason: "Made by the walk",
      auto_issue: true,
    }),
    ["credit_note", "id"],
  );

  // ---------------------------------------------------------------- 12. repeat bills
  ids.recurringInvoice = await child(
    "repeatbills: the retainer template",
    ids.project,
    "project",
    "/api/v1/recurring-invoices",
    (project) => ({
      name: "Walk retainer",
      project_id: project,
      client_id: ids.client,
      client_name: "Walk Client",
      frequency: "monthly",
      next_run_date: day(15),
    }),
    ["recurring_invoice", "id"],
  );

  // Read the bills back: each one must be in the state it was made for.
  for (const [key, want] of [["bill", "draft"], ["billSent", "sent"], ["billForPayment", null], ["billOverdue", "overdue"], ["billCancelled", "cancelled"]]) {
    if (!ids[key] || !want) continue;
    const data = await need(await get(`/api/v1/invoices/${ids[key]}`), `bills: reading ${key} back`);
    const got = data?.invoice?.status ?? data?.status;
    if (data && got !== want) fail(`bills: ${key} should be ${want}, it is ${got}`);
  }

  office = {
    ids,
    failures,
    area: "",
    /** Sample address of a route (as in index.ts) to the address of a real row. */
    samples,
    fail,
    need,
    pick,
    post,
    get,
    put: (path, body) => call("PUT", path, body),
    patch: (path, body) => call("PATCH", path, body),
    del: (path) => call("DELETE", path),
    make: (what, path, body, ...keys) => create(what, path, body, keys),
    sample(sample, ...parts) {
      if (parts.some((p) => p === null || p === undefined)) return;
      let i = 0;
      samples.set(sample, sample.replace(/(?<=\/)(\d+|demo-token)(?=\/|$)/g, (m) => String(parts[i++] ?? m)));
    },
  };
  return office;
}
