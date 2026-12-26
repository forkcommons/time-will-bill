//! The 61 tools of the old `mcp_server/` (`tools_user.py` and `tools_admin.py`): same names,
//! descriptions and inputs. The inputs are JSON Schemas in the shape the old FastMCP made.

use serde_json::{Value, json};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Group {
    User,
    Admin,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    Read,
    Write,
}

#[derive(Debug, Clone)]
pub struct ToolDef {
    pub name: &'static str,
    pub description: &'static str,
    pub group: Group,
    pub access: Access,
    pub read_only: bool,
    pub destructive: bool,
    pub idempotent: bool,
    pub schema: Value,
}

/// An input that must be given.
fn req(kind: &str) -> Value {
    match kind {
        "int" => json!({"type": "integer"}),
        "str" => json!({"type": "string"}),
        "bool" => json!({"type": "boolean"}),
        "obj" => json!({"type": "object", "additionalProperties": true}),
        "ints" => json!({"type": "array", "items": {"type": "integer"}}),
        "objs" => {
            json!({"type": "array", "items": {"type": "object", "additionalProperties": true}})
        }
        _ => json!({}),
    }
}

/// An input that may be left out or sent as `null`.
fn opt(kind: &str) -> Value {
    match kind {
        "int" => json!({"type": ["integer", "null"], "default": null}),
        "str" => json!({"type": ["string", "null"], "default": null}),
        "bool" => json!({"type": ["boolean", "null"], "default": null}),
        _ => json!({"type": ["object", "null"], "default": null, "additionalProperties": true}),
    }
}

fn int_default(value: i64) -> Value {
    json!({"type": "integer", "default": value})
}

fn str_default(value: &str) -> Value {
    json!({"type": "string", "default": value})
}

fn bool_default(value: bool) -> Value {
    json!({"type": "boolean", "default": value})
}

fn schema(required: &[&str], properties: Vec<(&str, Value)>) -> Value {
    let mut map = serde_json::Map::new();
    for (name, value) in properties {
        map.insert(name.to_owned(), value);
    }
    json!({"type": "object", "properties": Value::Object(map), "required": required})
}

fn read_tool(
    name: &'static str,
    description: &'static str,
    group: Group,
    required: &[&str],
    properties: Vec<(&str, Value)>,
) -> ToolDef {
    ToolDef {
        name,
        description,
        group,
        access: Access::Read,
        read_only: true,
        destructive: false,
        idempotent: false,
        schema: schema(required, properties),
    }
}

fn write_tool(
    name: &'static str,
    description: &'static str,
    group: Group,
    destructive: bool,
    idempotent: bool,
    required: &[&str],
    properties: Vec<(&str, Value)>,
) -> ToolDef {
    ToolDef {
        name,
        description,
        group,
        access: Access::Write,
        read_only: false,
        destructive,
        idempotent,
        schema: schema(required, properties),
    }
}

