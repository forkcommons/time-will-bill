// The pretend program for this area: used by `npm run dev`, the walk and tests.
import { ok, paged, problem, type MockRoute } from "../../../mock/handle.ts";
import type { ExportRecord, FieldInfo, ImportRecord, LoadReply, TypeInfo } from "./types/index.ts";

const now = () => new Date().toISOString().slice(0, 19) + "Z";
const later = (days: number) => new Date(Date.now() + days * 86400000).toISOString().slice(0, 19) + "Z";

const field = (key: string, label: string, required = false, kind = "text"): FieldInfo => ({ key, label, required, kind });

const TYPES: TypeInfo[] = [
  {
    key: "clients",
    label: "Clients",
    fields: [field("name", "Name", true), field("description", "Description"), field("email", "Email"), field("phone", "Phone"), field("address", "Address"), field("default_hourly_rate", "Default hourly rate", false, "dec"), field("status", "Status")],
  },
  {
    key: "projects",
    label: "Projects",
    fields: [field("name", "Name", true), field("client_name", "Client", true), field("description", "Description"), field("hourly_rate", "Hourly rate", false, "dec"), field("status", "Status")],
  },
  {
    key: "tasks",
    label: "Tasks",
    fields: [field("name", "Name", true), field("project_name", "Project", true), field("description", "Description"), field("status", "Status"), field("priority", "Priority"), field("due_date", "Due date", false, "date")],
  },
  {
    key: "people",
    label: "People",
    fields: [field("username", "Username", true), field("email", "Email"), field("full_name", "Full name"), field("role", "Role"), field("active", "Active", false, "bool")],
  },
  {
    key: "hours",
    label: "Time entries",
    fields: [field("user", "Person"), field("project_name", "Project", true), field("client_name", "Client"), field("task_name", "Task"), field("start_time", "Start", true, "datetime"), field("end_time", "End", false, "datetime"), field("duration_hours", "Duration (hours)", false, "dec"), field("notes", "Notes"), field("tags", "Tags"), field("billable", "Billable", false, "bool")],
  },
  {
    key: "expenses",
    label: "Expenses",
    fields: [field("user", "Person"), field("title", "Title", true), field("category", "Category", true), field("amount", "Amount", true, "dec"), field("currency_code", "Currency"), field("expense_date", "Date", false, "date"), field("description", "Description"), field("notes", "Notes")],
  },
];

