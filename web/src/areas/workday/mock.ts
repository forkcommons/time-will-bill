import { ok, problem, type MockRoute } from "../../../mock/handle.ts";
import type {
  AdminViolationList,
  AttendanceBreak,
  ComplianceSettings,
  ComplianceStatus,
  Correction,
  CorrectionView,
  Day,
  HistoryDay,
  HistoryPage,
  Session,
  Violation,
  ViolationList,
  Widget,
  WorkPeriod,
} from "./types/index.ts";

const iso = (offsetSeconds: number) => new Date(Date.now() + offsetSeconds * 1000).toISOString().replace(/\.\d+Z$/, "Z");
const day = (offset: number) => new Date(Date.now() + offset * 86400000).toISOString().slice(0, 10);

function formatDuration(seconds: number): string {
  const s = Math.max(0, Math.floor(seconds));
  const hours = Math.floor(s / 3600);
  const minutes = Math.floor((s % 3600) / 60);
  const secs = s % 60;
  if (hours > 0) return `${hours}h ${minutes}m`;
  if (minutes > 0) return `${minutes}m ${secs}s`;
  return `${secs}s`;
}

function makeSession(id: number, start: string, end: string | null, notes: string | null = null, extra: Partial<Session> = {}): Session {
  const startUnix = Date.parse(start);
  const endUnix = end ? Date.parse(end) : Date.now();
  const duration = end ? Math.max(0, Math.floor((endUnix - startUnix) / 1000)) : null;
  const current = end ? (duration ?? 0) : Math.max(0, Math.floor((Date.now() - startUnix) / 1000));
  return {
    id,
    user_id: 1,
    start_time: start,
    end_time: end,
    duration_seconds: duration,
    duration_formatted: formatDuration(end ? (duration ?? 0) : current),
    current_duration_seconds: current,
    notes,
    auto_closed: false,
    auto_close_confirmed_at: null,
    source: "manual",
    is_active: end === null,
    latitude: null,
    longitude: null,
    accuracy_m: null,
    geofence_id: null,
    geofence_status: null,
    ...extra,
  };
}

function makePeriod(id: number, dayId: number, start: string, end: string | null, notes: string | null = null): WorkPeriod {
  return {
    id,
    attendance_day_id: dayId,
    user_id: 1,
    start_time: start,
    end_time: end,
    duration_seconds: end ? Math.max(0, Math.floor((Date.parse(end) - Date.parse(start)) / 1000)) : 0,
    source: "manual",
    auto_closed: false,
    notes,
    is_active: end === null,
    workday_session_id: null,
  };
}

const compliance: ComplianceSettings = {
  enabled: true,
  jurisdiction_preset: "custom",
  standard_daily_hours: 8,
  standard_weekly_hours: 38,
  break_after_hours: 6,
  min_break_minutes: 15,
  min_daily_rest_hours: 11,
  retention_years: 10,
  require_workday_registration: false,
  royal_decree_config: null,
};

