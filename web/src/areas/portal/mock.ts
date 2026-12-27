// The pretend program for the client portal: used by `npm run dev`, the walk and tests.
import { ok, paged, problem, type MockRoute } from "../../../mock/handle.ts";
import type {
  ApprovalView,
  ClientInfo,
  CommentView,
  Customization,
  Dashboard,
  DashboardPrefs,
  DocumentView,
  FeedItem,
  MessageView,
  PortalInvoice,
  PortalInvoiceDetail,
  PortalIssue,
  PortalProfile,
  PortalProject,
  PortalTimeEntry,
  ReportData,
  SurveyView,
} from "./types/index.ts";

const now = "2026-03-04T10:00:00Z";
const client: ClientInfo = {
  id: 1,
  name: "Harbour Works",
  description: "Port and warehouse clients",
  contact_person: "Pat Client",
  email: "pat@harbour.test",
  phone: null,
  address: "12 Quay Road",
  portal_issues_enabled: true,
};

function customization(): Customization {
  return {
    id: 1,
    client_id: 1,
    logo_url: null,
    logo_upload_path: null,
    favicon_url: null,
    primary_color: "#1B4D89",
    secondary_color: null,
    accent_color: null,
    font_family: null,
    heading_font: null,
    custom_css: null,
    custom_header_html: null,
    custom_footer_html: null,
    portal_title: "Harbour portal",
    portal_description: null,
    welcome_message: "Welcome to your portal.",
    show_projects: true,
    show_invoices: true,
    show_time_entries: true,
    show_quotes: true,
    custom_navigation_items: null,
    created_at: now,
    updated_at: now,
  };
}

const projects: PortalProject[] = [
  { id: 1, name: "Harbour lease", status: "active", description: "Review of the new lease terms.", total_hours: 2.5, entry_count: 2 },
  { id: 2, name: "Pier works", status: "active", description: null, total_hours: 1.5, entry_count: 1 },
];

const entries: PortalTimeEntry[] = [
  { id: 1, project_id: 1, project_name: "Harbour lease", user_name: "Sam Example", work_date: "2026-03-02", start_time: "2026-03-02T09:00:00Z", end_time: "2026-03-02T10:30:00Z", duration_seconds: 5400, duration_hours: 1.5, billable: true, notes: "Annexes review", task_name: "Review" },
  { id: 2, project_id: 1, project_name: "Harbour lease", user_name: "Sam Example", work_date: "2026-03-03", start_time: "2026-03-03T09:00:00Z", end_time: "2026-03-03T10:00:00Z", duration_seconds: 3600, duration_hours: 1, billable: false, notes: "Call with the client", task_name: null },
  { id: 3, project_id: 2, project_name: "Pier works", user_name: "Sam Example", work_date: "2026-03-03", start_time: "2026-03-03T13:00:00Z", end_time: "2026-03-03T14:30:00Z", duration_seconds: 5400, duration_hours: 1.5, billable: true, notes: "Drawings", task_name: null },
];

const invoices: PortalInvoice[] = [
  { id: 1, invoice_number: "INV-2026-001", display_number: "INV-2026-001", status: "sent", payment_status: "unpaid", is_overdue: false, days_overdue: 0, issue_date: "2026-03-01", due_date: "2026-03-31", total_amount: 100, amount_paid: 0, outstanding_amount: 100, overpaid_amount: 0, currency_code: "EUR", client_name: "Harbour Works" },
  { id: 2, invoice_number: "INV-2026-002", display_number: "INV-2026-002", status: "paid", payment_status: "fully_paid", is_overdue: false, days_overdue: 0, issue_date: "2026-02-01", due_date: "2026-02-28", total_amount: 250, amount_paid: 250, outstanding_amount: 0, overpaid_amount: 0, currency_code: "EUR", client_name: "Harbour Works" },
  { id: 3, invoice_number: "INV-2026-003", display_number: "INV-2026-003", status: "paid", payment_status: "overpaid", is_overdue: false, days_overdue: 0, issue_date: "2026-01-15", due_date: "2026-02-14", total_amount: 150, amount_paid: 200, outstanding_amount: 0, overpaid_amount: 50, currency_code: "EUR", client_name: "Harbour Works" },
];

