// The pretend program for this area: used by `npm run dev`, the walk and tests.
import { ok, problem, type MockRoute } from "../../../mock/handle.ts";
import type { SavedViewChoice, Schedule } from "./types/index.ts";

const now = "2026-03-04T10:00:00Z";

function nextRun(cadence: string): string {
  if (cadence === "weekly") return "2026-03-09T08:00:00Z";
  if (cadence === "monthly") return "2026-04-01T08:00:00Z";
  return "2026-03-05T08:00:00Z";
}

function textOrNull(value: unknown): string | null {
  if (value === null || value === undefined) return null;
  const text = String(value).trim();
  return text === "" ? null : text;
}

export function mock(): MockRoute[] {
  const views: SavedViewChoice[] = [
    { id: 1, name: "Weekly time by client", scope: "private" },
    { id: 2, name: "Unpaid hours by salesman", scope: "team" },
  ];
  let schedules: Schedule[] = [
    {
      id: 1,
      saved_view_id: 1,
      saved_view_name: "Weekly time by client",
      recipients: "owner@example.test, office@example.test",
      cadence: "weekly",
      cron: null,
      timezone: "UTC",
      next_run_at: "2026-03-09T08:00:00Z",
      last_run_at: "2026-03-02T08:00:00Z",
      active: true,
      split_by_salesman: false,
      salesman_field_name: null,
      email_distribution_mode: "single",
      recipient_email_template: null,
      use_last_month_dates: false,
      created_by: 1,
      created_at: "2026-02-01T09:00:00Z",
      updated_at: "2026-03-02T08:00:00Z",
    },
    {
      id: 2,
      saved_view_id: 2,
      saved_view_name: "Unpaid hours by salesman",
      recipients: "fallback@example.test",
      cadence: "monthly",
      cron: null,
      timezone: "UTC",
      next_run_at: "2026-04-01T08:00:00Z",
      last_run_at: null,
      active: false,
      split_by_salesman: true,
      salesman_field_name: "salesman",
      email_distribution_mode: "mapping",
      recipient_email_template: null,
      use_last_month_dates: true,
      created_by: 1,
      created_at: "2026-02-10T09:00:00Z",
      updated_at: "2026-02-10T09:00:00Z",
    },
    {
      id: 3,
      saved_view_id: 999,
      saved_view_name: null,
      recipients: "broken@example.test",
      cadence: "daily",
      cron: null,
      timezone: null,
      next_run_at: "2026-03-05T08:00:00Z",
      last_run_at: null,
      active: true,
      split_by_salesman: false,
      salesman_field_name: null,
      email_distribution_mode: "single",
      recipient_email_template: null,
      use_last_month_dates: false,
      created_by: 1,
      created_at: "2026-02-11T09:00:00Z",
      updated_at: "2026-02-11T09:00:00Z",
    },
  ];
  const find = (id: string | undefined) => schedules.find((s) => s.id === Number(id));
  const viewName = (id: number) => views.find((v) => v.id === id)?.name ?? "Unknown";

  return [
    ["GET", "/api/reports/scheduled", () => ok({ schedules: [...schedules].sort((a, b) => String(a.next_run_at).localeCompare(String(b.next_run_at))) })],
    ["GET", "/api/reports/saved-views", () => ok({ saved_views: views })],
    ["POST", "/api/reports/scheduled", ({ body }) => {
      const input = body as Record<string, unknown>;
      const viewId = Number(input.saved_view_id);
      const recipients = String(input.recipients ?? "").trim();
      const cadence = String(input.cadence ?? "").trim();
      if (!viewId || !recipients || !cadence) {
        return problem(400, "Please fill in all required fields.", { success: false });
      }
      const split = Boolean(input.split_by_custom_field);
      const field = textOrNull(input.custom_field_name);
      if (split && !field) {
        return problem(400, "Please specify a custom field name when enabling report iteration.", { success: false });
      }
      const schedule: Schedule = {
        id: Math.max(0, ...schedules.map((s) => s.id)) + 1,
        saved_view_id: viewId,
        saved_view_name: viewName(viewId),
        recipients,
        cadence,
        cron: textOrNull(input.cron),
        timezone: textOrNull(input.timezone),
        next_run_at: nextRun(cadence),
        last_run_at: null,
        active: true,
        split_by_salesman: split,
        salesman_field_name: split ? field : null,
        email_distribution_mode: textOrNull(input.email_distribution_mode) ?? (split ? null : "single"),
        recipient_email_template: textOrNull(input.recipient_email_template),
        use_last_month_dates: Boolean(input.use_last_month_dates),
        created_by: 1,
        created_at: now,
        updated_at: now,
      };
      schedules = [...schedules, schedule];
      return ok({ success: true, schedule });
    }],
    ["DELETE", "/api/reports/scheduled/:schedule_id", ({ params }) => {
      if (!find(params.schedule_id)) return problem(404, "Schedule not found", { success: false });
      schedules = schedules.filter((s) => s.id !== Number(params.schedule_id));
      return ok({ success: true });
    }],
    ["POST", "/api/reports/scheduled/:schedule_id/toggle", ({ params }) => {
      const schedule = find(params.schedule_id);
      if (!schedule) return problem(404, "Schedule not found", { success: false });
      schedule.active = !schedule.active;
      return ok({ success: true, active: schedule.active });
    }],
    ["POST", "/api/reports/scheduled/:schedule_id/trigger", ({ params }) => {
      const schedule = find(params.schedule_id);
      if (!schedule) return problem(404, "Schedule not found", { success: false });
      if (!schedule.active) return problem(400, "Schedule not found or inactive.", { success: false });
      schedule.last_run_at = now;
      return ok({ success: true, message: "Report sent to 2 recipients.", sent_count: 2 });
    }],
    ["PUT", "/api/v1/reports/scheduled/:schedule_id", ({ params, body }) => {
      const schedule = find(params.schedule_id);
      if (!schedule) return problem(404, "Schedule not found.", { success: false });
      const input = body as Record<string, unknown>;
      if ("recipients" in input) schedule.recipients = String(input.recipients ?? "");
      if ("cadence" in input) {
        schedule.cadence = String(input.cadence ?? "");
        schedule.next_run_at = nextRun(schedule.cadence);
      }
      if ("active" in input) schedule.active = Boolean(input.active);
      schedule.updated_at = now;
      return ok({ success: true, message: "Schedule updated successfully.", schedule });
    }],
    ["POST", "/api/v1/reports/scheduled/:schedule_id/delete", ({ params }) => {
      if (!find(params.schedule_id)) return problem(404, "Schedule not found.", { success: false });
      schedules = schedules.filter((s) => s.id !== Number(params.schedule_id));
      return ok({ success: true, message: "Scheduled report deleted successfully." });
    }],
    ["POST", "/api/v1/reports/scheduled/:schedule_id/fix", ({ params }) => {
      const schedule = find(params.schedule_id);
      if (!schedule) return problem(404, "Schedule not found", { success: false });
      schedule.active = true;
      return ok({ success: true, outcome: "reactivated", message: "Scheduled report validated and reactivated." });
    }],
  ];
}
