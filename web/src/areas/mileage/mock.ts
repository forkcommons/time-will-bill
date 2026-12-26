// The pretend program for mileage and per diem: used by `npm run dev`, the walk and tests.
import { ok, paged, problem, type MockReply, type MockRoute } from "../../../mock/handle.ts";
import type { ClaimStatus, ExpenseRef, MileageEntry, MileageTrack, PerDiem, PerDiemRate, TrackPoint } from "./types/index.ts";

const day = (offset: number) => new Date(Date.now() + offset * 86400000).toISOString().slice(0, 10);
const now = () => new Date().toISOString().slice(0, 19) + "Z";
const round2 = (n: number) => Math.round(n * 100) / 100;

const currencies = ["USD", "EUR", "GBP", "JPY", "AUD", "CAD", "CHF", "CNY", "SEK", "NOK", "DKK", "PLN", "BRL", "INR", "ZAR", "MXN"];
const projects = [{ id: 1, name: "Harbour lease" }, { id: 2, name: "Station fit-out" }];
const clients = [{ id: 1, name: "Example Client" }, { id: 2, name: "Example Harbour Company" }];

function mileage(overrides: Partial<MileageEntry> & { id: number }): MileageEntry {
  const distance = overrides.distance_km ?? 10.5;
  const rate = overrides.rate_per_km ?? 0.3;
  const round = overrides.is_round_trip ?? false;
  const calculated = round2(distance * rate);
  const row: MileageEntry = {
    id: 0,
    user_id: 1,
    project_id: 1,
    client_id: 1,
    expense_id: null,
    trip_date: day(0),
    purpose: "Site visit",
    description: null,
    start_location: "Office",
    end_location: "Site",
    start_odometer: null,
    end_odometer: null,
    distance_km: distance,
    distance_miles: round2(distance * 0.621371),
    rate_per_km: rate,
    rate_per_mile: null,
    currency_code: "EUR",
    vehicle_type: "car",
    vehicle_description: null,
    license_plate: null,
    calculated_amount: calculated,
    is_round_trip: round,
    total_distance_km: round2(distance * (round ? 2 : 1)),
    total_amount: round2(calculated * (round ? 2 : 1)),
    status: "pending",
    approved_by: null,
    approved_at: null,
    rejection_reason: null,
    reimbursed: false,
    reimbursed_at: null,
    notes: null,
    created_at: `${day(0)}T09:00:00Z`,
    updated_at: `${day(0)}T09:00:00Z`,
    user: "member1",
    user_name: "Ann Example",
    project: "Harbour lease",
    client: "Example Client",
    approver: null,
    expense_title: null,
    expense_amount: null,
    expense_total: null,
  };
  return { ...row, ...overrides };
}

function makePerDiem(overrides: Partial<PerDiem> & { id: number }): PerDiem {
  const fullDays = overrides.full_days ?? 2;
  const halfDays = overrides.half_days ?? 1;
  const fullRate = overrides.full_day_rate ?? 50;
  const halfRate = overrides.half_day_rate ?? 25;
  const amount = Math.max(0, round2(fullRate * fullDays + halfRate * halfDays));
  const row: PerDiem = {
    id: 0,
    user_id: 1,
    project_id: 1,
    client_id: 1,
    expense_id: null,
    per_diem_rate_id: 1,
    trip_purpose: "Brussels trip",
    description: null,
    start_date: day(-2),
    end_date: day(0),
    departure_time: null,
    return_time: null,
    country: "BE",
    city: "Brussels",
    full_days: fullDays,
    half_days: halfDays,
    total_days: fullDays + halfDays * 0.5,
    trip_duration: 3,
    breakfast_provided: 0,
    lunch_provided: 0,
    dinner_provided: 0,
    full_day_rate: fullRate,
    half_day_rate: halfRate,
    breakfast_deduction: null,
    lunch_deduction: null,
    dinner_deduction: null,
    calculated_amount: amount,
    currency_code: "EUR",
    status: "pending",
    approved_by: null,
    approved_at: null,
    rejection_reason: null,
    reimbursed: false,
    reimbursed_at: null,
    notes: null,
    created_at: `${day(-2)}T09:00:00Z`,
    updated_at: `${day(-2)}T09:00:00Z`,
    user: "member1",
    user_name: "Ann Example",
    project: "Harbour lease",
    client: "Example Client",
    approver: null,
    expense_title: null,
    expense_amount: null,
  };
  return { ...row, ...overrides };
}