function invoiceDetail(id: number): PortalInvoiceDetail | null {
  const found = invoices.find((i) => i.id === id);
  if (!found) return null;
  return {
    id: found.id,
    invoice_number: found.invoice_number,
    display_number: found.display_number,
    status: found.status,
    payment_status: found.payment_status,
    is_overdue: found.is_overdue,
    days_overdue: found.days_overdue,
    client_name: client.name,
    client_email: client.email,
    client_address: client.address,
    issue_date: found.issue_date,
    due_date: found.due_date,
    payment_date: found.payment_status === "fully_paid" ? "2026-02-20" : null,
    payment_method: null,
    subtotal: 100,
    total_amount: found.total_amount,
    amount_paid: found.amount_paid,
    outstanding_amount: found.outstanding_amount,
    overpaid_amount: found.overpaid_amount,
    late_fee_amount: 0,
    discount_amount: 0,
    tax_rate: 0,
    tax2_rate: null,
    tax2_compound: false,
    tax_amount: 0,
    tax2_amount: 0,
    tax_lines: [{ kind: "first", rate: 0, rate_text: "0", compound: false, taxable: 100, amount: 0 }],
    currency_code: "EUR",
    notes: "Thank you for your business.",
    terms: "Pay within 30 days.",
    items: [{ id: 1, description: "Lease review", quantity: 1, unit_price: 100, total_amount: 100, tax2_applies: true }],
  };
}

function approval(id: number, status: string): ApprovalView {
  return {
    id,
    time_entry_id: id,
    project_id: 1,
    project_name: "Harbour lease",
    client_id: 1,
    status,
    requested_by: 1,
    requester_name: "Sam Example",
    approved_by: null,
    requested_at: "2026-03-03T10:00:00Z",
    approved_at: null,
    rejected_at: null,
    request_comment: "Please check these hours.",
    approval_comment: null,
    rejection_reason: null,
    entry: {
      id,
      project_id: 1,
      project_name: "Harbour lease",
      task_id: null,
      task_name: "Review",
      work_date: "2026-03-02",
      start_time: "2026-03-02T09:00:00Z",
      end_time: "2026-03-02T10:30:00Z",
      duration_seconds: 5400,
      duration_hours: 1.5,
      billable: true,
      notes: "Annexes review",
      tags: null,
    },
  };
}

const notifications: Array<{ id: number; client_id: number; type: string; title: string; message: string; link_url: string | null; link_text: string | null; is_read: boolean; read_at: string | null; metadata: unknown; created_at: string }> = [
  { id: 1, client_id: 1, type: "invoice_created", title: "New Invoice: INV-2026-001", message: "A new invoice has been created for 100.00 EUR.", link_url: "/client-portal/invoices/1", link_text: "View Invoice", is_read: false, read_at: null, metadata: { invoice_id: 1 }, created_at: now },
  { id: 2, client_id: 1, type: "quote_available", title: "New Quote: QUO-001", message: "A new quote has been created for 500.00 EUR.", link_url: "/client-portal/quotes/2", link_text: "View Quote", is_read: false, read_at: null, metadata: { quote_id: 2 }, created_at: "2026-03-02T10:00:00Z" },
];

const messages: MessageView[] = [
  { id: 1, client_id: 1, sender_type: "team", sender_id: 1, sender_name: "Sam Example", body: "Hello, the draft is ready for you.", attachments: [], read_at: now, created_at: "2026-03-02T09:00:00Z" },
  { id: 2, client_id: 1, sender_type: "client", sender_id: 1, sender_name: "Harbour Works", body: "Thanks, I will review it today.", attachments: [], read_at: null, created_at: "2026-03-02T11:00:00Z" },
];

const documents: DocumentView[] = [
  { id: 1, type: "client", project_id: null, project_name: null, filename: "terms.pdf", original_filename: "terms.pdf", file_size: 20480, mime_type: "application/pdf", uploaded_at: "2026-03-01T10:00:00Z" },
  { id: 2, type: "project", project_id: 1, project_name: "Harbour lease", filename: "plan.pdf", original_filename: "plan.pdf", file_size: 51200, mime_type: "application/pdf", uploaded_at: "2026-03-02T10:00:00Z" },
];

