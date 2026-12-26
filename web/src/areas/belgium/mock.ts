// The pretend program for this area: used by `npm run dev`, the walk and tests.
import { ok, problem, type MockRoute } from "../../../mock/handle.ts";
import type {
  AuditEvent,
  BelgiumRow,
  ComplianceOverview,
  Geofence,
  LaborRow,
  Preset,
  SlackStatus,
} from "./types/index.ts";

const iso = (offsetSeconds: number) => new Date(Date.now() + offsetSeconds * 1000).toISOString().replace(/\.\d+Z$/, "Z");
const day = (offset: number) => new Date(Date.now() + offset * 86400000).toISOString().slice(0, 10);
const monday = () => -((new Date().getUTCDay() + 6) % 7);

const presets: Preset[] = [
  {
    id: "belgium-attendance",
    name: "Belgium attendance (inspector)",
    description: "Daily attendance periods, breaks, rest, and overtime for Belgian labor inspection.",
    kind: "attendance",
    default_weekly_threshold: null,
    settings_key: null,
  },
  {
    id: "eu-wtd",
    name: "EU Working Time Directive",
    description: "Weekly hours vs EU WTD threshold (default 48h); flags weeks over the limit.",
    kind: "weekly_hours",
    default_weekly_threshold: 48,
    settings_key: "weekly_hour_limit",
  },
  {
    id: "us-flsa",
    name: "US FLSA overtime",
    description: "Weekly hours with FLSA overtime (>40h/week by default).",
    kind: "weekly_hours",
    default_weekly_threshold: 40,
    settings_key: "compliance_standard_weekly_hours",
  },
];

