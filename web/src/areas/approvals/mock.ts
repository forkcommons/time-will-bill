// The pretend program for this area: used by `npm run dev`, the walk and tests.
import { ok, paged, problem, type MockRoute } from "../../../mock/handle.ts";
import type {
  ApprovalView,
  BulkItem,
  EntrySummary,
  TimesheetPeriod,
  TimesheetPeriodStatus,
  TimesheetPolicy,
} from "./types/index.ts";

const isoDate = (date: Date) => date.toISOString().slice(0, 10);
const addDays = (date: string, days: number) =>
  isoDate(new Date(Date.parse(`${date}T00:00:00Z`) + days * 86400000));
const mondayOf = (date: string) => {
  const weekday = (new Date(`${date}T00:00:00Z`).getUTCDay() + 6) % 7;
  return addDays(date, -weekday);
};
const today = () => isoDate(new Date());
const nowInstant = () => `${new Date().toISOString().slice(0, 19)}Z`;

const people = [
  { id: 1, username: "sam" },
  { id: 2, username: "ann" },
  { id: 3, username: "bob" },
];

function makePeriod(
  id: number,
  userId: number,
  username: string,
  start: string,
  status: TimesheetPeriodStatus,
  extra: Partial<TimesheetPeriod> = {},
): TimesheetPeriod {
  return {
    id,
    user_id: userId,
    period_type: "weekly",
    period_start: start,
    period_end: addDays(start, 6),
    status,
    is_locked: status === "closed",
    submitted_at: null,
    submitted_by: null,
    approved_at: null,
    approved_by: null,
    secondary_approved_at: null,
    secondary_approved_by: null,
    rejected_at: null,
    rejected_by: null,
    rejection_reason: null,
    closed_at: null,
    closed_by: null,
    close_reason: null,
    created_at: `${start}T08:00:00Z`,
    updated_at: `${start}T08:00:00Z`,
    username,
    ...extra,
  };
}

function entry(
  id: number,
  userId: number,
  workDate: string,
  seconds: number,
  task: string | null,
  notes: string | null,
): EntrySummary {
  return {
    id,
    user_id: userId,
    work_date: workDate,
    start_time: `${workDate}T09:00:00Z`,
    end_time: `${workDate}T${String(9 + Math.floor(seconds / 3600)).padStart(2, "0")}:00:00Z`,
    duration_seconds: seconds,
    billable: true,
    project_id: 1,
    project_name: "Harbour lease",
    client_id: 1,
    client_name: "Example Client",
    task_name: task,
    notes,
  };
}

function makeApproval(
  id: number,
  timeEntry: EntrySummary,
  fields: Partial<ApprovalView> = {},
): ApprovalView {
  return {
    id,
    time_entry_id: timeEntry.id,
    status: "pending",
    requested_by: 2,
    approved_by: null,
    requested_at: "2026-03-03T16:20:00Z",
    approved_at: null,
    rejected_at: null,
    request_comment: null,
    approval_comment: null,
    rejection_reason: null,
    parent_approval_id: null,
    approval_level: 1,
    time_entry: timeEntry,
    requester_username: "ann",
    approver_username: null,
    can_approve: true,
    ...fields,
  };
}