let issues: PortalIssue[] = [
  { id: 1, client_id: 1, project_id: 1, project_name: "Harbour lease", task_id: null, task_name: null, title: "Missing page in the draft", description: "Page 4 is blank.", status: "open", status_display: "Open", priority: "high", priority_display: "High", submitted_by_client: true, client_submitter_name: "Pat Client", client_submitter_email: "pat@harbour.test", created_at: "2026-03-03T08:00:00Z", updated_at: "2026-03-03T08:00:00Z", resolved_at: null },
];

const comments: Record<number, CommentView[]> = {
  1: [
    { id: 1, content: "Could you check clause 4?", created_at: "2026-03-02T12:00:00Z", is_client_comment: true, author_name: "Pat Client" },
    { id: 2, content: "We have updated the section.", created_at: "2026-03-03T09:00:00Z", is_client_comment: false, author_name: "Sam Example" },
  ],
};

const feed: FeedItem[] = [
  { feed_type: "activity", created_at: "2026-03-03T09:00:00Z", description: "Updated the lease plan", action: "updated", project_name: "Harbour lease", project_id: 1, link_url: "/client-portal/projects", user_display_name: "Sam Example", entity_type: "project", entity_id: 1 },
  { feed_type: "comment", created_at: "2026-03-02T12:00:00Z", description: "Could you check clause 4?", action: "commented", project_name: "Harbour lease", project_id: 1, link_url: "/client-portal/projects/1/comments", user_display_name: "Pat Client", entity_type: "comment", entity_id: 1 },
];

function report(days: number): ReportData {
  return {
    total_hours: 4,
    project_hours: [
      { project: { id: 1, name: "Harbour lease", status: "active" }, hours: 2.5, billable_hours: 1.5, estimated_hours: 10, budget_amount: null },
      { project: { id: 2, name: "Pier works", status: "active" }, hours: 1.5, billable_hours: 1.5, estimated_hours: null, budget_amount: null },
    ],
    invoice_summary: { total: 500, paid_amount: 450, unpaid: 100, overdue: 0, overpaid_amount: 50, currency: "EUR" },
    task_summary: { by_status: { todo: 1, done: 1 }, total: 2, by_project: [{ project_id: 1, by_status: { todo: 1, done: 1 } }] },
    time_by_date: [
      { date: "2026-03-03", hours: 2.5 },
      { date: "2026-03-02", hours: 1.5 },
    ],
    recent_entries: entries.map((e) => ({ id: e.id, start_time: e.start_time, project_name: e.project_name, duration_seconds: e.duration_seconds, duration_hours: e.duration_hours, user_name: e.user_name })),
    date_range_days: days,
    currency: "EUR",
  };
}

function survey(token: string): SurveyView {
  return {
    id: 1,
    client_id: 1,
    project_id: null,
    invoice_id: 2,
    trigger: "invoice_paid",
    token,
    nps_score: null,
    comment: null,
    sent_at: "2026-02-21T10:00:00Z",
    responded_at: null,
    expires_at: "2026-03-23T10:00:00Z",
    is_completed: false,
    is_expired: false,
  };
}

