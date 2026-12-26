// The pretend program for this area: used by `npm run dev`, the walk and tests.
import { ok, paged, problem, type MockRoute } from "../../../mock/handle.ts";
import type {
  Balance,
  BalancesReply,
  CalendarReply,
  CompanyHoliday,
  CountryInfo,
  HolidayOccurrence,
  LeaveType,
  TimeOffRequest,
} from "./types/index.ts";

const now = "2026-03-04T10:00:00Z";

function text(value: unknown): string | null {
  if (value === null || value === undefined) return null;
  const s = String(value).trim();
  return s === "" ? null : s;
}

function num(value: unknown): number | null {
  if (value === null || value === undefined || value === "") return null;
  const n = Number(value);
  return Number.isFinite(n) ? n : null;
}

export function mock(): MockRoute[] {
  const countries: CountryInfo[] = [
    { code: "BE", name: "Belgium", regions: [] },
    { code: "DE", name: "Germany", regions: [{ code: "BY", name: "Bavaria" }, { code: "BE", name: "Berlin" }] },
    { code: "GB", name: "United Kingdom", regions: [{ code: "SCT", name: "Scotland" }] },
    { code: "US", name: "United States", regions: [] },
  ];
  const calendar: Record<string, HolidayOccurrence[]> = {
    BE: [
      { date: "2026-01-01", name: "New Year's Day", region: null },
      { date: "2026-04-06", name: "Easter Monday", region: null },
      { date: "2026-05-01", name: "Labour Day", region: null },
      { date: "2026-12-25", name: "Christmas Day", region: null },
    ],
    DE: [
      { date: "2026-01-01", name: "New Year's Day", region: null },
      { date: "2026-10-03", name: "German Unity Day", region: null },
      { date: "2026-12-25", name: "Christmas Day", region: null },
    ],
    "DE:BY": [
      { date: "2026-01-06", name: "Epiphany", region: "BY" },
      { date: "2026-06-04", name: "Corpus Christi", region: "BY" },
    ],
    "DE:BE": [{ date: "2026-03-08", name: "International Women's Day", region: "BE" }],
    GB: [
      { date: "2026-01-01", name: "New Year's Day", region: null },
      { date: "2026-12-25", name: "Christmas Day", region: null },
    ],
    "GB:SCT": [{ date: "2026-08-03", name: "Summer Bank Holiday", region: "SCT" }],
    US: [
      { date: "2026-01-01", name: "New Year's Day", region: null },
      { date: "2026-07-04", name: "Independence Day", region: null },
      { date: "2026-11-26", name: "Thanksgiving Day", region: null },
    ],
  };
  const occurrences = (country: string, region: string | null, start: string, end: string): HolidayOccurrence[] => {
    const all = [...(calendar[country] ?? []), ...(region ? (calendar[`${country}:${region}`] ?? []) : [])];
    return all.filter((h) => h.date >= start && h.date <= end).sort((a, b) => a.date.localeCompare(b.date));
  };

  let leaveTypes: LeaveType[] = [
    { id: 1, name: "Vacation", code: "vacation", is_paid: true, annual_allowance_hours: 160, accrual_hours_per_month: null, enabled: true, carryover_max_hours: 40, carryover_expiry: "03-31", created_at: now, updated_at: now },
    { id: 2, name: "Sick leave", code: "sick", is_paid: true, annual_allowance_hours: null, accrual_hours_per_month: 8, enabled: true, carryover_max_hours: null, carryover_expiry: null, created_at: now, updated_at: now },
    { id: 3, name: "Overtime", code: "overtime", is_paid: true, annual_allowance_hours: null, accrual_hours_per_month: null, enabled: true, carryover_max_hours: null, carryover_expiry: null, created_at: now, updated_at: now },
  ];
  let requests: TimeOffRequest[] = [
    {
      id: 1, user_id: 3, user_name: "Ann Worker", leave_type_id: 1, leave_type: "Vacation",
      start_date: "2026-03-09", end_date: "2026-03-11", start_half_day: false, end_half_day: false,
      requested_hours: 24, status: "submitted", requested_comment: "Family trip.", review_comment: null,
      submitted_at: "2026-03-02T09:00:00Z", reviewed_at: null, reviewed_by: null, created_at: "2026-03-02T09:00:00Z", updated_at: "2026-03-02T09:00:00Z",
    },
    {
      id: 2, user_id: 1, user_name: "Sam Example", leave_type_id: 1, leave_type: "Vacation",
      start_date: "2026-02-02", end_date: "2026-02-03", start_half_day: true, end_half_day: false,
      requested_hours: 12, status: "approved", requested_comment: null, review_comment: "Have a good time.",
      submitted_at: "2026-01-28T09:00:00Z", reviewed_at: "2026-01-29T09:00:00Z", reviewed_by: 2, created_at: "2026-01-28T09:00:00Z", updated_at: "2026-01-29T09:00:00Z",
    },
    {
      id: 3, user_id: 3, user_name: "Ann Worker", leave_type_id: 2, leave_type: "Sick leave",
      start_date: "2026-01-15", end_date: "2026-01-15", start_half_day: false, end_half_day: false,
      requested_hours: 8, status: "rejected", requested_comment: null, review_comment: "Please add a note.",
      submitted_at: "2026-01-14T08:00:00Z", reviewed_at: "2026-01-14T12:00:00Z", reviewed_by: 2, created_at: "2026-01-14T08:00:00Z", updated_at: "2026-01-14T12:00:00Z",
    },
  ];
  let holidays: CompanyHoliday[] = [
    { id: 1, name: "New Year's Day", start_date: "2026-01-01", end_date: "2026-01-01", region: "BE", enabled: true },
    { id: 2, name: "Easter Monday", start_date: "2026-04-06", end_date: "2026-04-06", region: "BE", enabled: true },
    { id: 3, name: "Office day out", start_date: "2026-05-01", end_date: "2026-05-01", region: "HQ", enabled: true },
  ];
  const findType = (id: number) => leaveTypes.find((t) => t.id === id);
  const findRequest = (id: number) => requests.find((r) => r.id === id);
  const findHoliday = (id: number) => holidays.find((h) => h.id === id);
  const nextId = (list: { id: number }[]) => Math.max(0, ...list.map((x) => x.id)) + 1;

  return [
    ["GET", "/api/v1/users/choices", () => {
      const items = [
        { id: 1, username: "sam", name: "Sam Example" },
        { id: 2, username: "max", name: "Max Manager" },
        { id: 3, username: "ann", name: "Ann Worker" },
      ];
      return ok({ items, users: items });
    }],

    ["GET", "/api/v1/time-off/leave-types", ({ query }) => {
      const enabledOnly = (query.get("enabled_only") ?? "true").toLowerCase() === "true";
      return ok({ leave_types: leaveTypes.filter((t) => !enabledOnly || t.enabled) });
    }],
    ["POST", "/api/v1/time-off/leave-types", ({ body }) => {
      const input = (body ?? {}) as Record<string, unknown>;
      const name = text(input.name);
      const code = text(input.code)?.toLowerCase() ?? null;
      if (!name) return problem(400, "name and code are required", { fields: { name: "name and code are required" } });
      if (!code) return problem(400, "name and code are required", { fields: { code: "name and code are required" } });
      if (leaveTypes.some((t) => t.code === code)) return problem(400, "A leave type with this code already exists.", { fields: { code: "A leave type with this code already exists." } });
      const created: LeaveType = {
        id: nextId(leaveTypes), name, code, is_paid: input.is_paid !== false && input.is_paid !== "false",
        annual_allowance_hours: num(input.annual_allowance_hours), accrual_hours_per_month: num(input.accrual_hours_per_month),
        enabled: input.enabled !== false && input.enabled !== "false",
        carryover_max_hours: num(input.carryover_max_hours), carryover_expiry: text(input.carryover_expiry),
        created_at: now, updated_at: now,
      };
      if (created.carryover_expiry && !/^\d{2}-\d{2}$/.test(created.carryover_expiry)) return problem(400, "Enter the end date as MM-DD, for example 03-31.", { fields: { carryover_expiry: "Enter the end date as MM-DD, for example 03-31." } });
      leaveTypes = [...leaveTypes, created];
      return ok({ message: "Leave type created", leave_type: created }, 201);
    }],
    ["PUT", "/api/v1/time-off/leave-types/:id", ({ params, body }) => {
      const type = findType(Number(params.id));
      if (!type) return problem(404, "Leave type not found");
      const input = (body ?? {}) as Record<string, unknown>;
      const code = input.code === undefined ? type.code : (text(input.code)?.toLowerCase() ?? "");
      if (!text(input.name) && input.name !== undefined) return problem(400, "name and code are required", { fields: { name: "name and code are required" } });
      if (leaveTypes.some((t) => t.code === code && t.id !== type.id)) return problem(400, "A leave type with this code already exists.", { fields: { code: "A leave type with this code already exists." } });
      const next: LeaveType = {
        ...type,
        name: input.name === undefined ? type.name : (text(input.name) ?? type.name),
        code,
        is_paid: input.is_paid === undefined ? type.is_paid : input.is_paid !== false && input.is_paid !== "false",
        enabled: input.enabled === undefined ? type.enabled : input.enabled !== false && input.enabled !== "false",
        annual_allowance_hours: input.annual_allowance_hours === undefined ? type.annual_allowance_hours : num(input.annual_allowance_hours),
        accrual_hours_per_month: input.accrual_hours_per_month === undefined ? type.accrual_hours_per_month : num(input.accrual_hours_per_month),
        carryover_max_hours: input.carryover_max_hours === undefined ? type.carryover_max_hours : num(input.carryover_max_hours),
        carryover_expiry: input.carryover_expiry === undefined ? type.carryover_expiry : text(input.carryover_expiry),
        updated_at: now,
      };
      if (next.carryover_expiry && !/^\d{2}-\d{2}$/.test(next.carryover_expiry)) return problem(400, "Enter the end date as MM-DD, for example 03-31.", { fields: { carryover_expiry: "Enter the end date as MM-DD, for example 03-31." } });
      leaveTypes = leaveTypes.map((t) => (t.id === type.id ? next : t));
      return ok({ message: "Leave type updated", leave_type: next });
    }],
    ["DELETE", "/api/v1/time-off/leave-types/:id", ({ params }) => {
      const type = findType(Number(params.id));
      if (!type) return problem(400, "Leave type not found");
      if (requests.some((r) => r.leave_type_id === type.id)) return problem(400, "Cannot delete leave type that has time-off requests");
      leaveTypes = leaveTypes.filter((t) => t.id !== type.id);
      return ok({ message: "Leave type deleted" });
    }],

    ["GET", "/api/v1/time-off/requests", ({ query }) => {
      const status = query.get("status");
      const userId = query.get("user_id");
      const start = query.get("start_date");
      const end = query.get("end_date");
      const q = (query.get("q") ?? "").toLowerCase();
      let rows = requests.filter((r) =>
        (!status || r.status === status) &&
        (!userId || String(r.user_id) === userId) &&
        (!start || r.end_date >= start) &&
        (!end || r.start_date <= end) &&
        (!q || [r.leave_type ?? "", r.user_name ?? "", r.requested_comment ?? ""].some((v) => v.toLowerCase().includes(q))),
      );
      const sort = query.get("sort") ?? "-start_date";
      const key = sort.replace(/^-/, "") as keyof TimeOffRequest;
      rows = [...rows].sort((a, b) => ((a[key] ?? "") < (b[key] ?? "") ? -1 : (a[key] ?? "") > (b[key] ?? "") ? 1 : 0) * (sort.startsWith("-") ? -1 : 1));
      const page = paged(rows, query);
      return ok({ ...page, time_off_requests: page.items, can_approve: true });
    }],
    ["GET", "/api/v1/time-off/requests/:id", ({ params }) => {
      const req = findRequest(Number(params.id));
      if (!req) return problem(404, "Time-off request not found");
      return ok({ time_off_request: req, can_approve: true });
    }],
    ["POST", "/api/v1/time-off/requests", ({ body }) => {
      const input = (body ?? {}) as Record<string, unknown>;
      const leaveTypeId = num(input.leave_type_id);
      const start = text(input.start_date);
      const end = text(input.end_date);
      if (!leaveTypeId || !start || !end) return problem(400, "leave_type_id, start_date and end_date are required");
      const type = findType(leaveTypeId);
      if (!type || !type.enabled) return problem(400, "Invalid leave type");
      if (end < start) return problem(400, "end_date must be after start_date");
      const startHalf = input.start_half_day === true;
      const endHalf = input.end_half_day === true;
      let hours = num(input.requested_hours);
      if (input.requested_hours !== null && input.requested_hours !== undefined && input.requested_hours !== "" && hours === null) return problem(400, "requested_hours must be numeric");
      if (hours === null) {
        let days = 0;
        for (let day = start; day <= end; day = new Date(Date.parse(`${day}T00:00:00Z`) + 86400000).toISOString().slice(0, 10)) {
          const wd = new Date(`${day}T00:00:00Z`).getUTCDay();
          if (wd === 0 || wd === 6) continue;
          days += (day === start && startHalf) || (day === end && endHalf) ? 0.5 : 1;
        }
        hours = Math.round(days * 8 * 100) / 100;
      }
      const submit = input.submit !== false && input.submit !== "false";
      const created: TimeOffRequest = {
        id: nextId(requests), user_id: 1, user_name: "Sam Example", leave_type_id: type.id, leave_type: type.name,
        start_date: start, end_date: end, start_half_day: startHalf, end_half_day: endHalf, requested_hours: hours,
        status: submit ? "submitted" : "draft", requested_comment: text(input.comment), review_comment: null,
        submitted_at: submit ? now : null, reviewed_at: null, reviewed_by: null, created_at: now, updated_at: now,
      };
      requests = [created, ...requests];
      return ok({ message: "Time-off request created", time_off_request: created }, 201);
    }],
    ["POST", "/api/v1/time-off/requests/:id/approve", ({ params, body }) => {
      const req = findRequest(Number(params.id));
      if (!req) return problem(400, "Request not found");
      if (req.status !== "submitted" && req.status !== "draft") return problem(400, "Request has already been processed");
      const comment = text(((body ?? {}) as Record<string, unknown>).comment);
      const next: TimeOffRequest = { ...req, status: "approved", review_comment: comment, reviewed_at: now, reviewed_by: 1, updated_at: now };
      requests = requests.map((r) => (r.id === req.id ? next : r));
      return ok({ message: "Time-off request approved", time_off_request: next });
    }],
    ["POST", "/api/v1/time-off/requests/:id/reject", ({ params, body }) => {
      const req = findRequest(Number(params.id));
      if (!req) return problem(400, "Request not found");
      if (req.status !== "submitted" && req.status !== "draft") return problem(400, "Request has already been processed");
      const comment = text(((body ?? {}) as Record<string, unknown>).comment);
      const next: TimeOffRequest = { ...req, status: "rejected", review_comment: comment, reviewed_at: now, reviewed_by: 1, updated_at: now };
      requests = requests.map((r) => (r.id === req.id ? next : r));
      return ok({ message: "Time-off request rejected", time_off_request: next });
    }],
    ["POST", "/api/v1/time-off/requests/:id/cancel", ({ params }) => {
      const req = findRequest(Number(params.id));
      if (!req) return problem(404, "Time-off request not found");
      if (req.status !== "draft" && req.status !== "submitted" && req.status !== "approved") return problem(400, "This request cannot be cancelled");
      const next: TimeOffRequest = { ...req, status: "cancelled", updated_at: now };
      requests = requests.map((r) => (r.id === req.id ? next : r));
      return ok({ message: "Time-off request cancelled", time_off_request: next });
    }],
    ["DELETE", "/api/v1/time-off/requests/:id", ({ params }) => {
      const req = findRequest(Number(params.id));
      if (!req) return problem(404, "Time-off request not found");
      if (!["draft", "submitted", "cancelled"].includes(req.status)) return problem(400, "Only draft, submitted, or cancelled requests can be deleted");
      requests = requests.filter((r) => r.id !== req.id);
      return ok({ message: "Time-off request deleted" });
    }],

    ["GET", "/api/v1/time-off/balances", ({ query }) => {
      const balances: Balance[] = [
        { leave_type_id: 1, leave_type_code: "vacation", leave_type_name: "Vacation", allowance_hours: 160, used_hours: 24, remaining_hours: 136, accrued_hours: 160, carried_over_hours: 0 },
        { leave_type_id: 2, leave_type_code: "sick", leave_type_name: "Sick leave", allowance_hours: 96, used_hours: 0, remaining_hours: 16, accrued_hours: 16, carried_over_hours: 0 },
        { leave_type_id: 3, leave_type_code: "overtime", leave_type_name: "Overtime", allowance_hours: null, used_hours: 0, remaining_hours: null, accrued_hours: null, carried_over_hours: 0 },
      ];
      const reply: BalancesReply = {
        balances,
        as_of: text(query.get("as_of")) ?? todayIso(),
        overtime_ytd_hours: 3.5,
        overtime_leave_type_id: 3,
        can_approve: true,
      };
      return ok(reply);
    }],

    ["GET", "/api/v1/time-off/holidays", ({ query }) => {
      const start = query.get("start_date");
      const end = query.get("end_date");
      const q = (query.get("q") ?? "").toLowerCase();
      const rows = holidays.filter((h) =>
        (!start || h.end_date >= start) &&
        (!end || h.start_date <= end) &&
        (!q || [h.name, h.region ?? ""].some((v) => v.toLowerCase().includes(q))),
      );
      const sort = query.get("sort") ?? "start_date";
      const key = sort.replace(/^-/, "") as keyof CompanyHoliday;
      const sorted = [...rows].sort((a, b) => ((a[key] ?? "") < (b[key] ?? "") ? -1 : (a[key] ?? "") > (b[key] ?? "") ? 1 : 0) * (sort.startsWith("-") ? -1 : 1));
      const page = paged(sorted, query);
      return ok({ ...page, holidays: page.items });
    }],
    ["POST", "/api/v1/time-off/holidays", ({ body }) => {
      const input = (body ?? {}) as Record<string, unknown>;
      const name = text(input.name);
      const start = text(input.start_date);
      const end = text(input.end_date);
      if (!name || !start || !end) return problem(400, "name, start_date and end_date are required");
      if (end < start) return problem(400, "The end date is before the start date.", { fields: { end_date: "The end date is before the start date." } });
      const created: CompanyHoliday = {
        id: nextId(holidays), name, start_date: start, end_date: end, region: text(input.region),
        enabled: input.enabled !== false && input.enabled !== "false",
      };
      holidays = [...holidays, created];
      return ok({ message: "Holiday created", holiday: created }, 201);
    }],
    ["GET", "/api/v1/time-off/holidays/countries", () => ok({ countries })],
    ["GET", "/api/v1/time-off/holidays/calendar", ({ query }) => {
      const country = text(query.get("country"))?.toUpperCase() ?? "";
      const region = text(query.get("region"))?.toUpperCase() ?? null;
      const start = text(query.get("start_date"));
      const end = text(query.get("end_date"));
      const found = countries.find((c) => c.code === country);
      if (!found) return problem(400, "This country is not in the list.", { fields: { country: "This country is not in the list." } });
      if (region && !found.regions.some((r) => r.code === region)) return problem(400, "This region is not in the list.", { fields: { region: "This region is not in the list." } });
      if (!start || !end) return problem(400, "Enter the first and last day.");
      const reply: CalendarReply = { country, region, holidays: occurrences(country, region, start, end) };
      return ok(reply);
    }],
    ["POST", "/api/v1/time-off/holidays/import", ({ body }) => {
      const input = (body ?? {}) as Record<string, unknown>;
      const country = text(input.country)?.toUpperCase() ?? "";
      const region = text(input.region)?.toUpperCase() ?? null;
      const start = text(input.start_date);
      const end = text(input.end_date);
      const found = countries.find((c) => c.code === country);
      if (!found) return problem(400, "This country is not in the list.", { fields: { country: "This country is not in the list." } });
      if (!start || !end) return problem(400, "Enter the first and last day.");
      let created = 0;
      let skipped = 0;
      const added: CompanyHoliday[] = [];
      for (const item of occurrences(country, region, start, end)) {
        const storedRegion = item.region ? `${country}-${item.region}` : country;
        if (holidays.some((h) => h.name === item.name && h.start_date === item.date && h.end_date === item.date && (h.region ?? "") === storedRegion)) {
          skipped += 1;
          continue;
        }
        const holiday: CompanyHoliday = { id: nextId(holidays), name: item.name, start_date: item.date, end_date: item.date, region: storedRegion, enabled: true };
        holidays = [...holidays, holiday];
        added.push(holiday);
        created += 1;
      }
      return ok({ message: `Imported ${created} holidays, skipped ${skipped} that were there`, created, skipped, holidays: added });
    }],
    ["DELETE", "/api/v1/time-off/holidays/:id", ({ params }) => {
      const holiday = findHoliday(Number(params.id));
      if (!holiday) return problem(400, "Holiday not found");
      holidays = holidays.filter((h) => h.id !== holiday.id);
      return ok({ message: "Holiday deleted" });
    }],
  ];
}

function todayIso(): string {
  return new Date().toISOString().slice(0, 10);
}
