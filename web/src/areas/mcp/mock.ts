// The pretend program for this area: used by `npm run dev`, the walk and tests.
import { ok, type MockRoute } from "../../../mock/handle.ts";
import type { AgentAccessStatus, AgentAuditResponse, McpInfo, ToolInfo } from "./types/index.ts";

const tool = (name: string, description: string, admin: boolean, write: boolean): ToolInfo => ({
  name,
  description,
  admin,
  write,
  read_only: !write,
});

const tools: ToolInfo[] = [
  // User tools (13).
  tool("whoami", "Current user, timezone, standard hours per day, roles, and enabled modules.", false, false),
  tool("list_my_projects", "Projects the current user may log time to (favorites first when available), with tasks.", false, false),
  tool("find_project", "Find a project (and optional task) by name substring.", false, false),
  tool("list_my_time_entries", "List the current user's time entries for a period (ISO dates).", false, false),
  tool("my_week", "Hours per day for the current week against standard hours; highlights empty days.", false, false),
  tool("timer_status", "Current timer status for the authenticated user.", false, false),
  tool("log_time", "Log a time entry. Without confirm=true returns a preview only.", false, true),
  tool("log_time_batch", "Log multiple time entries. Each item follows log_time fields. Requires confirm=true to write.", false, true),
  tool("start_timer", "Start a timer on a project or client.", false, true),
  tool("stop_timer", "Stop the active timer.", false, true),
  tool("restart_timer", "Restart/resume timer from a previous entry id when supported by the API.", false, true),
  tool("update_my_time_entry", "Update one of the current user's time entries (not invoiced / not locked). Requires confirm=true.", false, true),
  tool("delete_my_time_entry", "Delete one of the current user's time entries. Requires confirm=true.", false, true),
  // Admin read tools (24).
  tool("list_users", "List users (admin). Read-only.", true, false),
  tool("list_clients", "List clients.", true, false),
  tool("get_client", "Get a client by id.", true, false),
  tool("list_projects_admin", "List all projects (admin view).", true, false),
  tool("get_project", "Get a project by id.", true, false),
  tool("list_tasks", "List tasks; optional project_id filter (any project).", true, false),
  tool("list_time_entries_admin", "List time entries; optional user_id filter (admin).", true, false),
  tool("get_time_entry_admin", "Get one time entry by id (any user). Read-only.", true, false),
  tool("report_summary", "Time tracking summary report grouped by project/user.", true, false),
  tool("report_unbilled", "Unbilled hours and amount per project (matches invoice rate resolution).", true, false),
  tool("report_expenses", "Expense totals by project, user, and category for a period.", true, false),
  tool("report_budget", "Budget vs actuals: project health, estimates-vs-actuals, and budget alerts.", true, false),
  tool("report_missing_hours", "Users who logged less than standard hours in a period.", true, false),
  tool("list_invoices", "List invoices.", true, false),
  tool("get_invoice", "Get invoice detail by id.", true, false),
  tool("list_invoice_time_entries", "List time entries included on an invoice.", true, false),
  tool("get_invoice_pdf_url", "Return the API path to download an invoice PDF.", true, false),
  tool("get_invoice_pdf", "Download an invoice PDF as base64 (embedded).", true, false),
  tool("list_quotes", "List quotes.", true, false),
  tool("get_quote", "Get a quote by id.", true, false),
  tool("list_expenses", "List expenses.", true, false),
  tool("get_expense", "Get an expense by id.", true, false),
  tool("list_expense_categories", "List expense categories.", true, false),
  tool("list_project_costs", "List non-hourly project costs for a project.", true, false),
  // Admin write tools (24).
  tool("create_client", "Create a client. Requires confirm=true.", true, true),
  tool("update_client", "Update a client. Requires confirm=true.", true, true),
  tool("create_project", "Create a project. Requires confirm=true.", true, true),
  tool("update_project", "Update a project. Requires confirm=true.", true, true),
  tool("create_task", "Create a task on a project. Requires confirm=true.", true, true),
  tool("update_task", "Update a task. Requires confirm=true.", true, true),
  tool("delete_task", "Delete a task. Requires confirm=true.", true, true),
  tool("update_time_entry_admin", "Update any user's time entry. Requires confirm=true.", true, true),
  tool("delete_time_entry_admin", "Delete any user's time entry. Refused for invoiced entries. Requires confirm=true.", true, true),
  tool("bulk_update_time_entries", "Bulk-update time entries: billable, project_id, and/or task_id.", true, true),
  tool("log_time_for_user", "Admin: log time for a user_id. Preview unless confirm=true.", true, true),
  tool("create_expense", "Create an expense. Requires confirm=true.", true, true),
  tool("update_expense", "Update an expense. Requires confirm=true.", true, true),
  tool("approve_expense", "Approve a pending expense. Requires confirm=true.", true, true),
  tool("reject_expense", "Reject a pending expense. Requires confirm=true and reason.", true, true),
  tool("create_quote", "Create a quote. Requires confirm=true.", true, true),
  tool("update_quote", "Update a quote. Requires confirm=true.", true, true),
  tool("create_project_cost", "Create a non-hourly project cost. Requires confirm=true.", true, true),
  tool("create_invoice", "Create an invoice. Requires confirm=true. Does not send.", true, true),
  tool("update_invoice", "Update draft invoice header fields. Requires confirm=true.", true, true),
  tool("delete_invoice", "Cancel a draft invoice only. Requires confirm=true. Does not send.", true, true),
  tool("invoice_from_unbilled", "Create a draft invoice from all unbilled time for a client.", true, true),
  tool("invoice_generate_from_time", "Add time entry IDs to an existing invoice. Requires confirm=true.", true, true),
  tool("update_invoice_items", "Replace invoice line items on a draft invoice. Requires confirm=true.", true, true),
];

