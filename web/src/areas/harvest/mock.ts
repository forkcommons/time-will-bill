// The pretend program for this area: used by `npm run dev`, the walk and tests.
import { ok, problem, type MockRoute } from "../../../mock/handle.ts";
import type { ReportView, StatusReply } from "./types/index.ts";

const when = "2026-03-04T10:00:00Z";

function sampleReport(saved: boolean): ReportView {
  return {
    ok: true,
    saved,
    dry_run: !saved,
    created_rows: [
      { kind: "users", count: 2 },
      { kind: "clients", count: 2 },
      { kind: "contacts", count: 2 },
      { kind: "projects", count: 4 },
      { kind: "tasks", count: 4 },
      { kind: "rates", count: 3 },
      { kind: "time_entries", count: 9 },
      { kind: "expense_categories", count: 1 },
      { kind: "expenses", count: 1 },
      { kind: "invoices", count: 3 },
      { kind: "payments", count: 1 },
      { kind: "fees", count: 1 },
    ],
    already_there_rows: [{ kind: "users", count: 1 }],
    skipped_rows: [{ kind: "time_entries", count: 1 }],
    created_users_notice:
      '2 people were created; each must use "forgot password" or get a password from an admin. Email notices are off for new people until they turn them on.',
    hours_rows: [
      { year: "2024", harvest: 1.58, here: 1.58, difference: 0, ok: true },
      { year: "2025", harvest: 32, here: 32, difference: 0, ok: true },
    ],
    hours_ok: true,
    differing_years: [],
    amount_rows: [
      { year: "2024", harvest: 146.3, here: 146.3, difference: 0, ok: true },
      { year: "2025", harvest: 4435, here: 4435, difference: 0, ok: true },
    ],
    amount_ok: true,
    uninvoiced_hours: { file: 28, database: 28, ok: true },
    wrong_rates: [],
    wrong_total: 0,
    rate_difference_count: 0,
    rate_difference_money: 0,
    rate_examples: [],
    invoice_rows_harvest: [
      { currency: "USD", state: "paid", count: 2, total: 706.3, tax: 0, harvest_paid: 706.3, owed: 0 },
      { currency: "USD", state: "open", count: 1, total: 115.5, tax: 15.5, harvest_paid: 0, owed: 115.5 },
    ],
    invoice_rows_here: [
      { currency: "USD", state: "paid", count: 2, total: 706.3, tax: 0, harvest_paid: 706.3, owed: 0 },
      { currency: "USD", state: "open", count: 1, total: 115.5, tax: 15.5, harvest_paid: 0, owed: 115.5 },
    ],
    invoices_ok: true,
    expense_rows_harvest: [{ currency: "USD", count: 1, total: 42.5 }],
    expense_rows_here: [{ currency: "USD", count: 1, total: 42.5 }],
    expenses_ok: true,
    expense_uninvoiced_file: { count: 1, total: 42.5 },
    expense_uninvoiced_here: { count: 1, total: 42.5 },
    expense_uninvoiced_ok: true,
    closed_harvest: { count: 0, owed: 0 },
    closed_here: { count: 0, owed: 0 },
    closed_ok: true,
    receipts_copied: 0,
    receipts_missing: 0,
    retainers_count: 1,
    retainers_note: "Retainer balances must be entered by hand.",
    fee_file: { count: 1, total: 1250 },
    fee_database: { count: 1, total: 1250, unbilled: 1 },
    fees_ok: true,
    different_rows: [],
    warnings: ["Project 'Fixed Fee Sample' has budget_is_monthly in Harvest: the budget starts again each month."],
    not_loaded_rows: [
      { kind: "roles", count: 2 },
      { kind: "pto_balances", count: 2 },
    ],
    not_saved_lines: [],
    running_timers_count: 1,
    harvest_admin_count: 1,
  };
}

const idle = (): StatusReply => ({
  status: "idle",
  state: "idle",
  step: null,
  message: "",
  started: null,
  finished: null,
  pid: null,
  heartbeat: null,
  alive: false,
  stopped: false,
  can_retry: false,
  export_id: null,
  export_folder: null,
  check_ok: false,
  saved: false,
  result_available: false,
  load_ok: false,
  load_unknown: false,
  done: false,
  copy_ready: false,
  can_check: false,
  can_load: false,
  can_retry_files: false,
  has_bill_pdfs: false,
  missing_files: null,
  check_report: null,
  done_report: null,
});

export function mock(): MockRoute[] {
  let status: StatusReply = {
    ...idle(),
    status: "ok",
    state: "ok",
    step: "check",
    message: "Check passed. Nothing is saved yet.",
    started: when,
    finished: when,
    heartbeat: when,
    export_id: "export-demo",
    export_folder: "export-demo",
    check_ok: true,
    result_available: true,
    copy_ready: true,
    can_load: true,
    has_bill_pdfs: true,
    check_report: sampleReport(false),
  };
  const withJob = (extra: Record<string, unknown> = {}) => {
    const running = status.status === "running";
    return ok({ ...status, ok: !running && status.status !== "failed" && status.status !== "stopped", started: true, ...extra });
  };
  return [
    ["GET", "/api/v1/harvest-move-in/status", () => ok(status)],
    ["GET", "/api/harvest-move-in/status", () => ok(status)],
    ["POST", "/api/v1/harvest-move-in/fetch", ({ body }) => {
      const input = (body ?? {}) as { account_id?: string; token?: string };
      if (!input.account_id?.trim() || !input.token?.trim()) {
        return problem(400, "Enter the Account ID and token.", { fields: { account_id: "Enter the Account ID and token." } });
      }
      status = {
        ...status,
        status: "ok",
        state: "ok",
        step: "fetch",
        message: "Copy finished. Run Check next.",
        check_ok: false,
        can_check: true,
        can_load: false,
        check_report: null,
        done_report: null,
        load_ok: false,
        saved: false,
        done: false,
      };
      return withJob();
    }],
    ["POST", "/api/v1/harvest-move-in/check", () => {
      if (!status.copy_ready) return problem(400, "Copy your Harvest data first.");
      status = {
        ...status,
        status: "ok",
        state: "ok",
        step: "check",
        message: "Check passed. Nothing is saved yet.",
        check_ok: true,
        result_available: true,
        can_check: false,
        can_load: true,
        check_report: sampleReport(false),
      };
      return withJob();
    }],
    ["POST", "/api/v1/harvest-move-in/load", () => {
      if (!status.can_load) return problem(400, "Run Check first. Nothing was saved.");
      status = {
        ...status,
        status: "ok",
        state: "ok",
        step: "load",
        message: "Moved in. Check the result below.",
        check_ok: true,
        load_ok: true,
        saved: true,
        done: true,
        result_available: true,
        can_check: false,
        can_load: false,
        check_report: null,
        done_report: sampleReport(true),
      };
      return withJob();
    }],
    ["POST", "/api/v1/harvest-move-in/retry-files", () => {
      status = { ...status, message: "All files are here.", missing_files: null, can_retry_files: false };
      return withJob();
    }],
    ["POST", "/api/v1/harvest-move-in/start-over", () => {
      status = idle();
      return ok({ ...status, ok: true, started: false });
    }],
    ["GET", "/api/v1/harvest-move-in/bill-pdfs.zip", () => ok({})],
  ];
}