function makeRate(overrides: Partial<PerDiemRate> & { id: number }): PerDiemRate {
  const row: PerDiemRate = {
    id: 0,
    country: "BE",
    city: "Brussels",
    full_day_rate: 50,
    half_day_rate: 25,
    breakfast_rate: 5.5,
    lunch_rate: 10,
    dinner_rate: 30,
    incidental_rate: null,
    currency_code: "EUR",
    effective_from: "2026-01-01",
    effective_to: null,
    is_active: true,
    notes: null,
    created_at: "2026-01-01T08:00:00Z",
    updated_at: "2026-01-01T08:00:00Z",
  };
  return { ...row, ...overrides };
}

interface Body {
  [key: string]: unknown;
}

const text = (body: Body, key: string, fallback = "") => {
  const value = body[key];
  return typeof value === "string" ? value.trim() : value === null || value === undefined ? fallback : String(value);
};
const num = (body: Body, key: string, fallback = 0) => {
  const value = body[key];
  if (value === null || value === undefined || value === "") return fallback;
  const parsed = Number(value);
  return Number.isFinite(parsed) ? parsed : fallback;
};
const nullableNum = (body: Body, key: string): number | null => {
  const value = body[key];
  if (value === null || value === undefined || value === "") return null;
  const parsed = Number(value);
  return Number.isFinite(parsed) ? parsed : null;
};
const idOrNull = (body: Body, key: string): number | null => {
  const value = body[key];
  if (value === null || value === undefined || value === "") return null;
  const parsed = Number(value);
  return Number.isFinite(parsed) ? parsed : null;
};

function pageReply<T>(all: T[], query: URLSearchParams, key: string): MockReply {
  const base = paged(all, query);
  const pages = Math.max(1, Math.ceil(base.total / base.per_page));
  return ok({
    ...base,
    [key]: base.items,
    pagination: {
      page: base.page,
      per_page: base.per_page,
      total: base.total,
      pages,
      has_next: base.page < pages,
      has_prev: base.page > 1,
      next_page: base.page < pages ? base.page + 1 : null,
      prev_page: base.page > 1 ? base.page - 1 : null,
    },
  });
}

function minutes(text: string): number | null {
  const match = /^(\d{1,2}):(\d{2})(?::\d{2})?$/.exec(text.trim());
  if (!match) return null;
  const h = Number(match[1]);
  const m = Number(match[2]);
  if (h > 23 || m > 59) return null;
  return h * 60 + m;
}

function calculateDays(start: string, end: string, departure: string, returnTime: string) {
  const startMs = Date.parse(`${start}T00:00:00Z`);
  const endMs = Date.parse(`${end}T00:00:00Z`);
  if (!Number.isFinite(startMs) || !Number.isFinite(endMs) || endMs < startMs) return { full_days: 0, half_days: 0 };
  const days = Math.round((endMs - startMs) / 86400000) + 1;
  const dep = departure ? minutes(departure) : null;
  const ret = returnTime ? minutes(returnTime) : null;
  const noon = 12 * 60;
  if (days === 1) {
    if (dep !== null && ret !== null && ret - dep >= 8 * 60) return { full_days: 1, half_days: 0 };
    return { full_days: 0, half_days: 1 };
  }
  let full = 0;
  let half = 0;
  if (dep !== null && dep < noon) full += 1;
  else half += 1;
  if (days > 2) full += days - 2;
  if (ret !== null && ret >= noon) full += 1;
  else half += 1;
  return { full_days: full, half_days: half };
}