export function mock(): MockRoute[] {
  const current = mondayOf(today());
  const previous = addDays(current, -7);
  const earlier = addDays(current, -14);

  let periods: TimesheetPeriod[] = [
    makePeriod(1, 1, "sam", current, "draft"),
    makePeriod(2, 2, "ann", current, "submitted", {
      submitted_at: `${current}T09:30:00Z`,
      submitted_by: 2,
    }),
    makePeriod(3, 3, "bob", previous, "approved", {
      submitted_at: `${previous}T09:00:00Z`,
      submitted_by: 3,
      approved_at: `${previous}T12:00:00Z`,
      approved_by: 1,
    }),
    makePeriod(4, 2, "ann", previous, "closed", {
      submitted_at: `${previous}T09:15:00Z`,
      submitted_by: 2,
      approved_at: `${previous}T12:30:00Z`,
      approved_by: 1,
      closed_at: `${previous}T18:00:00Z`,
      closed_by: 1,
      close_reason: "Month end",
    }),
    makePeriod(5, 1, "sam", earlier, "rejected", {
      submitted_at: `${earlier}T10:00:00Z`,
      submitted_by: 1,
      rejected_at: `${earlier}T11:00:00Z`,
      rejected_by: 1,
      rejection_reason: "Check the hours on Tuesday.",
    }),
  ];

  const policy: TimesheetPolicy = {
    id: 1,
    default_period_type: "weekly",
    auto_lock_days: 7,
    approver_user_ids: [1, 2],
    enable_multi_level_approval: false,
    require_rejection_comment: true,
    enable_admin_override: true,
    created_at: "2026-01-05T09:00:00Z",
    updated_at: "2026-01-05T09:00:00Z",
  };

  const approvals: ApprovalView[] = [
    makeApproval(1, entry(101, 2, "2026-03-03", 9000, "Review annexes", "Second pass through the annexes"), {
      request_comment: "Please approve the client review hours.",
      can_approve: true,
    }),
    makeApproval(2, entry(102, 2, "2026-03-02", 5400, null, null), {
      status: "approved",
      approved_by: 1,
      approved_at: "2026-03-02T16:00:00Z",
      requested_at: "2026-03-02T15:00:00Z",
      approver_username: "sam",
      can_approve: false,
    }),
    makeApproval(3, entry(103, 1, "2026-03-03", 3600, "Review annexes", null), {
      requested_by: 1,
      requester_username: "sam",
      request_comment: "Waiting for the manager review.",
      can_approve: false,
    }),
  ];

  const findPeriod = (id: string | undefined) => periods.find((p) => p.id === Number(id));
  const findApproval = (id: string | undefined) => approvals.find((a) => a.id === Number(id));

  const approveById = (id: number): BulkItem => {
    const approval = findApproval(String(id));
    if (!approval) {
      return { approval_id: id, success: false, message: "Approval not found", error: "not_found" };
    }
    if (approval.status !== "pending") {
      return { approval_id: id, success: false, message: "Approval is not pending", error: "invalid_status" };
    }
    approval.status = "approved";
    approval.approved_by = 1;
    approval.approved_at = nowInstant();
    approval.approver_username = "sam";
    approval.can_approve = false;
    return { approval_id: id, success: true, message: "Time entry approved", approval };
  };

  const answer = (approval: ApprovalView, message: string) =>
    ok({ success: true, message, approval });

  const updatePolicy = (body: unknown) => {
    const input = (body ?? {}) as Record<string, unknown>;
    if ("default_period_type" in input) {
      const text = String(input.default_period_type ?? "weekly").trim().toLowerCase();
      policy.default_period_type = text || "weekly";
    }
    if ("auto_lock_days" in input) {
      const value = input.auto_lock_days;
      policy.auto_lock_days = value === null || value === "" ? null : Number(value);
    }
    if ("approver_user_ids" in input) {
      policy.approver_user_ids = Array.isArray(input.approver_user_ids)
        ? input.approver_user_ids.map(Number)
        : [];
    }
    if ("enable_multi_level_approval" in input) {
      policy.enable_multi_level_approval = Boolean(input.enable_multi_level_approval);
    }
    if ("require_rejection_comment" in input) {
      policy.require_rejection_comment = Boolean(input.require_rejection_comment);
    }
    if ("enable_admin_override" in input) {
      policy.enable_admin_override = Boolean(input.enable_admin_override);
    }
    policy.updated_at = nowInstant();
    return ok({ message: "Timesheet policy updated", timesheet_policy: policy });
  };

  return [
    ["GET", "/api/v1/approvals/pending", () =>
      ok({ approvals: approvals.filter((a) => a.status === "pending" && a.can_approve) }),
    ],
    ["GET", "/api/v1/approvals/mine", () =>
      ok({ approvals: approvals.filter((a) => a.status === "pending" && a.requested_by === 1) }),
    ],
    ["POST", "/api/v1/approvals/bulk-approve", ({ body }) => {
      const input = (body ?? {}) as { approval_ids?: number[] };
      const ids = Array.isArray(input.approval_ids) ? input.approval_ids : [];
      if (!ids.length) return problem(400, "No approval IDs provided");
      const results = ids.map(approveById);
      const done = results.filter((r) => r.success).length;
      return ok({ success: true, message: `Approved ${done} of ${ids.length} entries`, results });
    }],
    ["POST", "/api/v1/time-entry-approvals/bulk-approve", ({ body }) => {
      const input = (body ?? {}) as { approval_ids?: number[] };
      const ids = Array.isArray(input.approval_ids) ? input.approval_ids : [];
      if (!ids.length) return problem(400, "approval_ids required");
      const results = ids.map(approveById);
      const done = results.filter((r) => r.success).length;
      return ok({ success: true, message: `Approved ${done} of ${ids.length} entries`, results });
    }],
    ["GET", "/api/v1/time-entry-approvals/:id", ({ params }) => {
      const approval = findApproval(params.id);
      if (!approval) return problem(404, "Time entry approval not found", { code: "not_found" });
      return ok({ approval });
    }],
    ["POST", "/api/v1/time-entry-approvals/:id/approve", ({ params, body }) => {
      const approval = findApproval(params.id);
      if (!approval) return problem(400, "Approval not found", { code: "not_found" });
      if (approval.status !== "pending") {
        return problem(400, "Approval is not pending", { code: "invalid_status" });
      }
      const input = (body ?? {}) as { comment?: string | null };
      approval.status = "approved";
      approval.approved_by = 1;
      approval.approved_at = nowInstant();
      approval.approval_comment = input.comment || null;
      approval.approver_username = "sam";
      approval.can_approve = false;
      return answer(approval, "Time entry approved");
    }],
    ["POST", "/api/v1/time-entry-approvals/:id/reject", ({ params, body }) => {
      const approval = findApproval(params.id);
      if (!approval) return problem(400, "Approval not found", { code: "not_found" });
      if (approval.status !== "pending") {
        return problem(400, "Approval is not pending", { code: "invalid_status" });
      }
      const input = (body ?? {}) as { reason?: string; rejection_reason?: string };
      const reason = (input.reason || input.rejection_reason || "").trim();
      if (!reason) return problem(400, "Rejection reason required");
      approval.status = "rejected";
      approval.approved_by = 1;
      approval.rejected_at = nowInstant();
      approval.rejection_reason = reason;
      approval.approver_username = "sam";
      approval.can_approve = false;
      return answer(approval, "Time entry rejected");
    }],
    ["POST", "/api/v1/time-entry-approvals/:id/cancel", ({ params }) => {
      const approval = findApproval(params.id);
      if (!approval) return problem(400, "Approval not found", { code: "not_found" });
      if (approval.requested_by !== 1) {
        return problem(400, "Not authorized to cancel", { code: "unauthorized" });
      }
      if (approval.status !== "pending") {
        return problem(400, "Cannot cancel non-pending approval", { code: "invalid_status" });
      }
      approval.status = "cancelled";
      approval.can_approve = false;
      return answer(approval, "Approval cancelled");
    }],
    ["GET", "/api/v1/timesheet-periods", ({ query }) => {
      const status = query.get("status") ?? "";
      const userId = query.get("user_id") ?? "";
      const start = query.get("start_date") ?? "";
      const end = query.get("end_date") ?? "";
      const filtered = periods.filter(
        (p) =>
          (!status || p.status === status) &&
          (!userId || String(p.user_id) === userId) &&
          (!start || p.period_end >= start) &&
          (!end || p.period_start <= end),
      );
      if (!query.get("sort")) {
        filtered.sort((a, b) => b.period_start.localeCompare(a.period_start) || b.id - a.id);
      }
      const page = paged(filtered, query);
      return ok({ ...page, timesheet_periods: page.items });
    }],
    ["GET", "/api/v1/timesheet-periods/choices", () => ok({ users: people })],
    ["POST", "/api/v1/timesheet-periods", ({ body }) => {
      const input = (body ?? {}) as {
        reference_date?: string | null;
        period_type?: string | null;
        user_id?: number | string | null;
      };
      const target = Number(input.user_id ?? 1) || 1;
      const person = people.find((u) => u.id === target) ?? people[0]!;
      const type = (input.period_type ?? "weekly").trim().toLowerCase() || "weekly";
      const start = mondayOf(input.reference_date || today());
      const existing = periods.find(
        (p) => p.user_id === target && p.period_type === type && p.period_start === start,
      );
      if (existing) return ok({ timesheet_period: existing }, 201);
      const period = makePeriod(Math.max(0, ...periods.map((p) => p.id)) + 1, target, person.username, start, "draft", {
        period_type: type,
        created_at: nowInstant(),
        updated_at: nowInstant(),
      });
      periods = [period, ...periods];
      return ok({ timesheet_period: period }, 201);
    }],
    ["POST", "/api/v1/timesheet-periods/:id/submit", ({ params }) => {
      const period = findPeriod(params.id);
      if (!period) return problem(400, "Timesheet period not found", { code: "not_found" });
      if (period.user_id !== 1) {
        return problem(400, "You can only submit your own period", { code: "unauthorized" });
      }
      if (period.status === "closed") {
        return problem(400, "Closed period cannot be submitted", { code: "invalid_status" });
      }
      period.status = "submitted";
      period.submitted_at = nowInstant();
      period.submitted_by = 1;
      period.updated_at = nowInstant();
      return ok({ message: "Timesheet period submitted", timesheet_period: period });
    }],
    ["POST", "/api/v1/timesheet-periods/:id/approve", ({ params, body }) => {
      const period = findPeriod(params.id);
      if (!period) return problem(400, "Timesheet period not found", { code: "not_found" });
      if (period.status !== "submitted" && period.status !== "rejected") {
        return problem(400, "Only submitted/rejected periods can be approved", { code: "invalid_status" });
      }
      const input = (body ?? {}) as { comment?: string | null };
      period.status = "approved";
      period.approved_by = 1;
      period.approved_at = nowInstant();
      if (input.comment) period.close_reason = input.comment;
      period.updated_at = nowInstant();
      return ok({ message: "Timesheet period approved", timesheet_period: period });
    }],
    ["POST", "/api/v1/timesheet-periods/:id/reject", ({ params, body }) => {
      const period = findPeriod(params.id);
      if (!period) return problem(400, "Timesheet period not found", { code: "not_found" });
      const input = (body ?? {}) as { reason?: string };
      const reason = (input.reason ?? "").trim();
      if (!reason) return problem(400, "reason is required", { fields: { reason: "reason is required" } });
      if (period.status !== "submitted") {
        return problem(400, "Only submitted periods can be rejected", { code: "invalid_status" });
      }
      period.status = "rejected";
      period.rejected_by = 1;
      period.rejected_at = nowInstant();
      period.rejection_reason = reason;
      period.updated_at = nowInstant();
      return ok({ message: "Timesheet period rejected", timesheet_period: period });
    }],
    ["POST", "/api/v1/timesheet-periods/:id/close", ({ params, body }) => {
      const period = findPeriod(params.id);
      if (!period) return problem(400, "Timesheet period not found", { code: "not_found" });
      if (period.status !== "closed") {
        const input = (body ?? {}) as { reason?: string | null };
        period.status = "closed";
        period.is_locked = true;
        period.closed_by = 1;
        period.closed_at = nowInstant();
        if (input.reason) period.close_reason = input.reason;
        period.updated_at = nowInstant();
      }
      return ok({ message: "Timesheet period closed", timesheet_period: period });
    }],
    ["DELETE", "/api/v1/timesheet-periods/:id", ({ params }) => {
      const period = findPeriod(params.id);
      if (!period) return problem(400, "Timesheet period not found", { code: "not_found" });
      if (period.status !== "draft" && period.status !== "rejected") {
        return problem(400, "Only draft or rejected periods can be deleted", { code: "invalid_status" });
      }
      periods = periods.filter((p) => p.id !== period.id);
      return ok({ message: "Timesheet period deleted" });
    }],
    ["GET", "/api/v1/timesheet-policy", () =>
      policy.approver_user_ids.includes(1)
        ? ok({ timesheet_policy: policy })
        : problem(403, "Access denied"),
    ],
    ["PUT", "/api/v1/timesheet-policy", ({ body }) => updatePolicy(body)],
    ["PATCH", "/api/v1/timesheet-policy", ({ body }) => updatePolicy(body)],
  ];
}