export function mock(): MockRoute[] {
  let nextSessionId = 11;
  let active: Session | null = makeSession(10, iso(-7200), null);
  let breakActive: AttendanceBreak | null = null;
  let nextCorrectionId = 2;

  const todayPeriods: WorkPeriod[] = [];
  const todayBreaks: AttendanceBreak[] = [
    {
      id: 1,
      attendance_day_id: 1,
      work_period_id: 1,
      user_id: 1,
      start_time: iso(-5400),
      end_time: iso(-3600),
      duration_seconds: 1800,
      break_type: "rest",
      is_auto_break: false,
      is_active: false,
    },
  ];
  const yesterday = day(-1);
  const dayBefore = day(-2);
  const records: HistoryDay[] = [
    {
      id: 1,
      work_date: day(0),
      status: "present",
      leave_type_name: null,
      is_locked: false,
      locked_at: null,
      total_work_seconds: 7200,
      total_work_hours: 2,
      total_break_seconds: 1800,
      total_break_hours: 0.5,
      compliance_notes: null,
      work_periods: todayPeriods,
      breaks: todayBreaks,
      warnings: [],
    },
    {
      id: 2,
      work_date: yesterday,
      status: "present",
      leave_type_name: null,
      is_locked: false,
      locked_at: null,
      total_work_seconds: 11 * 3600,
      total_work_hours: 11,
      total_break_seconds: 0,
      total_break_hours: 0,
      compliance_notes: null,
      work_periods: [makePeriod(2, 2, `${yesterday}T08:00:00Z`, `${yesterday}T19:00:00Z`)],
      breaks: [],
      warnings: [
        { type: "daily_hours_exceeded", message: "Worked 11.00h exceeds standard 8.0h", actual: 11, limit: 8, actual_break_minutes: null, required_minutes: null },
        { type: "break_required", message: "Break of at least 15 min required after 6.0h work", actual: null, limit: null, actual_break_minutes: 0, required_minutes: 15 },
      ],
    },
    {
      id: 3,
      work_date: dayBefore,
      status: "absent",
      leave_type_name: "Vacation",
      is_locked: true,
      locked_at: `${dayBefore}T18:00:00Z`,
      total_work_seconds: 0,
      total_work_hours: 0,
      total_break_seconds: 0,
      total_break_hours: 0,
      compliance_notes: null,
      work_periods: [],
      breaks: [],
      warnings: [],
    },
  ];

  const correctionView = (correction: Correction, workDate: string | null, requester: string, username: string): CorrectionView => {
    const values = (correction.corrected_values ?? {}) as { start_time?: string | null; end_time?: string | null; notes?: string | null; status?: string | null; compliance_notes?: string | null };
    return {
      id: correction.id,
      attendance_day_id: correction.attendance_day_id,
      entity_type: correction.entity_type,
      entity_id: correction.entity_id,
      original_values: correction.original_values,
      corrected_values: correction.corrected_values,
      reason: correction.reason,
      status: correction.status,
      requested_by: correction.requested_by,
      reviewed_by: correction.reviewed_by,
      reviewed_at: correction.reviewed_at,
      review_comment: correction.review_comment,
      applied_at: correction.applied_at,
      created_at: correction.created_at,
      work_date: workDate,
      requester_name: requester,
      requester_username: username,
      change_summary: {
        start_time: values.start_time ?? null,
        end_time: values.end_time ?? null,
        notes: values.notes ?? null,
        status: values.status ?? null,
        compliance_notes: values.compliance_notes ?? null,
      },
    };
  };

  const firstCorrection: Correction = {
    id: 1,
    attendance_day_id: 2,
    entity_type: "AddWorkPeriod",
    entity_id: 0,
    original_values: {},
    corrected_values: { start_time: `${yesterday}T09:00:00Z`, end_time: null, notes: "Forgot to clock in" },
    reason: "Forgot to press Start Workday",
    status: "pending",
    requested_by: 1,
    reviewed_by: null,
    reviewed_at: null,
    review_comment: null,
    applied_at: null,
    created_at: iso(-3600),
  };
  let myCorrections: CorrectionView[] = [correctionView(firstCorrection, yesterday, "Sam Example", "sam")];
  let pendingCorrections: CorrectionView[] = [correctionView(firstCorrection, yesterday, "Sam Example", "sam")];

  const violations: Violation[] = [
    {
      id: 1,
      user_id: 1,
      user_name: "Sam Example",
      username: "sam",
      period_type: "daily",
      period_start: day(0),
      period_end: day(0),
      limit_hours: 10,
      actual_hours: 11,
      hours_over: 1,
      status: "pending",
      justification: null,
      justification_submitted_at: null,
      acknowledged_by_user_id: null,
      acknowledged_at: null,
      notified_at: iso(-1800),
      created_at: iso(-1800),
      updated_at: iso(-1800),
    },
    {
      id: 2,
      user_id: 1,
      user_name: "Sam Example",
      username: "sam",
      period_type: "weekly",
      period_start: day(-4),
      period_end: day(0),
      limit_hours: 48,
      actual_hours: 52,
      hours_over: 4,
      status: "submitted",
      justification: "Client release night",
      justification_submitted_at: iso(-600),
      acknowledged_by_user_id: null,
      acknowledged_at: null,
      notified_at: iso(-3600),
      created_at: iso(-3600),
      updated_at: iso(-600),
    },
    {
      id: 3,
      user_id: 1,
      user_name: "Sam Example",
      username: "sam",
      period_type: "daily",
      period_start: dayBefore,
      period_end: dayBefore,
      limit_hours: 10,
      actual_hours: 12,
      hours_over: 2,
      status: "acknowledged",
      justification: "Stock count",
      justification_submitted_at: `${dayBefore}T20:00:00Z`,
      acknowledged_by_user_id: 1,
      acknowledged_at: `${dayBefore}T21:00:00Z`,
      notified_at: `${dayBefore}T19:30:00Z`,
      created_at: `${dayBefore}T19:30:00Z`,
      updated_at: `${dayBefore}T21:00:00Z`,
    },
  ];

  const todayDay = (): Day => ({
    id: 1,
    user_id: 1,
    work_date: day(0),
    status: "present",
    time_off_request_id: null,
    leave_type_id: null,
    leave_type_name: null,
    total_work_seconds: active ? 7200 : 0,
    total_break_seconds: breakActive ? 1800 : 0,
    total_work_hours: active ? 2 : 0,
    total_break_hours: breakActive ? 0.5 : 0,
    locked_at: null,
    locked_by: null,
    is_locked: false,
    timesheet_period_id: null,
    compliance_notes: null,
    created_at: iso(-7200),
    updated_at: iso(0),
    work_periods: active ? [makePeriod(1, 1, active.start_time, null)] : [],
    breaks: breakActive ? [breakActive] : todayBreaks,
  });

  const widgetOf = (): Widget => ({
    work_active: active !== null,
    break_active: breakActive !== null,
    active_session: active,
    work_period: active ? makePeriod(1, 1, active.start_time, null) : null,
    workday_today_hours: active ? 2 : 0,
    today_hours: 1.5,
    overnight_open_workday: false,
    suggested_leave_time: null,
    auto_closed_session: null,
    auto_closed_suggested_leave_time: null,
    auto_closed_max_leave_time: null,
  });

  const complianceOf = (): ComplianceStatus => ({
    work_active: active !== null,
    break_active: breakActive !== null,
    work_period: active ? makePeriod(1, 1, active.start_time, null) : null,
    break: breakActive,
    today: todayDay(),
    legacy_session: active,
    active: active !== null,
    session: active ? makePeriod(1, 1, active.start_time, null) : null,
  });

  const settings = {
    smart_notify_break_reminder: false,
    smart_notify_break_interval_minutes: 60,
    smart_notify_missed_clock_in: false,
    smart_notify_missed_clock_in_at: "",
    notification_missed_clock_in: false,
  };
  const breakSettings = {
    break_after_hours_1: 6,
    break_minutes_1: 30,
    break_after_hours_2: 9,
    break_minutes_2: 45,
  };

  return [
    ["GET", "/api/v1/settings/workday", () => ok(settings)],
    ["PUT", "/api/v1/settings/workday", ({ body }) => {
      Object.assign(settings, body as Record<string, unknown>);
      return ok(settings);
    }],
    ["GET", "/api/v1/settings/workday_breaks", () => ok(breakSettings)],
    ["PUT", "/api/v1/settings/workday_breaks", ({ body }) => {
      Object.assign(breakSettings, body as Record<string, unknown>);
      return ok(breakSettings);
    }],
    ["GET", "/api/v1/workday/widget", () => ok(widgetOf())],
    ["GET", "/api/v1/workday/compliance", () => ok(complianceOf())],
    ["GET", "/api/v1/workday/status", () => ok({ success: true, data: { active: active !== null, session: active } })],
    ["POST", "/api/v1/workday/start", ({ body }) => {
      if (active) return problem(400, "You already have an active workday session. End it before starting a new one.", { code: "workday_already_active" });
      const notes = (body as { notes?: string }).notes?.trim() || null;
      active = makeSession(nextSessionId++, iso(0), null, notes);
      return ok({ success: true, message: "Workday started", data: { session: active } });
    }],
    ["POST", "/api/v1/workday/end", ({ body }) => {
      if (!active) return problem(400, "No active workday session", { code: "no_active_workday" });
      const notes = (body as { notes?: string }).notes?.trim();
      const ended = makeSession(active.id, active.start_time, iso(0), notes ? (active.notes ? `${active.notes}\n${notes}` : notes) : active.notes);
      active = null;
      breakActive = null;
      return ok({ success: true, message: "Workday ended", data: { session: ended } });
    }],
    ["POST", "/api/v1/workday/break/start", ({ body }) => {
      if (!active) return problem(400, "Start work before taking a break", { code: "no_active_workday" });
      if (breakActive) return problem(400, "Break already in progress", { code: "break_already_active" });
      const breakType = (body as { break_type?: string }).break_type || "rest";
      breakActive = {
        id: 20,
        attendance_day_id: 1,
        work_period_id: 1,
        user_id: 1,
        start_time: iso(0),
        end_time: null,
        duration_seconds: null,
        break_type: breakType,
        is_auto_break: false,
        is_active: true,
      };
      return ok({ success: true, message: "Break started", break: breakActive });
    }],
    ["POST", "/api/v1/workday/break/end", () => {
      if (!breakActive) return problem(400, "No active break", { code: "no_active_break" });
      const ended: AttendanceBreak = { ...breakActive, end_time: iso(0), duration_seconds: Math.max(0, Math.floor((Date.now() - Date.parse(breakActive.start_time)) / 1000)), is_active: false };
      breakActive = null;
      return ok({ success: true, message: "Break ended", break: ended });
    }],
    ["GET", "/api/v1/workday/history", ({ query }) => {
      const page = Math.max(1, Number(query.get("page")) || 1);
      const reply: HistoryPage = {
        records,
        total: records.length,
        page,
        per_page: 20,
        pages: Math.max(1, Math.ceil(records.length / 20)),
        has_prev: page > 1,
        has_next: page < Math.max(1, Math.ceil(records.length / 20)),
        prev_num: page > 1 ? page - 1 : null,
        next_num: page < Math.max(1, Math.ceil(records.length / 20)) ? page + 1 : null,
        days: Number(query.get("days")) || 30,
        my_corrections: myCorrections,
        compliance,
      };
      return ok(reply);
    }],
    ["POST", "/api/v1/workday/corrections/request", ({ body }) => {
      const input = body as { entity_type?: string; work_date?: string; start_time?: string; end_time?: string | null; notes?: string | null; reason?: string; attendance_day_id?: number; entity_id?: number };
      const reason = (input.reason ?? "").trim();
      if (!reason) return problem(400, "A reason is required for corrections", { code: "validation_error" });
      const correction: Correction = {
        id: nextCorrectionId++,
        attendance_day_id: input.attendance_day_id ?? 1,
        entity_type: input.entity_type ?? "AddWorkPeriod",
        entity_id: input.entity_id ?? 0,
        original_values: {},
        corrected_values: {
          start_time: input.start_time ?? null,
          end_time: input.end_time ?? null,
          notes: input.notes ?? null,
        },
        reason,
        status: "pending",
        requested_by: 1,
        reviewed_by: null,
        reviewed_at: null,
        review_comment: null,
        applied_at: null,
        created_at: iso(0),
      };
      const view = correctionView(correction, input.work_date ?? day(0), "Sam Example", "sam");
      myCorrections = [view, ...myCorrections];
      pendingCorrections = [view, ...pendingCorrections];
      return ok({ success: true, message: "Correction request submitted for review", correction });
    }],
    ["GET", "/api/v1/workday/corrections", () => ok({ items: pendingCorrections, total: pendingCorrections.length })],
    ["POST", "/api/v1/workday/corrections/:id/review", ({ params, body }) => {
      const input = body as { approve?: unknown; reject?: unknown; action?: string; review_comment?: string | null };
      const approve = Boolean(input.approve) || input.action === "approve";
      const reject = Boolean(input.reject) || input.action === "reject";
      if (approve === reject) return problem(400, "Please choose Approve or Reject", { code: "validation_error" });
      const found = pendingCorrections.find((c) => c.id === Number(params.id));
      if (!found) return problem(404, "Correction not found", { code: "not_found" });
      pendingCorrections = pendingCorrections.filter((c) => c.id !== found.id);
      const status = approve ? "applied" : "rejected";
      const reply: Correction = {
        id: found.id,
        attendance_day_id: found.attendance_day_id,
        entity_type: found.entity_type,
        entity_id: found.entity_id,
        original_values: found.original_values,
        corrected_values: found.corrected_values,
        reason: found.reason,
        status,
        requested_by: found.requested_by,
        reviewed_by: 1,
        reviewed_at: iso(0),
        review_comment: input.review_comment ?? null,
        applied_at: approve ? iso(0) : null,
        created_at: found.created_at,
      };
      myCorrections = myCorrections.map((c) => (c.id === found.id ? { ...c, status, reviewed_by: 1, reviewed_at: reply.reviewed_at, review_comment: reply.review_comment, applied_at: reply.applied_at } : c));
      return ok({ success: true, message: approve ? "Correction approved and applied" : "Correction rejected", applied: approve, correction: reply });
    }],
    ["POST", "/api/v1/workday/auto-closed/:id/resolve", ({ params, body }) => {
      const input = body as { keep?: boolean; end_time?: string };
      const session = makeSession(Number(params.id), iso(-86400 * 2), input.end_time ?? iso(-86400), null, { auto_closed: true, auto_close_confirmed_at: iso(0) });
      return ok({ success: true, message: input.keep ? "Recorded time accepted" : "Leave time corrected", data: { session, applied: true, pending_review: false, already_resolved: false } });
    }],
    ["GET", "/api/v1/workday/violations", () => {
      const items = violations.filter((v) => v.status === "pending" || v.status === "submitted");
      const reply: ViolationList = { items, total: items.length };
      return ok(reply);
    }],
    ["GET", "/api/v1/workday/violations/:id", ({ params }) => {
      const found = violations.find((v) => v.id === Number(params.id));
      return found ? ok(found) : problem(404, "Violation not found", { code: "not_found" });
    }],
    ["POST", "/api/v1/workday/violations/:id/justify", ({ params, body }) => {
      const found = violations.find((v) => v.id === Number(params.id));
      if (!found) return problem(404, "Violation not found", { code: "not_found" });
      const text = ((body as { justification?: string }).justification ?? "").trim();
      if (!text) return problem(400, "Justification is required", { code: "validation_error", fields: { justification: "Justification is required" } });
      found.justification = text;
      found.justification_submitted_at = iso(0);
      found.status = "submitted";
      found.updated_at = iso(0);
      return ok({ success: true, message: "Justification submitted", violation: found });
    }],
    ["GET", "/api/v1/workday/admin/violations", ({ query }) => {
      const status = query.get("status") || "submitted";
      const items = status === "all" ? violations : violations.filter((v) => v.status === status);
      const reply: AdminViolationList = { items, total: items.length, status };
      return ok(reply);
    }],
    ["POST", "/api/v1/workday/admin/violations/:id/acknowledge", ({ params }) => {
      const found = violations.find((v) => v.id === Number(params.id));
      if (!found) return problem(404, "Violation not found", { code: "not_found" });
      found.status = "acknowledged";
      found.acknowledged_by_user_id = 1;
      found.acknowledged_at = iso(0);
      found.updated_at = iso(0);
      return ok({ success: true, message: "Violation acknowledged", violation: found });
    }],
  ];
}