export function mock(): MockRoute[] {
  let nextExport = 3;
  let nextImport = 3;
  let exports: ExportRecord[] = [
    {
      id: 1, user_id: 1, user: "admin", export_type: "gdpr", export_format: "json", file_path: "exports/a.json",
      file_size: 2048, status: "completed", filters: {}, record_count: 14, error_message: null,
      created_at: now(), completed_at: now(), expires_at: later(7), is_expired: false, download_url: "/api/v1/exports/1/download",
    },
    {
      id: 2, user_id: 1, user: "admin", export_type: "filtered", export_format: "csv", file_path: null,
      file_size: null, status: "failed", filters: { include_time_entries: true }, record_count: 0,
      error_message: "Export failed. Please try again.", created_at: now(), completed_at: now(), expires_at: null,
      is_expired: false, download_url: null,
    },
  ];
  let imports: ImportRecord[] = [
    {
      id: 1, user_id: 1, user: "admin", import_type: "csv_clients", source_file: "clients.csv", status: "completed",
      total_records: 2, successful_records: 2, failed_records: 0, error_log: [], import_summary: { total: 2, successful: 2 },
      started_at: now(), completed_at: now(), undone_at: null, can_undo: true,
    },
    {
      id: 2, user_id: 1, user: "admin", import_type: "toggl", source_file: "Toggl Workspace 42", status: "partial",
      total_records: 3, successful_records: 2, failed_records: 1, error_log: [{ error: "Entry 3: import failed" }],
      import_summary: { total: 3, successful: 2, failed: 1 }, started_at: now(), completed_at: now(), undone_at: null, can_undo: false,
    },
  ];
  const addExport = (export_type: string, export_format: string, filters: ExportRecord["filters"]) => {
    const id = nextExport++;
    const record: ExportRecord = {
      id, user_id: 1, user: "admin", export_type, export_format, file_path: `exports/${id}.${export_format}`,
      file_size: 1024, status: "completed", filters, record_count: 5, error_message: null,
      created_at: now(), completed_at: now(), expires_at: later(7), is_expired: false, download_url: `/api/v1/exports/${id}/download`,
    };
    exports = [record, ...exports];
    return ok({ success: true, export_id: id, filename: `${export_type}_export_${id}.${export_format}`, download_url: record.download_url });
  };
  const addImport = (import_type: string, source_file: string | null): ImportRecord => {
    const id = nextImport++;
    const record: ImportRecord = {
      id, user_id: 1, user: "admin", import_type, source_file, status: "completed",
      total_records: 2, successful_records: 2, failed_records: 0, error_log: [], import_summary: { total: 2, successful: 2 },
      started_at: now(), completed_at: now(), undone_at: null, can_undo: true,
    };
    imports = [record, ...imports];
    return record;
  };
  return [
    ["GET", "/api/v1/exports/history", ({ query }) => ok({ ...paged(exports, query), exports: paged(exports, query).items })],
    ["GET", "/api/v1/imports/history", ({ query }) => ok({ ...paged(imports, query), imports: paged(imports, query).items })],
    ["POST", "/api/v1/exports/gdpr", ({ body }) => addExport("gdpr", String((body as { format?: string } | null)?.format ?? "json"), {})],
    ["POST", "/api/v1/exports/filtered", ({ body }) => {
      const input = (body ?? {}) as { format?: string; filters?: unknown };
      return addExport("filtered", String(input.format ?? "json"), (input.filters ?? {}) as ExportRecord["filters"]);
    }],
    ["POST", "/api/v1/imports/toggl", () => {
      const record = addImport("toggl", "Toggl Workspace 42");
      return ok({ success: true, import_id: record.id, summary: { total: 2, successful: 2, failed: 0, skipped: 0, errors: [] }, record });
    }],
    ["POST", "/api/v1/imports/wizard/inspect", () => {
      const columns = ["name", "email", "phone"];
      return ok({
        upload_id: "mock-upload",
        file_name: "clients.csv",
        row_count: 2,
        columns,
        sample: [["Good Client", "good@example.test", "+1000000000"]],
        import_type: "clients",
        types: TYPES,
        fields: TYPES[0]!.fields,
        mapping: { name_column: 0, email_column: 1, phone_column: 2, description_column: null },
      });
    }],
    ["POST", "/api/v1/imports/wizard/preview", ({ body }) => {
      const input = (body ?? {}) as { upload_id?: string; import_type?: string };
      return ok({
        upload_id: input.upload_id ?? "mock-upload",
        import_type: input.import_type ?? "clients",
        total: 2,
        valid: 1,
        invalid: 1,
        skipped: 0,
        rows: [
          { row_number: 1, ok: true, skipped: false, errors: [], data: { name: "Good Client", email: "good@example.test", phone: "+1000000000" } },
          { row_number: 2, ok: false, skipped: false, errors: ["Email is not a valid e-mail address"], data: null },
        ],
        truncated: false,
      });
    }],
    ["POST", "/api/v1/imports/wizard/load", ({ body }) => {
      const input = (body ?? {}) as { import_type?: string };
      const record = addImport(input.import_type ?? "clients", "upload.csv");
      const reply: LoadReply = {
        success: true,
        import_id: record.id,
        summary: { total: 2, successful: 1, failed: 1, skipped: 0, errors: ["Row 2: Email is not a valid e-mail address"] },
        record: { ...record, status: "partial", successful_records: 1, failed_records: 1 },
      };
      return ok(reply);
    }],
    ["POST", "/api/v1/imports/:id/undo", ({ params }) => {
      const record = imports.find((row) => row.id === Number(params.id));
      if (!record) return problem(404, "Import not found");
      record.undone_at = now();
      record.can_undo = false;
      return ok(record);
    }],
  ];
}
