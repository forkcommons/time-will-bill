// The pretend doors of the frame for `npm run dev`, the walk and tests.
import { ok, problem, type MockRoute } from "../../../mock/handle.ts";
import { mergedShortcuts, type ShortcutConfig } from "./keys.ts";

interface Notice {
  kind: string;
  title: string;
  message: string;
  type: string;
  priority: string;
  action?: { label: string; url: string };
}

interface Switch {
  key: string;
  label: string;
  value: boolean;
}

export function mock(): MockRoute[] {
  let notices: Notice[] = [
    {
      kind: "no_tracking_today",
      title: "No time logged yet",
      message: "You have not tracked anything today. Start a timer or add an entry.",
      type: "info",
      priority: "normal",
    },
  ];
  let switches: Switch[] = [
    { key: "ui_show_weekly_goals", label: "Show Weekly goals in the menu", value: true },
    { key: "ui_show_expenses", label: "Show Expenses in the menu", value: true },
  ];
  let overrides: Record<string, string> = {};
  let timer: {
    id: number;
    project_name: string | null;
    project_id: number | null;
    client_name: string | null;
    start_time: string;
    current_duration: number;
    paused: boolean;
  } | null = {
    id: 1,
    project_name: "Example project",
    project_id: 1,
    client_name: "Example Client",
    start_time: "2026-03-04T09:00:00Z",
    current_duration: 3725,
    paused: false,
  };
  const status = () => ({ active: timer !== null, timer, idle_timeout_minutes: 30, idle_unanswered_action: "review" });
  const config = (): ShortcutConfig => ({ shortcuts: mergedShortcuts(overrides), overrides });
  return [
    [
      "GET",
      "/api/v1/notifications",
      () =>
        ok({
          notifications: notices,
          meta: {
            max_per_day: 2,
            scheduler_slot_minutes: 30,
            long_timer_hours: 4,
            local_date: "2026-03-04",
            enabled: true,
            no_tracking_after: "16:00",
            summary_at: "18:00",
            end_of_day_at: "17:00",
            missed_clock_in_at: "09:30",
            browser_push: false,
          },
        }),
    ],
    [
      "POST",
      "/api/v1/notifications/dismiss",
      ({ body }) => {
        const kind = (body as { kind?: string }).kind;
        notices = notices.filter((n) => n.kind !== kind);
        return ok({ success: true });
      },
    ],
    ["GET", "/api/v1/settings/menu", () => ok({ switches })],
    [
      "PUT",
      "/api/v1/settings/menu",
      ({ body }) => {
        const wanted = body as Record<string, boolean>;
        switches = switches.map((s) => (s.key in wanted ? { ...s, value: Boolean(wanted[s.key]) } : s));
        return ok({ switches });
      },
    ],
    ["GET", "/api/v1/settings/keyboard-shortcuts", () => ok(config())],
    [
      "POST",
      "/api/v1/settings/keyboard-shortcuts",
      ({ body }) => {
        const input = (body as { overrides?: Record<string, string> }).overrides ?? {};
        overrides = { ...input };
        return ok(config());
      },
    ],
    [
      "POST",
      "/api/v1/settings/keyboard-shortcuts/reset",
      () => {
        overrides = {};
        return ok(config());
      },
    ],
    ["GET", "/api/v1/timer/status", () => ok(status())],
    [
      "POST",
      "/api/v1/timer/start",
      () => {
        timer = {
          id: 2,
          project_name: "Example project",
          project_id: 1,
          client_name: "Example Client",
          start_time: new Date().toISOString().slice(0, 19) + "Z",
          current_duration: 0,
          paused: false,
        };
        return ok({ timer }, 201);
      },
    ],
    [
      "POST",
      "/api/v1/timer/pause",
      () => {
        if (!timer) return problem(400, "No active timer");
        timer = { ...timer, paused: true };
        return ok({ timer });
      },
    ],
    [
      "POST",
      "/api/v1/timer/resume",
      () => {
        if (!timer) return problem(400, "No active timer");
        timer = { ...timer, paused: false };
        return ok({ timer });
      },
    ],
    [
      "POST",
      "/api/v1/timer/stop",
      () => {
        if (!timer) return problem(400, "No active timer");
        timer = null;
        return ok({ ok: true });
      },
    ],
  ];
}