export function mock(): MockRoute[] {
  let prefs: DashboardPrefs = {
    widget_ids: ["stats", "pending_actions", "projects", "invoices", "time_entries"],
    widget_order: ["stats", "pending_actions", "projects", "invoices", "time_entries"],
  };
  let custom = customization();
  let surveyState = survey("demo-token");
  let nextMessageId = 3;
  let nextIssueId = 2;
  let nextCommentId = 3;

  const profile = (): PortalProfile => ({
    client,
    customization: custom,
    css_variables: custom.primary_color ? `--portal-primary-color: ${custom.primary_color};` : "",
    settings: {
      office_name: "Example Office",
      currency: "EUR",
      timezone: "UTC",
      date_format: "YYYY-MM-DD",
      time_format: "24h",
      week_start_day: 1,
      hours_format: "decimal",
      language: "en",
    },
    unread_notifications: notifications.filter((n) => !n.is_read).length,
    pending_approvals: 1,
    unread_messages: messages.filter((m) => m.sender_type === "team" && !m.read_at).length,
    links: [{ id: 1, name: "Harbour register", url: "https://example.test/register", icon: null, description: null }],
    widgets: prefs,
  });
  const dashboard = (): Dashboard => ({
    client,
    customization: custom,
    css_variables: custom.primary_color ? `--portal-primary-color: ${custom.primary_color};` : "",
    total_projects: projects.length,
    total_invoices: invoices.length,
    total_time_entries: entries.length,
    total_hours: 4,
    total_invoice_amount: 500,
    paid_invoice_amount: 450,
    unpaid_invoice_amount: 100,
    overpaid_invoice_amount: 50,
    display_currency: "EUR",
    projects,
    invoices,
    time_entries: entries,
    recent_time_entries: entries,
    project_hours: [
      { project_id: 1, project_name: "Harbour lease", hours: 2.5 },
      { project_id: 2, project_name: "Pier works", hours: 1.5 },
    ],
    pending_approvals_count: 1,
    unread_notifications_count: notifications.filter((n) => !n.is_read).length,
    unread_messages_count: messages.filter((m) => m.sender_type === "team" && !m.read_at).length,
    widgets: prefs,
  });
  const filteredEntries = (query: URLSearchParams) => {
    const projectId = query.get("project_id");
    const from = query.get("date_from");
    const to = query.get("date_to");
    const billable = query.get("billable");
    return entries.filter(
      (e) =>
        (!projectId || e.project_id === Number(projectId)) &&
        (!from || e.work_date >= from) &&
        (!to || e.work_date <= to) &&
        (!billable || String(e.billable) === billable || (billable === "1" && e.billable) || (billable === "0" && !e.billable)),
    );
  };
  return [
    ["GET", "/api/v1/client-portal/login-info", () => ok({ portal_client: null, customization: custom, css_variables: "" })],
    ["POST", "/api/v1/client-portal/login", ({ body }) => {
      const input = body as { username?: string; password?: string };
      if (!input.username || !input.password) return problem(400, "Username and password are required.");
      if (input.password === "wrong") return problem(401, "Invalid username or password.");
      return ok({ ok: true, message: `Welcome, ${client.name}!`, user_id: 1, client });
    }],
    ["POST", "/api/v1/client-portal/logout", () => ok({ ok: true }, 204)],
    ["GET", "/api/v1/client-portal/profile", () => ok(profile())],
    ["GET", "/api/v1/client-portal/dashboard", () => ok(dashboard())],
    ["GET", "/api/v1/client-portal/dashboard/preferences", () => ok(prefs)],
    ["POST", "/api/v1/client-portal/dashboard/preferences", ({ body }) => {
      const input = body as { widget_ids?: string[]; widget_order?: string[] };
      if (!Array.isArray(input.widget_ids)) return problem(400, "widget_ids must be a list", { fields: { widget_ids: "widget_ids must be a list" } });
      if (input.widget_ids.some((w) => !["stats", "pending_actions", "projects", "invoices", "time_entries"].includes(w))) return problem(400, "Invalid widget id(s)");
      prefs = { widget_ids: input.widget_ids, widget_order: input.widget_order ?? input.widget_ids };
      return ok(prefs);
    }],
    ["GET", "/api/v1/client-portal/projects", () => ok({ projects })],
    ["GET", "/api/v1/client-portal/projects/:id/comments", ({ params }) => {
      const id = Number(params.id);
      const project = projects.find((p) => p.id === id);
      if (!project) return problem(404, "Project not found");
      return ok({ project: { id: project.id, name: project.name }, comments: comments[id] ?? [] });
    }],
    ["POST", "/api/v1/client-portal/projects/:id/comments", ({ params, body }) => {
      const id = Number(params.id);
      const project = projects.find((p) => p.id === id);
      if (!project) return problem(404, "Project not found");
      const text = String((body as { comment?: string }).comment ?? "").trim();
      if (!text) return problem(400, "Comment cannot be empty.", { fields: { comment: "Comment cannot be empty." } });
      const created: CommentView = { id: nextCommentId++, content: text, created_at: new Date().toISOString(), is_client_comment: true, author_name: client.name };
      comments[id] = [created, ...(comments[id] ?? [])];
      return ok({ ok: true, comment: created, message: "Comment added successfully." }, 201);
    }],
    ["GET", "/api/v1/client-portal/invoices", ({ query }) => {
      const status = query.get("status") || "all";
      const list = invoices.filter((i) => status === "paid" ? i.payment_status === "fully_paid" : status === "unpaid" ? i.payment_status !== "fully_paid" : status === "overdue" ? i.is_overdue : true);
      return ok({ invoices: list, status_filter: status });
    }],
    ["GET", "/api/v1/client-portal/invoices/:id", ({ params }) => {
      const detail = invoiceDetail(Number(params.id));
      if (!detail) return problem(404, "Invoice not found.");
      return ok({ invoice: detail });
    }],
    ["GET", "/api/v1/client-portal/invoices/:id/pay", ({ params }) => {
      const id = Number(params.id);
      const found = invoices.find((i) => i.id === id);
      if (!found) return problem(404, "Invoice not found.");
      if (found.payment_status === "fully_paid") return ok({ invoice_id: id, payable: false, provider: null, message: "This invoice is already paid." });
      return ok({ invoice_id: id, payable: true, provider: "stripe", message: null });
    }],
    ["POST", "/api/v1/client-portal/invoices/:id/checkout", () => ok({ success: false, url: null, session_id: null, message: "No payment gateway configured" })],
    ["GET", "/api/v1/client-portal/payment/success", ({ query }) => {
      const id = Number(query.get("invoice_id") || "1");
      const found = invoices.find((i) => i.id === id);
      if (!found) return problem(404, "Invoice not found.");
      return ok({ invoice_id: id, payment_status: found.payment_status, is_paid: found.payment_status === "fully_paid", ledger_written: Boolean(query.get("token")), message: found.payment_status === "fully_paid" ? "Thank you! Your payment has been received." : "Your payment is being processed. We will confirm once it is complete." });
    }],
    ["GET", "/api/v1/client-portal/time-entries", ({ query }) => {
      const list = filteredEntries(query);
      return ok({
        projects: projects.map((p) => ({ id: p.id, name: p.name })),
        time_entries: list,
        total_entries: list.length,
        total_hours: Math.round(list.reduce((sum, e) => sum + e.duration_hours, 0) * 100) / 100,
        selected_project_id: query.get("project_id") ? Number(query.get("project_id")) : null,
        date_from: query.get("date_from"),
        date_to: query.get("date_to"),
      });
    }],
    ["GET", "/api/v1/client-portal/approvals", ({ query }) => {
      const status = query.get("status") || "pending";
      const all = [approval(1, status === "approved" ? "approved" : status === "rejected" ? "rejected" : "pending"), approval(2, "approved")];
      const list = status === "all" ? all : all.filter((a) => a.status === status);
      return ok({ approvals: list, pending_count: status === "pending" ? list.length : 1, status_filter: status });
    }],
    ["GET", "/api/v1/client-portal/approvals/:id", ({ params }) => {
      const id = Number(params.id);
      if (id !== 1 && id !== 2) return problem(404, "Approval not found.");
      return ok(approval(id, id === 2 ? "approved" : "pending"));
    }],
    ["POST", "/api/v1/client-portal/approvals/:id/approve", ({ params, body }) => {
      const view = approval(Number(params.id), "approved");
      view.approval_comment = String((body as { comment?: string }).comment ?? "") || null;
      return ok({ approval: view, message: "Time entry approved successfully." });
    }],
    ["POST", "/api/v1/client-portal/approvals/:id/reject", ({ params, body }) => {
      const reason = String((body as { reason?: string }).reason ?? "").trim();
      if (!reason) return problem(400, "Rejection reason is required.", { fields: { reason: "Rejection reason is required." } });
      const view = approval(Number(params.id), "rejected");
      view.rejection_reason = reason;
      return ok({ approval: view, message: "Time entry rejected." });
    }],
    ["GET", "/api/v1/client-portal/notifications", ({ query }) => {
      const filter = query.get("filter") || "all";
      const list = filter === "unread" ? notifications.filter((n) => !n.is_read) : notifications;
      return ok({ notifications: [...list], unread_count: notifications.filter((n) => !n.is_read).length, filter_type: filter });
    }],
    ["POST", "/api/v1/client-portal/notifications/mark-all-read", () => {
      let marked = 0;
      for (const n of notifications) {
        if (!n.is_read) {
          n.is_read = true;
          n.read_at = new Date().toISOString();
          marked++;
        }
      }
      return ok({ ok: true, marked, message: `Marked ${marked} notifications as read.` });
    }],
    ["POST", "/api/v1/client-portal/notifications/:id/read", ({ params }) => {
      const found = notifications.find((n) => n.id === Number(params.id));
      if (!found) return problem(404, "Notification not found.");
      found.is_read = true;
      found.read_at = new Date().toISOString();
      return ok({ ok: true, message: "Notification marked as read." });
    }],
    ["GET", "/api/v1/client-portal/messages", () => {
      for (const m of messages) if (m.sender_type === "team" && !m.read_at) m.read_at = new Date().toISOString();
      return ok({ messages: [...messages], unread_count: 0 });
    }],
    ["POST", "/api/v1/client-portal/messages", ({ body }) => {
      const text = String((body as { body?: string }).body ?? "").trim();
      if (!text) return problem(400, "Message cannot be empty.", { fields: { body: "Message cannot be empty." } });
      const created: MessageView = { id: nextMessageId++, client_id: 1, sender_type: "client", sender_id: 1, sender_name: client.name, body: text, attachments: [], read_at: null, created_at: new Date().toISOString() };
      messages.push(created);
      return ok({ success: true, message: created }, 201);
    }],
    ["GET", "/api/v1/client-portal/messages/poll", ({ query }) => {
      const after = Number(query.get("after_id") || "0");
      return ok({ messages: messages.filter((m) => m.id > after) });
    }],
    ["GET", "/api/v1/client-portal/documents", () => ok({ documents })],
    ["GET", "/api/v1/client-portal/issues", ({ query }) => {
      const status = query.get("status") || "all";
      return ok({ issues: issues.filter((i) => status === "all" || i.status === status), status_filter: status, portal_issues_enabled: client.portal_issues_enabled });
    }],
    ["GET", "/api/v1/client-portal/issues/:id", ({ params }) => {
      const found = issues.find((i) => i.id === Number(params.id));
      if (!found) return problem(404, "Issue not found.");
      return ok({ issue: found });
    }],
    ["POST", "/api/v1/client-portal/issues", ({ body }) => {
      const input = body as { title?: string; description?: string | null; project_id?: number | null; priority?: string | null; submitter_name?: string | null; submitter_email?: string | null };
      if (!input.title?.trim()) return problem(400, "Title is required.", { fields: { title: "Title is required." } });
      const project = input.project_id ? projects.find((p) => p.id === Number(input.project_id)) : null;
      if (input.project_id && !project) return problem(400, "Invalid project selected.", { fields: { project_id: "Invalid project selected." } });
      const priority = input.priority || "medium";
      const labels: Record<string, string> = { low: "Low", medium: "Medium", high: "High", urgent: "Urgent" };
      const created: PortalIssue = {
        id: nextIssueId++,
        client_id: 1,
        project_id: project?.id ?? null,
        project_name: project?.name ?? null,
        task_id: null,
        task_name: null,
        title: input.title.trim(),
        description: input.description ?? null,
        status: "open",
        status_display: "Open",
        priority,
        priority_display: labels[priority] ?? "Medium",
        submitted_by_client: true,
        client_submitter_name: input.submitter_name ?? null,
        client_submitter_email: input.submitter_email ?? null,
        created_at: new Date().toISOString(),
        updated_at: new Date().toISOString(),
        resolved_at: null,
      };
      issues = [created, ...issues];
      return ok({ issue: created }, 201);
    }],
    ["GET", "/api/v1/client-portal/activity", () => ok({ items: feed })],
    ["GET", "/api/v1/client-portal/reports", ({ query }) => ok(report(Math.max(1, Math.min(365, Number(query.get("days") || "30")))))],
    ["GET", "/api/v1/client-portal/survey/:token", ({ params }) => ok({ survey: { ...surveyState, token: params.token ?? "demo-token" }, client_name: client.name, message: null })],
    ["POST", "/api/v1/client-portal/survey/:token", ({ body }) => {
      const input = body as { nps_score?: number | string; comment?: string };
      const score = Number(input.nps_score);
      if (!Number.isInteger(score) || score < 0 || score > 10) return problem(400, "NPS score must be between 0 and 10", { fields: { nps_score: "NPS score must be between 0 and 10" } });
      if (!surveyState.is_completed && !surveyState.is_expired) {
        surveyState = { ...surveyState, nps_score: score, comment: (input.comment ?? "").trim() || null, responded_at: new Date().toISOString(), is_completed: true };
      }
      return ok({ survey: surveyState, client_name: client.name, message: "Thank you for your feedback!" });
    }],
    ["GET", "/api/v1/client-portal/set-password/:token", ({ params }) => {
      if (!params.token || params.token === "bad") return problem(400, "Invalid or expired password setup token. Please request a new one.", { fields: { token: "Invalid or expired password setup token. Please request a new one." } });
      return ok({ valid: true, client_name: client.name, portal_username: "harbour-portal" });
    }],
    ["POST", "/api/v1/client-portal/set-password", ({ body }) => {
      const input = body as { token?: string; password?: string; password_confirm?: string };
      if (!input.token || input.token === "bad") return problem(400, "Invalid or expired password setup token.", { fields: { token: "Invalid or expired password setup token." } });
      if (!input.password || input.password.length < 8) return problem(400, "Password must be at least 8 characters long.", { fields: { password: "Password must be at least 8 characters long." } });
      if (input.password !== input.password_confirm) return problem(400, "Passwords do not match.", { fields: { password_confirm: "Passwords do not match." } });
      return ok({ ok: true, message: "Password set successfully! You can now log in to the portal." });
    }],
    ["GET", "/api/v1/clients/:id/portal-customization", () => ok({ client, customization: custom })],
    ["PUT", "/api/v1/clients/:id/portal-customization", ({ body }) => {
      const input = body as Record<string, unknown>;
      const text = (key: keyof Customization) => {
        if (!(key in input)) return;
        const value = input[key];
        (custom as unknown as Record<string, unknown>)[key] = value === null || value === undefined || value === "" ? null : String(value);
      };
      for (const key of ["logo_url", "primary_color", "secondary_color", "accent_color", "font_family", "heading_font", "custom_css", "custom_header_html", "custom_footer_html", "portal_title", "portal_description", "welcome_message"] as (keyof Customization)[]) text(key);
      for (const key of ["show_projects", "show_invoices", "show_time_entries", "show_quotes"] as const) if (typeof input[key] === "boolean") custom[key] = input[key] as boolean;
      custom = { ...custom, updated_at: new Date().toISOString() };
      return ok({ success: true, customization: custom });
    }],
    ["GET", "/api/v1/admin/client-surveys", ({ query }) => {
      const rows = [
        { id: 1, client_id: 1, client_name: client.name, project_id: null, invoice_id: 2, trigger: "invoice_paid", nps_score: 9, comment: "Great work", sent_at: "2026-02-21T10:00:00Z", responded_at: "2026-02-22T10:00:00Z", expires_at: "2026-03-23T10:00:00Z" },
        { id: 2, client_id: 1, client_name: client.name, project_id: null, invoice_id: null, trigger: "project_close", nps_score: null, comment: null, sent_at: "2026-03-01T10:00:00Z", responded_at: null, expires_at: "2026-03-31T10:00:00Z" },
      ];
      void query;
      return ok({ surveys: rows, stats: { responses: 1, avg_score: 9, nps: 100 } });
    }],
    ["GET", "/api/v1/portal/projects", () => ok({ projects: projects.map((p) => ({ id: p.id, name: p.name, status: p.status, description: p.description })) })],
    ["GET", "/api/v1/portal/invoices", () => ok({ invoices })],
    ["GET", "/api/v1/portal/invoices/:id", ({ params }) => {
      const detail = invoiceDetail(Number(params.id));
      return detail ? ok({ invoice: detail }) : problem(404, "Invoice not found");
    }],
    ["GET", "/api/v1/portal/time-entries", () => ok({ time_entries: entries })],
    ["GET", "/api/v1/portal/messages", () => ok({ messages })],
    ["POST", "/api/v1/portal/messages", () => ok({ message: messages[0] }, 201)],
    ["GET", "/api/v1/portal/documents", () => ok({ documents: documents.map((d) => ({ id: d.id, type: d.type, filename: d.original_filename, mime_type: d.mime_type, created_at: d.uploaded_at })) })],
    // A paged helper is exported for consistency with the other areas; not used here.
    ["GET", "/api/v1/client-portal/_unused", ({ query }) => ok(paged(projects, query))],
  ];
}
