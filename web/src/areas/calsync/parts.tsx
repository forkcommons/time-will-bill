// Pieces shared by the screens of calendar sync.
import { api, Badge, t, type Field, type Option, type Tone } from "../../kit";
import type { CalendarProvider, ChoiceItem, ProposalStatus } from "./types/index.ts";

export const integrationsApi = "/api/v1/calendar-integrations";
export const proposalsApi = "/api/v1/calendar-proposals";

export const providerTone: Record<CalendarProvider, Tone> = {
  google: "info",
  outlook: "info",
  caldav: "neutral",
  ics_file: "neutral",
  ics_feed: "neutral",
};

export const providerLabel = (provider: CalendarProvider): string => {
  switch (provider) {
    case "google":
      return t("Google Calendar");
    case "outlook":
      return t("Outlook Calendar");
    case "caldav":
      return t("CalDAV");
    case "ics_file":
      return t("ICS file");
    case "ics_feed":
      return t("ICS feed");
  }
};

export function ProviderBadge({ provider }: { provider: CalendarProvider }) {
  return <Badge tone={providerTone[provider]}>{providerLabel(provider)}</Badge>;
}

export const directions = (): Option[] => [
  { value: "calendar_to_time_tracker", label: t("Import only (Calendar → Time Will Bill)") },
  { value: "time_tracker_to_calendar", label: t("Export only (Time Will Bill → Calendar)") },
  { value: "bidirectional", label: t("Bidirectional") },
];

export const directionLabel = (value: string): string =>
  directions().find((d) => d.value === value)?.label ?? value;

export const proposalStatusOptions = (): { value: ProposalStatus; label: string }[] => [
  { value: "proposed", label: t("Proposed") },
  { value: "accepted", label: t("Accepted") },
  { value: "dismissed", label: t("Dismissed") },
];

export const proposalStatusTone: Record<ProposalStatus, Tone> = {
  proposed: "warn",
  accepted: "good",
  dismissed: "neutral",
};

export function ProposalStatusBadge({ status }: { status: ProposalStatus }) {
  return (
    <Badge tone={proposalStatusTone[status]}>
      {proposalStatusOptions().find((s) => s.value === status)?.label ?? status}
    </Badge>
  );
}

export function SyncStatusBadge({ status }: { status: string | null }) {
  if (!status) return <Badge>{t("Never synced")}</Badge>;
  const tone: Tone =
    status === "success" ? "good" : status === "error" ? "bad" : status === "partial" || status === "enter_again" ? "warn" : "neutral";
  const label =
    status === "success"
      ? t("Success")
      : status === "error"
        ? t("Error")
        : status === "partial"
          ? t("Partial")
          : status === "enter_again"
            ? t("Enter again")
            : status;
  return <Badge tone={tone}>{label}</Badge>;
}

/** Starts the OAuth flow of Google or Outlook in the browser. */
export async function startOAuth(provider: "google" | "outlook") {
  const reply = await api.get<{ authorization_url: string }>(`${integrationsApi}/${provider}/connect`);
  window.location.assign(reply.authorization_url);
}

export const projectOptions = (projects: ChoiceItem[]): Option[] =>
  projects.map((p) => ({ value: String(p.id), label: p.name }));

/** The settings fields of one connection. ICS calendars are read only, so they have no direction. */
export function syncFields(
  provider: CalendarProvider,
  projects: ChoiceItem[],
  withActive: boolean,
): Field[] {
  const writable = provider !== "ics_file" && provider !== "ics_feed";
  const fields: Field[] = [];
  if (provider === "caldav") {
    fields.push(
      {
        name: "server_url",
        label: t("CalDAV server URL"),
        type: "text",
        help: t("Base address of the CalDAV server. Nextcloud: https://cloud.example.com/remote.php/dav/. iCloud: https://caldav.icloud.com/. Optional if the calendar URL is given."),
      },
      {
        name: "calendar_url",
        label: t("Calendar URL"),
        type: "text",
        help: t("Direct address of the calendar collection. Optional if the server URL is given."),
      },
      {
        name: "username",
        label: t("Username"),
        type: "text",
        help: t("Your CalDAV username, usually your e-mail address."),
      },
      {
        name: "password",
        label: t("Password"),
        type: "password",
        help: t("For Nextcloud or iCloud, use an app password made for this program, not your normal account password. Leave empty to keep the current password."),
      },
      {
        name: "verify_ssl",
        label: t("Verify SSL certificate"),
        type: "switch",
        help: t("Turn this off for a server with a self-made certificate. An administrator must approve its fingerprint first."),
      },
    );
  }
  if (provider === "ics_feed") {
    fields.push({
      name: "feed_url",
      label: t("Feed URL"),
      type: "text",
      help: t("Address of an ICS feed shared by the calendar, starting with https://"),
    });
  }
  if (provider === "google" || provider === "outlook") {
    fields.push({
      name: "calendar_id",
      label: t("Calendar ID"),
      type: "text",
      help:
        provider === "google"
          ? t("Use primary for your main calendar, or enter a calendar ID from the calendar settings.")
          : t("Use calendar for your main calendar, or enter a calendar ID from Outlook."),
    });
  }
  fields.push({ name: "calendar_name", label: t("Calendar name"), type: "text" });
  if (writable) {
    fields.push({
      name: "sync_direction",
      label: t("Sync direction"),
      type: "choice",
      required: true,
      options: directions(),
    });
  }
  fields.push(
    {
      name: "default_project_id",
      label: t("Default project"),
      type: "choice",
      placeholder: t("No project"),
      options: projectOptions(projects),
      help: t("Accepted meetings become time entries on this project."),
    },
    {
      name: "lookback_days",
      label: t("Lookback days"),
      type: "number",
      help: t("How many days back to read meetings (1 to 365)."),
    },
    {
      name: "lookahead_days",
      label: t("Lookahead days"),
      type: "number",
      help: t("How many days ahead to read meetings (1 to 365)."),
    },
    {
      name: "sync_interval",
      label: t("Auto-sync interval (minutes)"),
      type: "number",
      help: t("From 15 to 1440 minutes."),
    },
    {
      name: "auto_sync",
      label: t("Enable automatic sync"),
      type: "switch",
      help: t("Sync on the interval above. You can always sync by hand."),
    },
  );
  if (withActive) {
    fields.push({
      name: "is_active",
      label: t("Connection is on"),
      type: "switch",
      help: t("Turn off to stop syncing this calendar without deleting it."),
    });
  }
  return fields;
}