export function mock(): MockRoute[] {
  let geofences: Geofence[] = [
    {
      id: 1,
      name: "Main depot",
      lat: 50.8503,
      lng: 4.3517,
      radius_m: 120,
      address: "Dock 1, Brussels",
      project_id: null,
      project_name: null,
      is_active: true,
      policy: "warn",
    },
    {
      id: 2,
      name: "North yard",
      lat: 51.2194,
      lng: 4.4025,
      radius_m: 80,
      address: "Gate 3, Antwerp",
      project_id: 1,
      project_name: "Harbour lease",
      is_active: false,
      policy: "block",
    },
  ];
  let nextFenceId = 3;

  const attendanceRows = (): BelgiumRow[] => [
    {
      user_id: 1,
      username: "ann",
      display_name: "Ann Example",
      work_date: day(-1),
      status: "present",
      absence_type: "",
      time_off_request_id: null,
      work_period_starts: `${day(-1)}T08:00:00Z`,
      work_period_ends: `${day(-1)}T16:30:00Z`,
      break_starts: `${day(-1)}T12:00:00Z`,
      break_ends: `${day(-1)}T12:30:00Z`,
      net_work_hours: 8.5,
      break_hours: 0.5,
      daily_rest_hours: 15.5,
      standard_daily_hours: 8,
      overtime_hours: 0.5,
      correction_count: 1,
      last_correction_reason: "Forgot to press Start Workday",
      locked: "no",
      locked_at: "",
      has_other_employers: "no",
      other_employers_note: "",
      royal_decree_config_version: "pending-2026",
    },
    {
      user_id: 2,
      username: "bob",
      display_name: "Bob Example",
      work_date: day(0),
      status: "holiday",
      absence_type: "Public holiday",
      time_off_request_id: null,
      work_period_starts: "",
      work_period_ends: "",
      break_starts: "",
      break_ends: "",
      net_work_hours: 0,
      break_hours: 0,
      daily_rest_hours: null,
      standard_daily_hours: 8,
      overtime_hours: 0,
      correction_count: 0,
      last_correction_reason: "",
      locked: "no",
      locked_at: "",
      has_other_employers: "yes",
      other_employers_note: "Two days a week at the school",
      royal_decree_config_version: "pending-2026",
    },
  ];

  const laborRows = (presetId: string, query: URLSearchParams): LaborRow[] => {
    const threshold =
      Number(query.get("weekly_threshold")) || (presetId === "us-flsa" ? 40 : 48);
    const start = day(monday());
    const all: LaborRow[] = [
      {
        user_id: 1,
        username: "ann",
        display_name: "Ann Example",
        week_year: new Date(`${start}T00:00:00Z`).getUTCFullYear(),
        week_number: Math.ceil(((Date.parse(`${start}T00:00:00Z`) - Date.UTC(new Date(`${start}T00:00:00Z`).getUTCFullYear(), 0, 1)) / 86400000 + 1) / 7),
        week_start: start,
        week_end: day(monday() + 6),
        total_hours: 50,
        weekly_threshold: threshold,
        overtime_hours: Math.max(0, Math.round((50 - threshold) * 100) / 100),
        over_limit: 50 > threshold ? "yes" : "no",
        earning_code: 50 > threshold ? (presetId === "us-flsa" ? "OT" : "OVER_LIMIT") : "REG",
        regular_hours: Math.min(50, threshold),
      },
      {
        user_id: 2,
        username: "bob",
        display_name: "Bob Example",
        week_year: new Date(`${start}T00:00:00Z`).getUTCFullYear(),
        week_number: 10,
        week_start: start,
        week_end: day(monday() + 6),
        total_hours: 32,
        weekly_threshold: threshold,
        overtime_hours: Math.max(0, Math.round((32 - threshold) * 100) / 100),
        over_limit: 32 > threshold ? "yes" : "no",
        earning_code: 32 > threshold ? (presetId === "us-flsa" ? "OT" : "OVER_LIMIT") : "REG",
        regular_hours: Math.min(32, threshold),
      },
    ];
    const overages = query.get("overages_only") === "true";
    const user = Number(query.get("user_id")) || 0;
    return all.filter((row) => (!overages || row.overtime_hours > 0) && (!user || row.user_id === user));
  };

  const auditEvents: AuditEvent[] = [
    {
      id: 1,
      created_at: iso(-3600),
      user_id: 1,
      action: "created",
      entity_type: "attendance_correction",
      entity_id: 12,
      entity_name: "Forgot to press Start Workday",
      change_description: "Created attendance correction",
      reason: "Forgot to press Start Workday",
    },
    {
      id: 2,
      created_at: iso(-7200),
      user_id: 1,
      action: "updated",
      entity_type: "workday_session",
      entity_id: 8,
      entity_name: "8h 30m",
      change_description: "Fixed the leave time",
      reason: "Corrected leave time",
    },
  ];

  const lockedPeriods = [
    {
      id: 1,
      user_id: 1,
      username: "ann",
      period_type: "weekly",
      period_start: day(-14),
      period_end: day(-8),
      status: "closed",
      closed_at: iso(-86400),
      closed_by: 1,
      close_reason: "Month end",
    },
  ];

  let overview: ComplianceOverview = {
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
    royal_decree: { version: "pending-2026", effective_date: "2027-01-01", export_columns_extra: [] },
    belgium_preset: {
      compliance_jurisdiction_preset: "belgium",
      compliance_standard_daily_hours: 8,
      compliance_standard_weekly_hours: 38,
      compliance_break_after_hours: 6,
      compliance_min_break_minutes: 15,
      compliance_min_daily_rest_hours: 11,
      compliance_attendance_retention_years: 10,
      compliance_require_workday_registration: true,
      hour_limits_enabled: true,
      daily_hour_limit: 10,
      weekly_hour_limit: 48,
    },
  };

  let settingsPage: Record<string, unknown> = {
    overwork_notes: true,
    compliance_royal_decree_config: "",
  };

  let slack: SlackStatus = {
    ok: true,
    connected: false,
    attendance_channel_id: "C_ATTEND",
    has_signing_secret: true,
    attendance_url: "http://time.example.test/api/integrations/slack/attendance",
  };

  const findFence = (id: string | undefined) => geofences.find((g) => g.id === Number(id));
  const fenceBody = (body: unknown, base?: Geofence): Geofence => {
    const input = body as Record<string, unknown>;
    const value = (key: keyof Geofence) => input[key] ?? (base ? base[key] : undefined);
    const projectId = input.project_id !== undefined ? Number(input.project_id) || null : (base?.project_id ?? null);
    const projectName =
      projectId === null ? null : projectId === 1 ? "Harbour lease" : base?.project_name ?? null;
    return {
      id: base?.id ?? nextFenceId++,
      name: String(value("name") ?? ""),
      lat: Number(value("lat") ?? 0),
      lng: Number(value("lng") ?? 0),
      radius_m: Number(value("radius_m") ?? 100),
      address: input.address === undefined ? (base?.address ?? null) : String(input.address ?? "").trim() || null,
      project_id: projectId,
      project_name: projectName,
      is_active: input.is_active === undefined ? (base?.is_active ?? true) : Boolean(input.is_active),
      policy: String(value("policy") ?? "log"),
    };
  };

  return [
    ["GET", "/api/v1/geofences", () => ok({ success: true, data: { geofences: geofences.filter((g) => g.is_active) } })],
    ["GET", "/api/v1/geofences/all", () => ok({ geofences })],
    ["POST", "/api/v1/geofences", ({ body }) => {
      const fence = fenceBody(body);
      if (!fence.name.trim()) return problem(400, "Name is required", { fields: { name: "Name is required" } });
      geofences = [...geofences, fence];
      return ok({ geofence: fence }, 201);
    }],
    ["PUT", "/api/v1/geofences/:id", ({ params, body }) => {
      const found = findFence(params.id);
      if (!found) return problem(404, "Geofence not found");
      const next = fenceBody(body, found);
      geofences = geofences.map((g) => (g.id === found.id ? next : g));
      return ok({ geofence: next });
    }],
    ["DELETE", "/api/v1/geofences/:id", ({ params }) => {
      if (!findFence(params.id)) return problem(404, "Geofence not found");
      geofences = geofences.filter((g) => g.id !== Number(params.id));
      return ok({ ok: true });
    }],
    ["GET", "/api/v1/reports/compliance/belgium-attendance", ({ query }) => {
      const start = query.get("start_date") ?? "";
      const end = query.get("end_date") ?? "";
      const user = Number(query.get("user_id")) || 0;
      const rows = attendanceRows().filter(
        (row) => (!start || row.work_date >= start) && (!end || row.work_date <= end) && (!user || row.user_id === user),
      );
      return ok({ success: true, data: { rows, count: rows.length } });
    }],
    ["GET", "/api/v1/reports/compliance/locked-periods", () => ok({ locked_periods: lockedPeriods })],
    ["GET", "/api/v1/reports/compliance/audit-events", ({ query }) => {
      const user = Number(query.get("user_id")) || 0;
      return ok({ audit_events: auditEvents.filter((event) => !user || event.user_id === user) });
    }],
    ["GET", "/api/v1/reports/labor-compliance", () => ok({ presets })],
    ["GET", "/api/v1/reports/labor-compliance/:preset_id", ({ params, query }) => {
      const presetId = params.preset_id ?? "";
      if (!presets.some((p) => p.id === presetId)) return problem(404, "Unknown labor-compliance preset");
      if (presetId === "belgium-attendance") {
        const rows = attendanceRows();
        return ok({
          meta: { preset_id: presetId, preset_name: "Belgium attendance (inspector)", start_date: query.get("start_date") ?? "", end_date: query.get("end_date") ?? "" },
          rows,
          count: rows.length,
        });
      }
      const rows = laborRows(presetId, query);
      const threshold = Number(query.get("weekly_threshold")) || (presetId === "us-flsa" ? 40 : 48);
      return ok({
        meta: {
          preset_id: presetId,
          preset_name: presets.find((p) => p.id === presetId)?.name ?? presetId,
          start_date: query.get("start_date") ?? "",
          end_date: query.get("end_date") ?? "",
          weekly_threshold: threshold,
        },
        rows,
        count: rows.length,
      });
    }],
    ["GET", "/api/v1/belgium/compliance", () => ok(overview)],
    ["POST", "/api/v1/belgium/apply-belgium-preset", () => {
      overview = {
        ...overview,
        enabled: true,
        jurisdiction_preset: "belgium",
        standard_daily_hours: 8,
        standard_weekly_hours: 38,
        break_after_hours: 6,
        min_break_minutes: 15,
        min_daily_rest_hours: 11,
        retention_years: 10,
        require_workday_registration: true,
      };
      return ok({ ok: true });
    }],
    ["GET", "/api/v1/settings/belgium", () => ok(settingsPage)],
    ["PUT", "/api/v1/settings/belgium", ({ body }) => {
      settingsPage = { ...settingsPage, ...(body as Record<string, unknown>) };
      return ok(settingsPage);
    }],
    ["GET", "/api/integrations/slack-attendance/status", () => ok(slack)],
    ["POST", "/api/integrations/slack-attendance/config", ({ body }) => {
      const input = body as Record<string, unknown>;
      const channel = input.attendance_channel_id;
      if (channel !== undefined) {
        slack = { ...slack, attendance_channel_id: String(channel ?? "").trim() || null };
      }
      const token = String(input.bot_token ?? "").trim();
      const secret = String(input.signing_secret ?? "").trim();
      if (token || secret) {
        slack = { ...slack, connected: true, has_signing_secret: true };
      }
      return ok({ ok: true, is_active: slack.connected });
    }],
    ["POST", "/api/integrations/slack-attendance/test", () =>
      slack.connected
        ? ok({ ok: true })
        : ok({ ok: false, error: "Integration not configured" }),
    ],
  ];
}