const info: McpInfo = {
  endpoint: "/mcp",
  server_name: "TimeTracker",
  instructions:
    "TimeTracker MCP server. Time-tracking tools never take user_id for regular users. Destructive and log_time writes require confirm=true. No tools send email, Peppol, SDI, or charge payments.",
  protocol_versions: ["2025-06-18", "2025-03-26", "2024-11-05"],
};

export function mock(): MockRoute[] {
  const agentStatus: AgentAccessStatus = {
    policy: {
      public_agents_enabled: true,
      ai_training_allowed: false,
      delegated_agents_enabled: false,
      rate_limit_per_minute: 60,
    },
    content_signal: "Content-Signal: ai-train=no, search=yes, ai-input=yes",
    ping_count: 2,
    rejected_summary: {
      disabled: 1,
      unauthorized: 0,
      rate_limited: 0,
      forbidden: 0,
      bad_request: 0,
      payload_too_large: 0,
    },
    corrupt_state_detected: false,
    env_overrides: [],
  };
  const agentAudit: AgentAuditResponse = {
    entries: [
      {
        timestamp: "2026-12-30T20:00:00Z",
        token_id: "1",
        token_name: "Demo Key",
        method: "POST",
        path_or_tool: "tools/call:whoami",
        outcome: "ok",
        status_code: 200,
      },
    ],
    ping_count: 2,
    rejected_summary: agentStatus.rejected_summary,
  };
  return [
    ["GET", "/api/v1/mcp/info", () => ok(info)],
    ["GET", "/api/v1/agent-access/policy", () => ok(agentStatus)],
    [
      "PATCH",
      "/api/v1/agent-access/policy",
      ({ body }) => {
        const patch = (body ?? {}) as Partial<AgentAccessStatus["policy"]>;
        agentStatus.policy = { ...agentStatus.policy, ...patch };
        agentStatus.content_signal = `Content-Signal: ai-train=${agentStatus.policy.ai_training_allowed ? "yes" : "no"}, search=yes, ai-input=${agentStatus.policy.public_agents_enabled ? "yes" : "no"}`;
        return ok(agentStatus);
      },
    ],
    ["GET", "/api/v1/agent-access/audit", () => ok(agentAudit)],
    [
      "GET",
      "/api/v1/mcp/tools",
      ({ query }) => {
        const q = (query.get("q") ?? "").trim().toLowerCase();
        const sort = query.get("sort") ?? "name";
        const descending = sort.startsWith("-");
        const key = (sort.replace(/^-/, "") || "name") as keyof ToolInfo;
        let rows = tools.filter((row) => !q || row.name.toLowerCase().includes(q) || row.description.toLowerCase().includes(q));
        rows = [...rows].sort((a, b) => String(a[key]).localeCompare(String(b[key])));
        if (descending) rows.reverse();
        const page = Number(query.get("page")) || 1;
        const perPage = Math.min(Number(query.get("per_page")) || 25, 100);
        return ok({
          items: rows.slice((page - 1) * perPage, page * perPage),
          total: rows.length,
          page,
          per_page: perPage,
        });
      },
    ],
  ];
}