export function mock(): MockRoute[] {
  let mileageRows: MileageEntry[] = [
    mileage({ id: 1, purpose: "Site visit", notes: "First visit to the new site.\nParking included.", is_round_trip: true, start_odometer: 12345, end_odometer: 12366, vehicle_description: "VW Golf", license_plate: "ABC-123" }),
    mileage({ id: 2, purpose: "Client meeting", status: "approved", approved_by: 1, approver: "admin1", approved_at: `${day(-1)}T10:00:00Z`, trip_date: day(-2), distance_km: 24.69, rate_per_km: 0.355, calculated_amount: 8.76, total_amount: 8.76, total_distance_km: 24.69, project: "Station fit-out", project_id: 2 }),
    mileage({ id: 3, purpose: "Airport run", status: "reimbursed", reimbursed: true, reimbursed_at: `${day(-3)}T10:00:00Z`, trip_date: day(-5), distance_km: 30, calculated_amount: 9, total_amount: 9, total_distance_km: 30 }),
  ];
  let claims: PerDiem[] = [
    makePerDiem({ id: 1, trip_purpose: "Brussels trip", notes: "Two days of meetings.", description: "Client workshop", expense_id: 1, expense_title: "Per Diem: Brussels, BE", expense_amount: 125 }),
    makePerDiem({ id: 2, trip_purpose: "Short trip", start_date: day(-7), end_date: day(-6), full_days: 0, half_days: 1, total_days: 0.5, trip_duration: 2, calculated_amount: 25, status: "approved", approved_at: `${day(-5)}T10:00:00Z`, approved_by: 1, approver: "admin1" }),
  ];
  let rates: PerDiemRate[] = [
    makeRate({ id: 1 }),
    makeRate({ id: 2, country: "DE", city: "Berlin", full_day_rate: 60, half_day_rate: 30, breakfast_rate: 12, lunch_rate: 18, dinner_rate: 24 }),
    makeRate({ id: 3, country: "NL", city: null, full_day_rate: 55, half_day_rate: 27.5, breakfast_rate: null, lunch_rate: null, dinner_rate: null, incidental_rate: 5 }),
  ];
  const tracks: MileageTrack[] = [];
  const nextId = <T extends { id: number }>(rows: T[]) => Math.max(0, ...rows.map((r) => r.id)) + 1;

  const findMileage = (id: string | undefined) => mileageRows.find((m) => m.id === Number(id));
  const findClaim = (id: string | undefined) => claims.find((c) => c.id === Number(id));
  const findRate = (id: string | undefined) => rates.find((r) => r.id === Number(id));

  const filteredMileage = (query: URLSearchParams) => {
    const status = query.get("status") ?? "";
    const projectId = query.get("project_id") ?? "";
    const clientId = query.get("client_id") ?? "";
    const start = query.get("start_date") ?? "";
    const end = query.get("end_date") ?? "";
    const q = (query.get("q") ?? query.get("search") ?? "").trim().toLowerCase();
    return mileageRows.filter((m) =>
      (!status || m.status === status) &&
      (!projectId || String(m.project_id) === projectId) &&
      (!clientId || String(m.client_id) === clientId) &&
      (!start || m.trip_date >= start) &&
      (!end || m.trip_date <= end) &&
      (!q || [m.purpose, m.description, m.start_location, m.end_location].some((v) => (v ?? "").toLowerCase().includes(q))),
    );
  };

  const filteredClaims = (query: URLSearchParams) => {
    const status = query.get("status") ?? "";
    const projectId = query.get("project_id") ?? "";
    const clientId = query.get("client_id") ?? "";
    const start = query.get("start_date") ?? "";
    const end = query.get("end_date") ?? "";
    return claims.filter((c) =>
      (!status || c.status === status) &&
      (!projectId || String(c.project_id) === projectId) &&
      (!clientId || String(c.client_id) === clientId) &&
      (!start || c.start_date >= start) &&
      (!end || c.end_date <= end),
    );
  };

  const rateFor = (country: string, city: string, date: string) => {
    const active = rates.filter((r) =>
      r.is_active && r.country === country && r.effective_from <= date && (!r.effective_to || r.effective_to >= date),
    );
    if (city) {
      const cityRate = active.find((r) => r.city === city);
      if (cityRate) return cityRate;
    }
    return active.find((r) => r.city === null);
  };

  const calcAmount = (claim: PerDiem) => {
    const amount =
      (claim.full_day_rate ?? 0) * claim.full_days +
      (claim.half_day_rate ?? 0) * claim.half_days -
      (claim.breakfast_deduction ?? 0) * claim.breakfast_provided -
      (claim.lunch_deduction ?? 0) * claim.lunch_provided -
      (claim.dinner_deduction ?? 0) * claim.dinner_provided;
    return Math.max(0, round2(amount));
  };

  return [
    // --- Mileage ---
    ["GET", "/api/v1/mileage", ({ query }) => pageReply(filteredMileage(query), query, "mileage")],
    ["GET", "/api/v1/mileage/summary", ({ query }) => {
      const approved = filteredMileage(query).filter((m) => m.status === "approved" || m.status === "reimbursed");
      return ok({
        total_distance: round2(approved.reduce((sum, m) => sum + m.distance_km, 0)),
        total_amount: round2(approved.reduce((sum, m) => sum + (m.total_amount ?? 0), 0)),
        total_entries: filteredMileage(query).length,
      });
    }],
    ["GET", "/api/v1/mileage/default-rates", () => ok({
      car: { km: 0.3, mile: 0.48, currency: "EUR" },
      motorcycle: { km: 0.2, mile: 0.32, currency: "EUR" },
      van: { km: 0.35, mile: 0.56, currency: "EUR" },
      truck: { km: 0.4, mile: 0.64, currency: "EUR" },
    })],
    ["GET", "/api/v1/mileage/choices", () => ok({ projects, clients, currencies })],
    ["GET", "/api/v1/mileage/:id", ({ params }) => {
      const entry = findMileage(params.id);
      return entry ? ok({ mileage: entry }) : problem(404, "Mileage entry not found");
    }],
    ["POST", "/api/v1/mileage", ({ body }) => {
      const input = (body ?? {}) as Body;
      const missing = ["trip_date", "purpose", "start_location", "end_location", "distance_km", "rate_per_km"].filter((f) => !text(input, f));
      if (missing.length) return problem(400, `Missing required fields: ${missing.join(", ")}`);
      const projectId = idOrNull(input, "project_id");
      const clientId = idOrNull(input, "client_id");
      const entry = mileage({
        id: nextId(mileageRows),
        trip_date: text(input, "trip_date"),
        purpose: text(input, "purpose"),
        description: text(input, "description") || null,
        start_location: text(input, "start_location"),
        end_location: text(input, "end_location"),
        distance_km: num(input, "distance_km"),
        rate_per_km: num(input, "rate_per_km"),
        is_round_trip: Boolean(input.is_round_trip),
        currency_code: text(input, "currency_code", "EUR").toUpperCase() || "EUR",
        vehicle_type: text(input, "vehicle_type") || null,
        vehicle_description: text(input, "vehicle_description") || null,
        license_plate: text(input, "license_plate") || null,
        start_odometer: nullableNum(input, "start_odometer"),
        end_odometer: nullableNum(input, "end_odometer"),
        notes: text(input, "notes") || null,
        project_id: projectId,
        client_id: clientId,
        project: projects.find((p) => p.id === projectId)?.name ?? null,
        client: clients.find((c) => c.id === clientId)?.name ?? null,
      });
      if (input.create_expense) {
        entry.expense_id = 100 + entry.id;
        entry.expense_title = `Mileage: ${entry.start_location} to ${entry.end_location}`;
        entry.expense_amount = entry.total_amount;
        entry.expense_total = entry.total_amount;
      }
      mileageRows = [entry, ...mileageRows];
      return ok({ message: "Mileage entry created successfully", mileage: entry }, 201);
    }],
    ["PUT", "/api/v1/mileage/:id", ({ params, body }) => {
      const entry = findMileage(params.id);
      if (!entry) return problem(404, "Mileage entry not found");
      const input = (body ?? {}) as Body;
      if ("purpose" in input) entry.purpose = text(input, "purpose");
      if ("description" in input) entry.description = text(input, "description") || null;
      if ("start_location" in input) entry.start_location = text(input, "start_location");
      if ("end_location" in input) entry.end_location = text(input, "end_location");
      if ("trip_date" in input) entry.trip_date = text(input, "trip_date", entry.trip_date);
      if ("distance_km" in input) entry.distance_km = num(input, "distance_km", entry.distance_km);
      if ("rate_per_km" in input) entry.rate_per_km = num(input, "rate_per_km", entry.rate_per_km ?? 0);
      if ("currency_code" in input) entry.currency_code = text(input, "currency_code", entry.currency_code).toUpperCase();
      if ("is_round_trip" in input) entry.is_round_trip = Boolean(input.is_round_trip);
      if ("vehicle_type" in input) entry.vehicle_type = text(input, "vehicle_type") || null;
      if ("vehicle_description" in input) entry.vehicle_description = text(input, "vehicle_description") || null;
      if ("license_plate" in input) entry.license_plate = text(input, "license_plate") || null;
      if ("notes" in input) entry.notes = text(input, "notes") || null;
      if ("start_odometer" in input) entry.start_odometer = nullableNum(input, "start_odometer");
      if ("end_odometer" in input) entry.end_odometer = nullableNum(input, "end_odometer");
      if ("project_id" in input) {
        entry.project_id = idOrNull(input, "project_id");
        entry.project = projects.find((p) => p.id === entry.project_id)?.name ?? null;
      }
      if ("client_id" in input) {
        entry.client_id = idOrNull(input, "client_id");
        entry.client = clients.find((c) => c.id === entry.client_id)?.name ?? null;
      }
      if ("status" in input) entry.status = text(input, "status", entry.status) as ClaimStatus;
      const rate = entry.rate_per_km ?? 0;
      entry.calculated_amount = round2(entry.distance_km * rate);
      entry.distance_miles = round2(entry.distance_km * 0.621371);
      entry.total_distance_km = round2(entry.distance_km * (entry.is_round_trip ? 2 : 1));
      entry.total_amount = round2(entry.calculated_amount * (entry.is_round_trip ? 2 : 1));
      entry.updated_at = now();
      return ok({ message: "Mileage entry updated successfully", mileage: entry });
    }],
    ["POST", "/api/v1/mileage/:id/delete", ({ params }) => {
      if (!findMileage(params.id)) return problem(404, "Mileage entry not found");
      mileageRows = mileageRows.filter((m) => m.id !== Number(params.id));
      return ok({ message: "Mileage entry deleted successfully" });
    }],
    ["POST", "/api/v1/mileage/:id/approve", ({ params, body }) => {
      const entry = findMileage(params.id);
      if (!entry) return problem(404, "Mileage entry not found");
      if (entry.status !== "pending") return problem(409, "Only pending mileage entries can be approved");
      entry.status = "approved";
      entry.approved_by = 1;
      entry.approver = "admin1";
      entry.approved_at = now();
      const notes = text((body ?? {}) as Body, "approval_notes");
      if (notes) entry.notes = `${entry.notes ?? ""}\n\nApproval notes: ${notes}`;
      return ok({ message: "Mileage entry approved successfully", mileage: entry });
    }],
    ["POST", "/api/v1/mileage/:id/reject", ({ params, body }) => {
      const entry = findMileage(params.id);
      if (!entry) return problem(404, "Mileage entry not found");
      const reason = text((body ?? {}) as Body, "rejection_reason");
      if (!reason) return problem(400, "Rejection reason is required", { fields: { rejection_reason: "Rejection reason is required" } });
      entry.status = "rejected";
      entry.rejection_reason = reason;
      entry.approver = "admin1";
      entry.approved_at = now();
      return ok({ message: "Mileage entry rejected", mileage: entry });
    }],
    ["POST", "/api/v1/mileage/:id/reimburse", ({ params }) => {
      const entry = findMileage(params.id);
      if (!entry) return problem(404, "Mileage entry not found");
      entry.status = "reimbursed";
      entry.reimbursed = true;
      entry.reimbursed_at = now();
      return ok({ message: "Mileage entry marked as reimbursed", mileage: entry });
    }],
    ["POST", "/api/v1/mileage/bulk-status", ({ body }) => {
      const input = (body ?? {}) as Body;
      const ids = (Array.isArray(input.ids) ? input.ids : []).map(Number);
      const status = text(input, "status", "pending") as ClaimStatus;
      for (const entry of mileageRows) if (ids.includes(entry.id)) entry.status = status;
      return ok({ updated: ids.length, skipped: 0 });
    }],
    ["POST", "/api/v1/mileage/bulk-delete", ({ body }) => {
      const input = (body ?? {}) as Body;
      const ids = (Array.isArray(input.ids) ? input.ids : []).map(Number);
      mileageRows = mileageRows.filter((m) => !ids.includes(m.id));
      return ok({ updated: ids.length, skipped: 0 });
    }],
    // --- GPS ---
    ["POST", "/api/v1/mileage/gps/start", ({ body }) => {
      const input = (body ?? {}) as Body;
      const id = nextId(tracks);
      const track: MileageTrack = {
        id, expense_id: null, user_id: 1,
        start_location: text(input, "location") || null,
        end_location: null,
        start_latitude: nullableNum(input, "latitude"),
        start_longitude: nullableNum(input, "longitude"),
        end_latitude: null, end_longitude: null,
        distance_km: null, distance_miles: null, track_points: [],
        started_at: now(), ended_at: null, duration_seconds: null,
        method: "gps", notes: null, created_at: now(), updated_at: now(),
      };
      tracks.push(track);
      return ok({ success: true, track_id: id, track }, 201);
    }],
    ["POST", "/api/v1/mileage/gps/:track_id/point", ({ params, body }) => {
      const track = tracks.find((t) => t.id === Number(params.track_id));
      if (!track) return problem(404, "Track not found");
      const input = (body ?? {}) as Body;
      const point: TrackPoint = { lat: num(input, "latitude"), lng: num(input, "longitude"), timestamp: now() };
      track.track_points = [...(track.track_points ?? []), point];
      return ok({ success: true, track });
    }],
    ["POST", "/api/v1/mileage/gps/:track_id/stop", ({ params, body }) => {
      const track = tracks.find((t) => t.id === Number(params.track_id));
      if (!track) return problem(404, "Track not found");
      if (track.ended_at) return problem(400, "Tracking already stopped");
      const input = (body ?? {}) as Body;
      track.end_latitude = nullableNum(input, "latitude");
      track.end_longitude = nullableNum(input, "longitude");
      track.end_location = text(input, "location") || null;
      track.ended_at = now();
      track.duration_seconds = 0;
      const km = track.track_points && track.track_points.length > 1 ? round2(1.11 * (track.track_points.length - 1)) : 0;
      track.distance_km = km;
      track.distance_miles = round2(km * 0.621371);
      return ok({ success: true, track, distance_km: track.distance_km, distance_miles: track.distance_miles });
    }],
    ["POST", "/api/v1/mileage/gps/:track_id/expense", ({ params, body }) => {
      const track = tracks.find((t) => t.id === Number(params.track_id));
      if (!track) return problem(404, "Track not found");
      if (!track.ended_at) return problem(400, "Tracking must be stopped before creating expense");
      const input = (body ?? {}) as Body;
      const rate = num(input, "rate_per_km", 0.5) || 0.5;
      const amount = round2((track.distance_km ?? 0) * rate);
      const expense: ExpenseRef = {
        id: 200 + track.id,
        user_id: track.user_id,
        project_id: idOrNull(input, "project_id"),
        client_id: null,
        title: `Mileage: ${track.start_location ?? "Start"} → ${track.end_location ?? "End"}`,
        category: "travel",
        amount,
        currency_code: "EUR",
        expense_date: day(0),
        description: `Mileage: ${track.start_location ?? "Start"} → ${track.end_location ?? "End"}`,
        notes: `GPS tracked: ${track.distance_km ?? 0}km (${track.distance_miles ?? 0} miles)`,
        status: "pending",
      };
      track.expense_id = expense.id;
      return ok({ success: true, expense, track });
    }],
    // --- Per diem ---
    ["GET", "/api/v1/per-diems", ({ query }) => pageReply(filteredClaims(query), query, "per_diems")],
    ["GET", "/api/v1/per-diems/summary", ({ query }) => {
      const approved = filteredClaims(query).filter((c) => c.status === "approved" || c.status === "reimbursed");
      return ok({
        total_claims: filteredClaims(query).length,
        total_amount: round2(approved.reduce((sum, c) => sum + (c.calculated_amount ?? 0), 0)),
      });
    }],
    ["GET", "/api/v1/per-diems/choices", () => ok({ projects, clients, currencies })],
    ["GET", "/api/v1/per-diems/:id", ({ params }) => {
      const claim = findClaim(params.id);
      return claim ? ok({ per_diem: claim }) : problem(404, "Per diem claim not found");
    }],
    ["POST", "/api/v1/per-diems/calculate-days", ({ body }) => {
      const input = (body ?? {}) as Body;
      return ok(calculateDays(text(input, "start_date"), text(input, "end_date"), text(input, "departure_time"), text(input, "return_time")));
    }],
    ["POST", "/api/v1/per-diems", ({ body }) => {
      const input = (body ?? {}) as Body;
      const missing = ["trip_purpose", "start_date", "end_date", "country"].filter((f) => !text(input, f));
      if (missing.length) return problem(400, `Missing required fields: ${missing.join(", ")}`);
      const start = text(input, "start_date");
      const end = text(input, "end_date");
      if (end < start) return problem(400, "Invalid date range", { fields: { end_date: "Invalid date range" } });
      const country = text(input, "country");
      const city = text(input, "city") || null;
      const rate = rateFor(country, city ?? "", start);
      const fullRate = nullableNum(input, "full_day_rate") ?? rate?.full_day_rate ?? null;
      const halfRate = nullableNum(input, "half_day_rate") ?? rate?.half_day_rate ?? null;
      if (fullRate === null || halfRate === null) {
        const message = "No per diem rate found for this location. Please configure rates first.";
        return problem(400, message, { fields: { country: message } });
      }
      const auto = Boolean(input.auto_calculate_days);
      const days = auto
        ? calculateDays(start, end, text(input, "departure_time"), text(input, "return_time"))
        : { full_days: num(input, "full_days"), half_days: num(input, "half_days") };
      const projectId = idOrNull(input, "project_id");
      const clientId = idOrNull(input, "client_id");
      const claim = makePerDiem({
        id: nextId(claims),
        trip_purpose: text(input, "trip_purpose"),
        description: text(input, "description") || null,
        start_date: start,
        end_date: end,
        departure_time: text(input, "departure_time") ? `${text(input, "departure_time")}:00`.slice(0, 8) : null,
        return_time: text(input, "return_time") ? `${text(input, "return_time")}:00`.slice(0, 8) : null,
        country,
        city,
        full_days: days.full_days,
        half_days: days.half_days,
        total_days: days.full_days + days.half_days * 0.5,
        trip_duration: Math.round((Date.parse(`${end}T00:00:00Z`) - Date.parse(`${start}T00:00:00Z`)) / 86400000) + 1,
        breakfast_provided: num(input, "breakfast_provided"),
        lunch_provided: num(input, "lunch_provided"),
        dinner_provided: num(input, "dinner_provided"),
        full_day_rate: fullRate,
        half_day_rate: halfRate,
        breakfast_deduction: nullableNum(input, "breakfast_deduction") ?? rate?.breakfast_rate ?? null,
        lunch_deduction: nullableNum(input, "lunch_deduction") ?? rate?.lunch_rate ?? null,
        dinner_deduction: nullableNum(input, "dinner_deduction") ?? rate?.dinner_rate ?? null,
        currency_code: text(input, "currency_code", rate?.currency_code ?? "EUR").toUpperCase(),
        notes: text(input, "notes") || null,
        per_diem_rate_id: rate?.id ?? null,
        project_id: projectId,
        client_id: clientId,
        project: projects.find((p) => p.id === projectId)?.name ?? null,
        client: clients.find((c) => c.id === clientId)?.name ?? null,
      });
      claim.calculated_amount = calcAmount(claim);
      if (input.create_expense) {
        claim.expense_id = 100 + claim.id;
        claim.expense_title = `Per Diem: ${claim.city ? `${claim.city}, ` : ""}${claim.country}`;
        claim.expense_amount = claim.calculated_amount;
      }
      claims = [claim, ...claims];
      return ok({ message: "Per diem created successfully", per_diem: claim }, 201);
    }],
    ["PUT", "/api/v1/per-diems/:id", ({ params, body }) => {
      const claim = findClaim(params.id);
      if (!claim) return problem(404, "Per diem claim not found");
      const input = (body ?? {}) as Body;
      if ("trip_purpose" in input) claim.trip_purpose = text(input, "trip_purpose");
      if ("description" in input) claim.description = text(input, "description") || null;
      if ("start_date" in input) claim.start_date = text(input, "start_date", claim.start_date);
      if ("end_date" in input) claim.end_date = text(input, "end_date", claim.end_date);
      if ("country" in input) claim.country = text(input, "country");
      if ("city" in input) claim.city = text(input, "city") || null;
      if ("departure_time" in input) claim.departure_time = text(input, "departure_time") ? `${text(input, "departure_time")}:00`.slice(0, 8) : null;
      if ("return_time" in input) claim.return_time = text(input, "return_time") ? `${text(input, "return_time")}:00`.slice(0, 8) : null;
      if ("full_days" in input) claim.full_days = num(input, "full_days", claim.full_days);
      if ("half_days" in input) claim.half_days = num(input, "half_days", claim.half_days);
      if ("breakfast_provided" in input) claim.breakfast_provided = num(input, "breakfast_provided", claim.breakfast_provided);
      if ("lunch_provided" in input) claim.lunch_provided = num(input, "lunch_provided", claim.lunch_provided);
      if ("dinner_provided" in input) claim.dinner_provided = num(input, "dinner_provided", claim.dinner_provided);
      if ("notes" in input) claim.notes = text(input, "notes") || null;
      if ("status" in input) claim.status = text(input, "status", claim.status) as ClaimStatus;
      if ("project_id" in input) {
        claim.project_id = idOrNull(input, "project_id");
        claim.project = projects.find((p) => p.id === claim.project_id)?.name ?? null;
      }
      if ("client_id" in input) {
        claim.client_id = idOrNull(input, "client_id");
        claim.client = clients.find((c) => c.id === claim.client_id)?.name ?? null;
      }
      claim.total_days = claim.full_days + claim.half_days * 0.5;
      claim.calculated_amount = calcAmount(claim);
      claim.updated_at = now();
      return ok({ message: "Per diem updated successfully", per_diem: claim });
    }],
    ["POST", "/api/v1/per-diems/:id/delete", ({ params }) => {
      if (!findClaim(params.id)) return problem(404, "Per diem claim not found");
      claims = claims.filter((c) => c.id !== Number(params.id));
      return ok({ message: "Per diem claim deleted successfully" });
    }],
    ["POST", "/api/v1/per-diems/:id/approve", ({ params, body }) => {
      const claim = findClaim(params.id);
      if (!claim) return problem(404, "Per diem claim not found");
      if (claim.status !== "pending") return problem(409, "Only pending per diem claims can be approved");
      claim.status = "approved";
      claim.approved_by = 1;
      claim.approver = "admin1";
      claim.approved_at = now();
      const notes = text((body ?? {}) as Body, "approval_notes");
      if (notes) claim.notes = `${claim.notes ?? ""}\n\nApproval notes: ${notes}`;
      return ok({ message: "Per diem claim approved successfully", per_diem: claim });
    }],
    ["POST", "/api/v1/per-diems/:id/reject", ({ params, body }) => {
      const claim = findClaim(params.id);
      if (!claim) return problem(404, "Per diem claim not found");
      const reason = text((body ?? {}) as Body, "rejection_reason");
      if (!reason) return problem(400, "Rejection reason is required", { fields: { rejection_reason: "Rejection reason is required" } });
      claim.status = "rejected";
      claim.rejection_reason = reason;
      claim.approver = "admin1";
      claim.approved_at = now();
      return ok({ message: "Per diem claim rejected", per_diem: claim });
    }],
    ["POST", "/api/v1/per-diems/:id/reimburse", ({ params }) => {
      const claim = findClaim(params.id);
      if (!claim) return problem(404, "Per diem claim not found");
      claim.status = "reimbursed";
      claim.reimbursed = true;
      claim.reimbursed_at = now();
      return ok({ message: "Per diem claim marked as reimbursed", per_diem: claim });
    }],
    ["POST", "/api/v1/per-diems/bulk-status", ({ body }) => {
      const input = (body ?? {}) as Body;
      const ids = (Array.isArray(input.ids) ? input.ids : []).map(Number);
      const status = text(input, "status", "pending") as ClaimStatus;
      for (const claim of claims) if (ids.includes(claim.id)) claim.status = status;
      return ok({ updated: ids.length, skipped: 0 });
    }],
    ["POST", "/api/v1/per-diems/bulk-delete", ({ body }) => {
      const input = (body ?? {}) as Body;
      const ids = (Array.isArray(input.ids) ? input.ids : []).map(Number);
      claims = claims.filter((c) => !ids.includes(c.id));
      return ok({ updated: ids.length, skipped: 0 });
    }],
    // --- Per diem rates ---
    ["GET", "/api/v1/per-diem-rates", ({ query }) => pageReply(rates.filter((r) => r.is_active), query, "rates")],
    ["GET", "/api/v1/per-diem-rates/search", ({ query }) => {
      const country = (query.get("country") ?? "").trim();
      if (!country) return problem(400, "Country is required");
      const date = (query.get("date") ?? "").trim() || day(0);
      const found = rateFor(country, (query.get("city") ?? "").trim(), date);
      return found ? ok(found) : problem(404, "No rate found for this location");
    }],
    ["GET", "/api/v1/per-diem-rates/:id", ({ params }) => {
      const rate = findRate(params.id);
      return rate ? ok(rate) : problem(404, "Per diem rate not found");
    }],
    ["POST", "/api/v1/per-diem-rates", ({ body }) => {
      const input = (body ?? {}) as Body;
      const missing = ["country", "full_day_rate", "half_day_rate", "effective_from"].filter((f) => !text(input, f));
      if (missing.length) return problem(400, `Missing required fields: ${missing.join(", ")}`);
      const rate = makeRate({
        id: nextId(rates),
        country: text(input, "country"),
        city: text(input, "city") || null,
        full_day_rate: num(input, "full_day_rate"),
        half_day_rate: num(input, "half_day_rate"),
        breakfast_rate: nullableNum(input, "breakfast_rate"),
        lunch_rate: nullableNum(input, "lunch_rate"),
        dinner_rate: nullableNum(input, "dinner_rate"),
        incidental_rate: nullableNum(input, "incidental_rate"),
        currency_code: text(input, "currency_code", "EUR").toUpperCase(),
        effective_from: text(input, "effective_from"),
        effective_to: text(input, "effective_to") || null,
        is_active: input.is_active !== false,
        notes: text(input, "notes") || null,
      });
      rates = [...rates, rate];
      return ok({ message: "Per diem rate created successfully", rate }, 201);
    }],
    ["PUT", "/api/v1/per-diem-rates/:id", ({ params, body }) => {
      const rate = findRate(params.id);
      if (!rate) return problem(404, "Per diem rate not found");
      const input = (body ?? {}) as Body;
      if ("country" in input) rate.country = text(input, "country");
      if ("city" in input) rate.city = text(input, "city") || null;
      if ("full_day_rate" in input) rate.full_day_rate = num(input, "full_day_rate");
      if ("half_day_rate" in input) rate.half_day_rate = num(input, "half_day_rate");
      if ("breakfast_rate" in input) rate.breakfast_rate = nullableNum(input, "breakfast_rate");
      if ("lunch_rate" in input) rate.lunch_rate = nullableNum(input, "lunch_rate");
      if ("dinner_rate" in input) rate.dinner_rate = nullableNum(input, "dinner_rate");
      if ("incidental_rate" in input) rate.incidental_rate = nullableNum(input, "incidental_rate");
      if ("currency_code" in input) rate.currency_code = text(input, "currency_code", rate.currency_code).toUpperCase();
      if ("effective_from" in input) rate.effective_from = text(input, "effective_from", rate.effective_from);
      if ("effective_to" in input) rate.effective_to = text(input, "effective_to") || null;
      if ("is_active" in input) rate.is_active = Boolean(input.is_active);
      if ("notes" in input) rate.notes = text(input, "notes") || null;
      rate.updated_at = now();
      return ok({ message: "Per diem rate updated successfully", rate });
    }],
    ["DELETE", "/api/v1/per-diem-rates/:id", ({ params }) => {
      const rate = findRate(params.id);
      if (!rate) return problem(404, "Per diem rate not found");
      const used = claims.filter((c) => c.per_diem_rate_id === rate.id).length;
      if (used > 0) return problem(409, `Cannot delete rate: It is being used by ${used} per diem claim(s). Deactivate it instead.`);
      rates = rates.filter((r) => r.id !== rate.id);
      return ok({ message: "Per diem rate deleted successfully" });
    }],
  ];
}