/// Every tool, user tools first, then admin tools, in the order of the old files.
pub fn all() -> Vec<ToolDef> {
    use Group::{Admin, User};

    // ---- tools_user.py ----
    let mut list = vec![read_tool(
        "whoami",
        "Current user, timezone, standard hours per day, roles, and enabled modules.",
        User,
        &[],
        vec![],
    )];
    list.push(read_tool(
        "list_my_projects",
        "Projects the current user may log time to (favorites first when available), with tasks.",
        User,
        &[],
        vec![],
    ));
    list.push(read_tool(
        "find_project",
        "Find a project (and optional task) by name substring.",
        User,
        &["query"],
        vec![("query", req("str")), ("task_query", opt("str"))],
    ));
    list.push(read_tool(
        "list_my_time_entries",
        "List the current user's time entries for a period (ISO dates).",
        User,
        &[],
        vec![
            ("start_date", opt("str")),
            ("end_date", opt("str")),
            ("project_id", opt("int")),
            ("source", opt("str")),
        ],
    ));
    list.push(read_tool(
        "my_week",
        "Hours per day for the current week against standard hours; highlights empty days.",
        User,
        &[],
        vec![("week_start", opt("str"))],
    ));
    list.push(read_tool(
        "timer_status",
        "Current timer status for the authenticated user.",
        User,
        &[],
        vec![],
    ));
    list.push(write_tool(
        "log_time",
        "Log a time entry. Without confirm=true returns a preview only. \
         Use date+duration_seconds for duration-only (placed after last entry that day), \
         or start_time/end_time. Set unconfirmed=true to request approval after write. \
         Always pass an idempotency_key for retries.",
        User,
        false,
        true,
        &[],
        vec![
            ("project_id", opt("int")),
            ("client_id", opt("int")),
            ("task_id", opt("int")),
            ("date", opt("str")),
            ("duration_seconds", opt("int")),
            ("start_time", opt("str")),
            ("end_time", opt("str")),
            ("notes", opt("str")),
            ("tags", opt("str")),
            ("billable", bool_default(true)),
            ("confirm", bool_default(false)),
            ("unconfirmed", bool_default(false)),
            ("idempotency_key", opt("str")),
        ],
    ));
    list.push(write_tool(
        "log_time_batch",
        "Log multiple time entries. Each item follows log_time fields. Requires confirm=true to write.",
        User,
        false,
        true,
        &["entries"],
        vec![("entries", req("objs")), ("confirm", bool_default(false))],
    ));
    list.push(write_tool(
        "start_timer",
        "Start a timer on a project or client.",
        User,
        false,
        false,
        &[],
        vec![
            ("project_id", opt("int")),
            ("client_id", opt("int")),
            ("task_id", opt("int")),
            ("notes", opt("str")),
            ("confirm", bool_default(false)),
        ],
    ));
    list.push(write_tool(
        "stop_timer",
        "Stop the active timer.",
        User,
        false,
        false,
        &[],
        vec![("confirm", bool_default(false))],
    ));
    list.push(write_tool(
        "restart_timer",
        "Restart/resume timer from a previous entry id when supported by the API.",
        User,
        false,
        false,
        &[],
        vec![("entry_id", opt("int")), ("confirm", bool_default(false))],
    ));
    list.push(write_tool(
        "update_my_time_entry",
        "Update one of the current user's time entries (not invoiced / not locked). Requires confirm=true.",
        User,
        true,
        false,
        &["entry_id", "fields"],
        vec![
            ("entry_id", req("int")),
            ("fields", req("obj")),
            ("confirm", bool_default(false)),
        ],
    ));
    list.push(write_tool(
        "delete_my_time_entry",
        "Delete one of the current user's time entries. Requires confirm=true.",
        User,
        true,
        false,
        &["entry_id"],
        vec![("entry_id", req("int")), ("confirm", bool_default(false))],
    ));

    // ---- tools_admin.py, read tools ----
    list.push(read_tool(
        "list_users",
        "List users (admin). Read-only.",
        Admin,
        &[],
        vec![("page", int_default(1)), ("per_page", int_default(50))],
    ));
    list.push(read_tool(
        "list_clients",
        "List clients.",
        Admin,
        &[],
        vec![
            ("page", int_default(1)),
            ("per_page", int_default(50)),
            ("search", opt("str")),
        ],
    ));
    list.push(read_tool(
        "get_client",
        "Get a client by id.",
        Admin,
        &["client_id"],
        vec![("client_id", req("int"))],
    ));
    list.push(read_tool(
        "list_projects_admin",
        "List all projects (admin view).",
        Admin,
        &[],
        vec![
            ("page", int_default(1)),
            ("per_page", int_default(50)),
            ("client_id", opt("int")),
        ],
    ));
    list.push(read_tool(
        "get_project",
        "Get a project by id.",
        Admin,
        &["project_id"],
        vec![("project_id", req("int"))],
    ));
    list.push(read_tool(
        "list_tasks",
        "List tasks; optional project_id filter (any project).",
        Admin,
        &[],
        vec![
            ("project_id", opt("int")),
            ("status", opt("str")),
            ("page", int_default(1)),
            ("per_page", int_default(50)),
        ],
    ));
    list.push(read_tool(
        "list_time_entries_admin",
        "List time entries; optional user_id filter (admin).",
        Admin,
        &[],
        vec![
            ("user_id", opt("int")),
            ("project_id", opt("int")),
            ("start_date", opt("str")),
            ("end_date", opt("str")),
            ("source", opt("str")),
            ("page", int_default(1)),
            ("per_page", int_default(50)),
        ],
    ));
    list.push(read_tool(
        "get_time_entry_admin",
        "Get one time entry by id (any user). Read-only.",
        Admin,
        &["entry_id"],
        vec![("entry_id", req("int"))],
    ));
    list.push(read_tool(
        "report_summary",
        "Time tracking summary report grouped by project/user.",
        Admin,
        &[],
        vec![
            ("start_date", opt("str")),
            ("end_date", opt("str")),
            ("project_id", opt("int")),
            ("user_id", opt("int")),
        ],
    ));
    list.push(read_tool(
        "report_unbilled",
        "Unbilled hours and amount per project (matches invoice rate resolution).",
        Admin,
        &[],
        vec![
            ("client_id", opt("int")),
            ("project_id", opt("int")),
            ("start_date", opt("str")),
            ("end_date", opt("str")),
        ],
    ));
    list.push(read_tool(
        "report_expenses",
        "Expense totals by project, user, and category for a period.",
        Admin,
        &["start_date", "end_date"],
        vec![
            ("start_date", req("str")),
            ("end_date", req("str")),
            ("project_id", opt("int")),
            ("user_id", opt("int")),
            ("category", opt("str")),
            ("status", opt("str")),
        ],
    ));
    list.push(read_tool(
        "report_budget",
        "Budget vs actuals: project health, estimates-vs-actuals, and budget alerts.",
        Admin,
        &[],
        vec![("project_id", opt("int"))],
    ));
    list.push(read_tool(
        "report_missing_hours",
        "Users who logged less than standard hours (weekdays × standard_hours_per_day) in a period.",
        Admin,
        &["start_date", "end_date"],
        vec![
            ("start_date", req("str")),
            ("end_date", req("str")),
            ("only_missing", bool_default(true)),
        ],
    ));
    list.push(read_tool(
        "list_invoices",
        "List invoices.",
        Admin,
        &[],
        vec![
            ("page", int_default(1)),
            ("per_page", int_default(50)),
            ("client_id", opt("int")),
        ],
    ));
    list.push(read_tool(
        "get_invoice",
        "Get invoice detail by id.",
        Admin,
        &["invoice_id"],
        vec![("invoice_id", req("int"))],
    ));
    list.push(read_tool(
        "list_invoice_time_entries",
        "List time entries included on an invoice (derived from line item time_entry_ids).",
        Admin,
        &["invoice_id"],
        vec![("invoice_id", req("int"))],
    ));
    list.push(read_tool(
        "get_invoice_pdf_url",
        "Return the API path to download an invoice PDF (does not email or send Peppol/SDI).",
        Admin,
        &["invoice_id"],
        vec![("invoice_id", req("int"))],
    ));
    list.push(read_tool(
        "get_invoice_pdf",
        "Download an invoice PDF as base64 (embedded). Does not email or send Peppol/SDI.",
        Admin,
        &["invoice_id"],
        vec![("invoice_id", req("int")), ("size", str_default("A4"))],
    ));
    list.push(read_tool(
        "list_quotes",
        "List quotes.",
        Admin,
        &[],
        vec![("page", int_default(1)), ("per_page", int_default(50))],
    ));
    list.push(read_tool(
        "get_quote",
        "Get a quote by id.",
        Admin,
        &["quote_id"],
        vec![("quote_id", req("int"))],
    ));
    list.push(read_tool(
        "list_expenses",
        "List expenses.",
        Admin,
        &[],
        vec![
            ("page", int_default(1)),
            ("per_page", int_default(50)),
            ("project_id", opt("int")),
        ],
    ));
    list.push(read_tool(
        "get_expense",
        "Get an expense by id.",
        Admin,
        &["expense_id"],
        vec![("expense_id", req("int"))],
    ));
    list.push(read_tool(
        "list_expense_categories",
        "List expense categories.",
        Admin,
        &[],
        vec![("include_inactive", bool_default(false))],
    ));
    list.push(read_tool(
        "list_project_costs",
        "List non-hourly project costs for a project.",
        Admin,
        &["project_id"],
        vec![
            ("project_id", req("int")),
            ("start_date", opt("str")),
            ("end_date", opt("str")),
            ("page", int_default(1)),
            ("per_page", int_default(50)),
        ],
    ));

    // ---- tools_admin.py, write tools ----
    list.push(write_tool(
        "create_client",
        "Create a client. Requires confirm=true.",
        Admin,
        false,
        false,
        &["fields"],
        vec![("fields", req("obj")), ("confirm", bool_default(false))],
    ));
    list.push(write_tool(
        "update_client",
        "Update a client. Requires confirm=true.",
        Admin,
        true,
        false,
        &["client_id", "fields"],
        vec![
            ("client_id", req("int")),
            ("fields", req("obj")),
            ("confirm", bool_default(false)),
        ],
    ));
    list.push(write_tool(
        "create_project",
        "Create a project. Requires confirm=true.",
        Admin,
        false,
        false,
        &["fields"],
        vec![("fields", req("obj")), ("confirm", bool_default(false))],
    ));
    list.push(write_tool(
        "update_project",
        "Update a project. Requires confirm=true.",
        Admin,
        true,
        false,
        &["project_id", "fields"],
        vec![
            ("project_id", req("int")),
            ("fields", req("obj")),
            ("confirm", bool_default(false)),
        ],
    ));
    list.push(write_tool(
        "create_task",
        "Create a task on a project. Requires confirm=true.",
        Admin,
        false,
        false,
        &["project_id", "fields"],
        vec![
            ("project_id", req("int")),
            ("fields", req("obj")),
            ("confirm", bool_default(false)),
        ],
    ));
    list.push(write_tool(
        "update_task",
        "Update a task. Requires confirm=true.",
        Admin,
        true,
        false,
        &["task_id", "fields"],
        vec![
            ("task_id", req("int")),
            ("fields", req("obj")),
            ("confirm", bool_default(false)),
        ],
    ));
    list.push(write_tool(
        "delete_task",
        "Delete a task. Requires confirm=true.",
        Admin,
        true,
        false,
        &["task_id"],
        vec![("task_id", req("int")), ("confirm", bool_default(false))],
    ));
    list.push(write_tool(
        "update_time_entry_admin",
        "Update any user's time entry (notes, project, task, times/duration, billable). Requires confirm=true.",
        Admin,
        true,
        false,
        &["entry_id", "fields"],
        vec![
            ("entry_id", req("int")),
            ("fields", req("obj")),
            ("confirm", bool_default(false)),
        ],
    ));
    list.push(write_tool(
        "delete_time_entry_admin",
        "Delete any user's time entry. Refused for invoiced (paid) entries. Requires confirm=true.",
        Admin,
        true,
        false,
        &["entry_id"],
        vec![
            ("entry_id", req("int")),
            ("confirm", bool_default(false)),
            ("reason", opt("str")),
        ],
    ));
    list.push(write_tool(
        "bulk_update_time_entries",
        "Bulk-update time entries: billable, project_id, and/or task_id. \
         Preview unless confirm=true. Skips running and invoiced entries.",
        Admin,
        true,
        false,
        &["entry_ids"],
        vec![
            ("entry_ids", req("ints")),
            ("billable", opt("bool")),
            ("project_id", opt("int")),
            ("task_id", opt("int")),
            ("confirm", bool_default(false)),
        ],
    ));
    list.push(write_tool(
        "log_time_for_user",
        "Admin: log time for a user_id. Preview unless confirm=true. source=agent.",
        Admin,
        false,
        true,
        &["user_id"],
        vec![
            ("user_id", req("int")),
            ("project_id", opt("int")),
            ("client_id", opt("int")),
            ("task_id", opt("int")),
            ("date", opt("str")),
            ("duration_seconds", opt("int")),
            ("start_time", opt("str")),
            ("end_time", opt("str")),
            ("notes", opt("str")),
            ("billable", bool_default(true)),
            ("confirm", bool_default(false)),
            ("unconfirmed", bool_default(false)),
            ("idempotency_key", opt("str")),
        ],
    ));
    list.push(write_tool(
        "create_expense",
        "Create an expense. Requires confirm=true.",
        Admin,
        false,
        false,
        &["fields"],
        vec![("fields", req("obj")), ("confirm", bool_default(false))],
    ));
    list.push(write_tool(
        "update_expense",
        "Update an expense. Requires confirm=true.",
        Admin,
        true,
        false,
        &["expense_id", "fields"],
        vec![
            ("expense_id", req("int")),
            ("fields", req("obj")),
            ("confirm", bool_default(false)),
        ],
    ));
    list.push(write_tool(
        "approve_expense",
        "Approve a pending expense. Requires confirm=true.",
        Admin,
        true,
        false,
        &["expense_id"],
        vec![
            ("expense_id", req("int")),
            ("notes", opt("str")),
            ("confirm", bool_default(false)),
        ],
    ));
    list.push(write_tool(
        "reject_expense",
        "Reject a pending expense. Requires confirm=true and reason.",
        Admin,
        true,
        false,
        &["expense_id", "reason"],
        vec![
            ("expense_id", req("int")),
            ("reason", req("str")),
            ("confirm", bool_default(false)),
        ],
    ));
    list.push(write_tool(
        "create_quote",
        "Create a quote. Requires confirm=true.",
        Admin,
        false,
        false,
        &["fields"],
        vec![("fields", req("obj")), ("confirm", bool_default(false))],
    ));
    list.push(write_tool(
        "update_quote",
        "Update a quote. Requires confirm=true.",
        Admin,
        true,
        false,
        &["quote_id", "fields"],
        vec![
            ("quote_id", req("int")),
            ("fields", req("obj")),
            ("confirm", bool_default(false)),
        ],
    ));
    list.push(write_tool(
        "create_project_cost",
        "Create a non-hourly project cost. Requires confirm=true.",
        Admin,
        false,
        false,
        &["project_id", "fields"],
        vec![
            ("project_id", req("int")),
            ("fields", req("obj")),
            ("confirm", bool_default(false)),
        ],
    ));
    list.push(write_tool(
        "create_invoice",
        "Create an invoice. Requires confirm=true. Does not send email or e-invoice.",
        Admin,
        false,
        false,
        &["fields"],
        vec![("fields", req("obj")), ("confirm", bool_default(false))],
    ));
    list.push(write_tool(
        "update_invoice",
        "Update draft invoice header fields (dates, notes, terms, currency, …). Requires confirm=true.",
        Admin,
        true,
        false,
        &["invoice_id", "fields"],
        vec![
            ("invoice_id", req("int")),
            ("fields", req("obj")),
            ("confirm", bool_default(false)),
        ],
    ));
    list.push(write_tool(
        "delete_invoice",
        "Cancel a draft invoice only (soft-cancel). Requires confirm=true. Does not send.",
        Admin,
        true,
        false,
        &["invoice_id"],
        vec![("invoice_id", req("int")), ("confirm", bool_default(false))],
    ));
    list.push(write_tool(
        "invoice_from_unbilled",
        "Create a draft invoice from all unbilled time for a client. Requires confirm=true. Does not send.",
        Admin,
        false,
        false,
        &["client_id"],
        vec![
            ("client_id", req("int")),
            ("confirm", bool_default(false)),
        ],
    ));
    list.push(write_tool(
        "invoice_generate_from_time",
        "Add time entry IDs to an existing invoice. Requires confirm=true. Does not send.",
        Admin,
        false,
        false,
        &["invoice_id", "time_entry_ids"],
        vec![
            ("invoice_id", req("int")),
            ("time_entry_ids", req("ints")),
            ("replace_existing", bool_default(true)),
            ("confirm", bool_default(false)),
        ],
    ));
    list.push(write_tool(
        "update_invoice_items",
        "Replace invoice line items on a draft invoice. Requires confirm=true.",
        Admin,
        true,
        false,
        &["invoice_id", "items"],
        vec![
            ("invoice_id", req("int")),
            ("items", req("objs")),
            ("confirm", bool_default(false)),
        ],
    ));

    list
}

/// The definition of one tool by name.
pub fn find(name: &str) -> Option<ToolDef> {
    all().into_iter().find(|tool| tool.name == name)
}

/// The JSON the MCP client gets in `tools/list`.
pub fn to_mcp(tool: &ToolDef) -> Value {
    let mut out = json!({
        "name": tool.name,
        "description": tool.description,
        "inputSchema": tool.schema,
    });
    let mut annotations = serde_json::Map::new();
    if tool.read_only {
        annotations.insert("readOnlyHint".to_owned(), json!(true));
    } else {
        annotations.insert("destructiveHint".to_owned(), json!(tool.destructive));
    }
    if tool.idempotent {
        annotations.insert("idempotentHint".to_owned(), json!(true));
    }
    if !annotations.is_empty() {
        out["annotations"] = Value::Object(annotations);
    }
    out
}
