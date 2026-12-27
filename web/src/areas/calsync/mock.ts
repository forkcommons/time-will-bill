// The pretend program for this area: used by `npm run dev`, the walk and tests.
import { ok, paged, problem, type MockRoute } from "../../../mock/handle.ts";
import type {
  AcceptAllResult,
  AcceptedProposal,
  Choices,
  Integration,
  IntegrationDetail,
  Proposal,
  SyncEvent,
  SyncResult,
  SyncSettings,
  TestResult,
} from "./types/index.ts";

const T0 = "2026-03-01T08:00:00Z";

function settings(over: Partial<SyncSettings> = {}): SyncSettings {
  return {
    sync_direction: "bidirectional",
    lookback_days: 30,
    lookahead_days: 7,
    sync_interval: 60,
    auto_sync: true,
    default_project_id: 1,
    calendar_id: "primary",
    calendar_name: "Work Calendar",
    server_url: null,
    calendar_url: null,
    verify_ssl: true,
    trusted_cert_fingerprint: null,
    trusted_cert_address: null,
    feed_url: null,
    file_name: null,
    file_path: null,
    username: null,
    email: "synced@example.test",
    ...over,
  };
}

function text(value: unknown): string | null {
  if (value === null || value === undefined) return null;
  const s = String(value).trim();
  return s === "" ? null : s;
}

function num(value: unknown, fallback: number): number {
  const n = Number(value);
  return Number.isFinite(n) && String(value).trim() !== "" ? n : fallback;
}

export function mock(): MockRoute[] {
  const google: Integration = {
    id: 1,
    user_id: 1,
    provider: "google",
    calendar_id: "primary",
    calendar_name: "Work Calendar",
    sync_settings: settings(),
    is_active: true,
    last_sync_at: "2026-03-04T09:30:00Z",
    last_sync_status: "success",
    last_sync_error: null,
    has_credentials: true,
    created_at: T0,
    updated_at: T0,
  };
  const caldav: Integration = {
    id: 2,
    user_id: 1,
    provider: "caldav",
    calendar_id: null,
    calendar_name: "Team calendar",
    sync_settings: settings({
      sync_direction: "calendar_to_time_tracker",
      lookback_days: 90,
      auto_sync: false,
      default_project_id: null,
      calendar_id: null,
      calendar_name: "Team calendar",
      server_url: "https://mail.example.test/dav",
      calendar_url: "https://mail.example.test/dav/ann/Calendar/",
      username: "ann",
      email: null,
    }),
    is_active: true,
    last_sync_at: "2026-03-03T18:00:00Z",
    last_sync_status: "partial",
    last_sync_error: "One event could not be read.",
    has_credentials: true,
    created_at: T0,
    updated_at: T0,
  };
  let integrations: Integration[] = [google, caldav];
  const events: Record<number, SyncEvent[]> = {
    1: [
      {
        id: 2,
        integration_id: 1,
        event_type: "time_entry_created",
        time_entry_id: 12,
        calendar_event_id: "g0",
        direction: "from_calendar",
        status: "synced",
        error_message: null,
        created_at: "2026-03-04T09:30:00Z",
        synced_at: "2026-03-04T09:30:00Z",
      },
      {
        id: 1,
        integration_id: 1,
        event_type: "sync",
        time_entry_id: null,
        calendar_event_id: null,
        direction: "from_calendar",
        status: "synced",
        error_message: null,
        created_at: "2026-03-04T09:30:00Z",
        synced_at: "2026-03-04T09:30:00Z",
      },
    ],
    2: [
      {
        id: 3,
        integration_id: 2,
        event_type: "sync",
        time_entry_id: null,
        calendar_event_id: null,
        direction: "from_calendar",
        status: "partial",
        error_message: "One event could not be read.",
        created_at: "2026-03-03T18:00:00Z",
        synced_at: "2026-03-03T18:00:00Z",
      },
    ],
  };
  const proposals: Proposal[] = [
    {
      id: 1,
      integration_id: 2,
      user_id: 1,
      provider: "caldav",
      calendar_name: "Team calendar",
      external_id: "m1",
      title: "Client meeting",
      description: "Kick-off for the new project",
      location: "Room 2",
      start_time: "2026-03-04T09:00:00Z",
      end_time: "2026-03-04T10:00:00Z",
      duration_seconds: 3600,
      all_day: false,
      status: "proposed",
      time_entry_id: null,
      created_at: T0,
      updated_at: T0,
    },
    {
      id: 2,
      integration_id: 1,
      user_id: 1,
      provider: "google",
      calendar_name: "Work Calendar",
      external_id: "g1",
      title: "Board meeting",
      description: "Quarterly review of hours and bills",
      location: "HQ",
      start_time: "2026-03-05T11:00:00Z",
      end_time: "2026-03-05T12:00:00Z",
      duration_seconds: 3600,
      all_day: false,
      status: "proposed",
      time_entry_id: null,
      created_at: T0,
      updated_at: T0,
    },
    {
      id: 3,
      integration_id: 1,
      user_id: 1,
      provider: "google",
      calendar_name: "Work Calendar",
      external_id: "g0",
      title: "Follow-up",
      description: null,
      location: null,
      start_time: "2026-03-03T11:00:00Z",
      end_time: "2026-03-03T12:30:00Z",
      duration_seconds: 5400,
      all_day: false,
      status: "accepted",
      time_entry_id: 12,
      created_at: T0,
      updated_at: T0,
    },
    {
      id: 4,
      integration_id: 2,
      user_id: 1,
      provider: "caldav",
      calendar_name: "Team calendar",
      external_id: "m0",
      title: "Old meeting",
      description: null,
      location: null,
      start_time: "2026-03-02T08:00:00Z",
      end_time: "2026-03-02T08:30:00Z",
      duration_seconds: 1800,
      all_day: false,
      status: "dismissed",
      time_entry_id: null,
      created_at: T0,
      updated_at: T0,
    },
  ];
  let nextEntryId = 13;
  let nextIntegrationId = 3;
  const choices: Choices = {
    projects: [
      { id: 1, name: "Harbour lease" },
      { id: 2, name: "Website" },
    ],
  };
  const findIntegration = (id: string | undefined) => integrations.find((i) => i.id === Number(id));
  const findProposal = (id: string | undefined) => proposals.find((p) => p.id === Number(id));
  const missingIntegration = () => problem(404, "Calendar integration not found");
  const missingProposal = () => problem(404, "Proposed hours not found");
  const saveSettings = (target: Integration, input: Record<string, unknown>, provider = target.provider) => {
    const current = target.sync_settings;
    const direction = text(input.sync_direction) ?? current.sync_direction;
    target.sync_settings = {
      ...current,
      sync_direction:
        direction === "import"
          ? "calendar_to_time_tracker"
          : direction === "export"
            ? "time_tracker_to_calendar"
            : direction === "both"
              ? "bidirectional"
              : direction,
      lookback_days: num(input.lookback_days, current.lookback_days),
      lookahead_days: num(input.lookahead_days, current.lookahead_days),
      sync_interval: num(input.sync_interval, current.sync_interval),
      auto_sync: input.auto_sync === undefined ? current.auto_sync : Boolean(input.auto_sync),
      verify_ssl: input.verify_ssl === undefined ? current.verify_ssl : Boolean(input.verify_ssl),
      default_project_id:
        input.default_project_id === undefined
          ? current.default_project_id
          : input.default_project_id === null || input.default_project_id === ""
            ? null
            : Number(input.default_project_id),
      calendar_id: input.calendar_id === undefined ? current.calendar_id : text(input.calendar_id),
      calendar_name: input.calendar_name === undefined ? current.calendar_name : text(input.calendar_name),
      server_url: input.server_url === undefined ? current.server_url : text(input.server_url),
      calendar_url: input.calendar_url === undefined ? current.calendar_url : text(input.calendar_url),
      feed_url: input.feed_url === undefined ? current.feed_url : text(input.feed_url),
      username: input.username === undefined ? current.username : text(input.username),
    };
    target.calendar_id = target.sync_settings.calendar_id;
    target.calendar_name = target.sync_settings.calendar_name;
    if (provider !== target.provider) target.provider = provider;
    target.updated_at = "2026-03-04T10:00:00Z";
    target.has_credentials = provider === "caldav" || target.has_credentials;
    return target;
  };
  const makeIntegration = (provider: Integration["provider"], input: Record<string, unknown>, id: number): Integration => ({
    id,
    user_id: 1,
    provider,
    calendar_id: null,
    calendar_name: text(input.calendar_name),
    sync_settings: settings({
      sync_direction: "calendar_to_time_tracker",
      lookback_days: num(input.lookback_days, 90),
      lookahead_days: num(input.lookahead_days, 7),
      sync_interval: num(input.sync_interval, 60),
      auto_sync: Boolean(input.auto_sync),
      default_project_id: input.default_project_id ? Number(input.default_project_id) : null,
      calendar_id: null,
      calendar_name: text(input.calendar_name),
      server_url: text(input.server_url),
      calendar_url: text(input.calendar_url),
      feed_url: text(input.feed_url),
      username: text(input.username),
      email: null,
    }),
    is_active: true,
    last_sync_at: null,
    last_sync_status: null,
    last_sync_error: null,
    has_credentials: provider === "caldav",
    created_at: T0,
    updated_at: T0,
  });

  return [
    ["GET", "/api/v1/calendar-integrations/choices", () => ok(choices)],
    ["GET", "/api/v1/calendar-integrations/google/connect", () =>
      ok({ authorization_url: "https://accounts.google.com/o/oauth2/v2/auth?client_id=mock", state: "mock-state" }),
    ],
    ["GET", "/api/v1/calendar-integrations/outlook/connect", () =>
      ok({ authorization_url: "https://login.microsoftonline.com/common/oauth2/v2.0/authorize?client_id=mock", state: "mock-state" }),
    ],
    ["GET", "/api/v1/calendar-integrations", ({ query }) => {
      const provider = query.get("provider");
      return ok(paged(integrations.filter((i) => !provider || i.provider === provider), query));
    }],
    ["POST", "/api/v1/calendar-integrations/caldav", ({ body }) => {
      const input = (body ?? {}) as Record<string, unknown>;
      const existing = integrations.find((i) => i.provider === "caldav");
      if (existing) return ok({ integration: saveSettings(existing, input) });
      const made = makeIntegration("caldav", input, nextIntegrationId++);
      integrations = [...integrations, made];
      return ok({ integration: made });
    }],
    ["POST", "/api/v1/calendar-integrations/ics-feed", ({ body }) => {
      const input = (body ?? {}) as Record<string, unknown>;
      if (!text(input.feed_url)) return problem(400, "Feed URL is required.", { fields: { feed_url: "Feed URL is required." } });
      const existing = integrations.find((i) => i.provider === "ics_feed");
      if (existing) return ok({ integration: saveSettings(existing, input) });
      const made = makeIntegration("ics_feed", input, nextIntegrationId++);
      integrations = [...integrations, made];
      return ok({ integration: made });
    }],
    ["POST", "/api/v1/calendar-integrations/ics-file", ({ body }) => {
      const input = (body ?? {}) as Record<string, unknown>;
      const existing = integrations.find((i) => i.provider === "ics_file");
      if (existing) {
        const saved = saveSettings(existing, input);
        saved.sync_settings.file_name = "team.ics";
        return ok({ integration: saved });
      }
      const made = makeIntegration("ics_file", input, nextIntegrationId++);
      made.sync_settings.file_name = "team.ics";
      integrations = [...integrations, made];
      return ok({ integration: made });
    }],
    ["GET", "/api/v1/calendar-integrations/:id/certificate", ({ params }) => {
      const integration = findIntegration(params.id);
      if (!integration) return missingIntegration();
      const address = "mail.example.test:443";
      const fingerprint = "AA:BB:CC:DD:EE:FF:00:11:22:33:44:55:66:77:88:99:AA:BB:CC:DD:EE:FF:00:11:22:33:44:55:66:77:88:99";
      return ok({
        address,
        fingerprint,
        trusted_fingerprint:
          integration.sync_settings.trusted_cert_address === address
            ? integration.sync_settings.trusted_cert_fingerprint
            : null,
      });
    }],
    ["POST", "/api/v1/calendar-integrations/:id/trust-certificate", ({ params, body }) => {
      const integration = findIntegration(params.id);
      if (!integration) return missingIntegration();
      const fingerprint = String((body as { fingerprint?: string } | null)?.fingerprint ?? "");
      const address = "mail.example.test:443";
      integration.sync_settings.trusted_cert_fingerprint = fingerprint.replace(/:/g, "").toLowerCase();
      integration.sync_settings.trusted_cert_address = address;
      return ok({ integration, address, fingerprint });
    }],
    ["GET", "/api/v1/calendar-integrations/:id", ({ params }) => {
      const integration = findIntegration(params.id);
      if (!integration) return missingIntegration();
      const detail: IntegrationDetail = { integration, sync_events: events[integration.id] ?? [] };
      return ok(detail);
    }],
    ["PUT", "/api/v1/calendar-integrations/:id", ({ params, body }) => {
      const integration = findIntegration(params.id);
      if (!integration) return missingIntegration();
      const input = (body ?? {}) as Record<string, unknown>;
      const saved = saveSettings(integration, input);
      if (input.is_active !== undefined) saved.is_active = Boolean(input.is_active);
      return ok({ integration: saved });
    }],
    ["POST", "/api/v1/calendar-integrations/:id/disconnect", ({ params }) => {
      if (!findIntegration(params.id)) return missingIntegration();
      integrations = integrations.filter((i) => i.id !== Number(params.id));
      return ok({ ok: true });
    }],
    ["DELETE", "/api/v1/calendar-integrations/:id", ({ params }) => {
      if (!findIntegration(params.id)) return missingIntegration();
      integrations = integrations.filter((i) => i.id !== Number(params.id));
      return ok({ ok: true });
    }],
    ["POST", "/api/v1/calendar-integrations/:id/test", ({ params }) => {
      const integration = findIntegration(params.id);
      if (!integration) return missingIntegration();
      const result: TestResult = {
        success: true,
        message: "Connected (2 calendars)",
        calendars: [
          { id: "primary", name: "Primary", primary: true },
          { id: "team", name: "Team", primary: false },
        ],
      };
      return ok(result);
    }],
    ["POST", "/api/v1/calendar-integrations/:id/sync", ({ params }) => {
      const integration = findIntegration(params.id);
      if (!integration) return missingIntegration();
      integration.last_sync_at = "2026-03-04T10:00:00Z";
      integration.last_sync_status = "success";
      integration.last_sync_error = null;
      const event: SyncEvent = {
        id: 99,
        integration_id: integration.id,
        event_type: "sync",
        time_entry_id: null,
        calendar_event_id: null,
        direction: "from_calendar",
        status: "synced",
        error_message: null,
        created_at: "2026-03-04T10:00:00Z",
        synced_at: "2026-03-04T10:00:00Z",
      };
      events[integration.id] = [event, ...(events[integration.id] ?? [])];
      const result: SyncResult = {
        success: true,
        ok: true,
        message: "Sync completed. 1 proposed hours, 2 skipped, 1 exported.",
        integration_id: integration.id,
        sync_event_id: event.id,
        time_entry_id: null,
        sync_event: event,
        imported: 1,
        proposed: 1,
        skipped: 2,
        exported: 1,
        errors: [],
      };
      return ok(result);
    }],
    ["GET", "/api/v1/calendar-proposals", ({ query }) => {
      const status = query.get("status");
      const integrationId = query.get("integration_id");
      const q = (query.get("q") ?? "").toLowerCase();
      const all = proposals.filter(
        (p) =>
          (!status || p.status === status) &&
          (!integrationId || p.integration_id === Number(integrationId)) &&
          (!q || p.title.toLowerCase().includes(q) || (p.description ?? "").toLowerCase().includes(q)),
      );
      return ok(paged(all, query));
    }],
    ["POST", "/api/v1/calendar-proposals/accept-all", ({ body }) => {
      const raw = (body as { integration_id?: number | string | null } | null)?.integration_id;
      const integrationId = raw === undefined || raw === null || raw === "" ? null : Number(raw);
      const ids: number[] = [];
      for (const proposal of proposals) {
        if (proposal.status !== "proposed") continue;
        if (integrationId !== null && proposal.integration_id !== integrationId) continue;
        proposal.status = "accepted";
        proposal.time_entry_id = nextEntryId++;
        ids.push(proposal.time_entry_id);
      }
      const result: AcceptAllResult = { accepted: ids.length, time_entry_ids: ids, integration_id: integrationId };
      return ok(result);
    }],
    ["POST", "/api/v1/calendar-proposals/:id/accept", ({ params }) => {
      const proposal = findProposal(params.id);
      if (!proposal) return missingProposal();
      if (proposal.status === "accepted") {
        return problem(409, "This meeting already became a time entry.", { code: "already_accepted", time_entry_id: proposal.time_entry_id });
      }
      if (proposal.status === "dismissed") {
        return problem(409, "This meeting was dismissed and cannot become a time entry.", { code: "dismissed" });
      }
      proposal.status = "accepted";
      proposal.time_entry_id = nextEntryId++;
      proposal.updated_at = "2026-03-04T10:00:00Z";
      const result: AcceptedProposal = { proposal, time_entry_id: proposal.time_entry_id };
      return ok(result);
    }],
    ["POST", "/api/v1/calendar-proposals/:id/dismiss", ({ params }) => {
      const proposal = findProposal(params.id);
      if (!proposal) return missingProposal();
      if (proposal.status === "accepted") {
        return problem(409, "This meeting already became a time entry.", { code: "already_accepted" });
      }
      proposal.status = "dismissed";
      proposal.updated_at = "2026-03-04T10:00:00Z";
      return ok({ proposal });
    }],
  ];
}
