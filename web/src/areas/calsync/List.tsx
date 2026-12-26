import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useSearchParams } from "react-router";
import {
  api,
  Badge,
  Button,
  Card,
  ConfirmDelete,
  Data,
  DateText,
  EmptyState,
  ErrorBox,
  Facts,
  LinkButton,
  Loading,
  PageHead,
  Row,
  Stack,
  t,
  useLive,
  useToast,
  type Page,
} from "../../kit";
import {
  directionLabel,
  integrationsApi,
  providerLabel,
  startOAuth,
  SyncStatusBadge,
} from "./parts.tsx";
import type { Integration, SyncResult, TestResult } from "./types/index.ts";

function IntegrationCard({ integration }: { integration: Integration }) {
  const client = useQueryClient();
  const toast = useToast();
  const [asking, setAsking] = useState(false);
  const [busy, setBusy] = useState<"sync" | "test" | null>(null);
  const settings = integration.sync_settings;
  const refresh = () => client.invalidateQueries({ queryKey: ["calsync"] });

  const syncNow = async () => {
    setBusy("sync");
    try {
      const result = await api.post<SyncResult>(`${integrationsApi}/${integration.id}/sync`, {});
      await refresh();
      toast(result.message, { tone: result.success && result.errors.length === 0 ? "good" : "bad" });
    } catch (error) {
      toast((error as Error).message, { tone: "bad" });
    } finally {
      setBusy(null);
    }
  };

  const testNow = async () => {
    setBusy("test");
    try {
      const result = await api.post<TestResult>(`${integrationsApi}/${integration.id}/test`, {});
      toast(result.message, { tone: result.success ? "good" : "bad" });
    } catch (error) {
      toast((error as Error).message, { tone: "bad" });
    } finally {
      setBusy(null);
    }
  };

  const disconnect = async () => {
    await api.del(`${integrationsApi}/${integration.id}`);
    await refresh();
    toast(t("Calendar disconnected."));
  };

  const facts: [string, React.ReactNode][] = [
    [
      t("Connection"),
      <Badge tone={integration.is_active ? "good" : "neutral"}>
        {integration.is_active ? t("Active") : t("Inactive")}
      </Badge>,
    ],
    [
      t("Calendar"),
      integration.calendar_name || integration.calendar_id ? (
        <Data>{integration.calendar_name ?? integration.calendar_id ?? ""}</Data>
      ) : (
        <span className="muted">—</span>
      ),
    ],
  ];
  if (settings.email) facts.push([t("Account"), <Data>{settings.email}</Data>]);
  if (integration.provider !== "ics_file" && integration.provider !== "ics_feed") {
    facts.push([t("Sync direction"), directionLabel(settings.sync_direction)]);
  }
  facts.push(
    [
      t("Last sync"),
      integration.last_sync_at ? <DateText value={integration.last_sync_at} /> : <span className="muted">{t("Never")}</span>,
    ],
    [t("Last result"), <SyncStatusBadge status={integration.last_sync_status} />],
  );
  if (integration.last_sync_error) {
    facts.push([t("Last sync error"), <Data>{integration.last_sync_error}</Data>]);
  }

  return (
    <Card
      title={providerLabel(integration.provider)}
      actions={
        <Row>
          <LinkButton to={`/calendar/integrations/${integration.id}`} small>
            {t("Manage")}
          </LinkButton>
          <Button small disabled={busy !== null} onClick={() => void syncNow()}>
            {busy === "sync" ? t("Syncing...") : t("Sync now")}
          </Button>
          <Button small disabled={busy !== null} onClick={() => void testNow()}>
            {t("Test connection")}
          </Button>
          <Button small variant="danger" onClick={() => setAsking(true)}>
            {t("Disconnect")}
          </Button>
        </Row>
      }
    >
      <Stack>
        <Facts items={facts} />
        <ConfirmDelete
          open={asking}
          title={t("Disconnect this calendar?")}
          lost={t("The connection, its sync history and its proposed meetings are lost. Time entries and calendar events stay.")}
          label={t("Disconnect")}
          onClose={() => setAsking(false)}
          onDelete={disconnect}
        />
      </Stack>
    </Card>
  );
}

export default function IntegrationsList() {
  const [address] = useSearchParams();
  const toast = useToast();
  const [busy, setBusy] = useState<string | null>(null);
  const query = useQuery({
    queryKey: ["calsync", "integrations"],
    queryFn: () => api.get<Page<Integration>>(integrationsApi, { per_page: 100 }),
  });
  const proposed = useQuery({
    queryKey: ["calendar_proposals", "count"],
    queryFn: () => api.get<Page<{ id: number }>>("/api/v1/calendar-proposals", { status: "proposed", per_page: 1 }),
  });
  useLive("calsync.", () => void query.refetch());

  const connect = async (provider: "google" | "outlook") => {
    setBusy(provider);
    try {
      await startOAuth(provider);
    } catch (error) {
      toast((error as Error).message, { tone: "bad" });
      setBusy(null);
    }
  };

  const connected = address.get("connected");
  const failed = address.get("error");

  return (
    <Stack gap="large">
      <PageHead
        title={t("Calendar Integrations")}
        sub={t("Sync your calendar with time entries and approved leave")}
        actions={
          <>
            <LinkButton to="/calendar/proposals">
              {proposed.data && proposed.data.total > 0
                ? t("Proposed hours ({count})", { count: proposed.data.total })
                : t("Proposed hours")}
            </LinkButton>
            <Button variant="primary" disabled={busy !== null} onClick={() => void connect("google")}>
              {t("Connect Google Calendar")}
            </Button>
            <Button disabled={busy !== null} onClick={() => void connect("outlook")}>
              {t("Connect Outlook Calendar")}
            </Button>
          </>
        }
      />
      {connected === "google" && (
        <p role="status">
          <Badge tone="good">{t("Google Calendar connected.")}</Badge>
        </p>
      )}
      {connected === "outlook" && (
        <p role="status">
          <Badge tone="good">{t("Outlook Calendar connected.")}</Badge>
        </p>
      )}
      {failed && (
        <p role="status">
          <Badge tone="bad">{t("The sign-in was cancelled or failed. Try again.")}</Badge>
        </p>
      )}
      <ErrorBox error={query.error} retry={() => void query.refetch()} />
      {query.isPending && <Loading />}
      {query.data && query.data.items.length === 0 && (
        <Card>
          <EmptyState
            title={t("No Calendar Integrations")}
            text={t("Connect your calendar to automatically sync time entries and events.")}
          >
            <Row>
              <Button variant="primary" onClick={() => void connect("google")}>{t("Connect Google Calendar")}</Button>
              <Button onClick={() => void connect("outlook")}>{t("Connect Outlook Calendar")}</Button>
              <LinkButton to="/calendar/integrations/caldav">{t("Set up CalDAV")}</LinkButton>
              <LinkButton to="/calendar/integrations/ics">{t("Add ICS file or feed")}</LinkButton>
            </Row>
          </EmptyState>
        </Card>
      )}
      {query.data && query.data.items.length > 0 && (
        <>
          <Stack gap="large">
            {query.data.items.map((integration) => (
              <IntegrationCard key={integration.id} integration={integration} />
            ))}
          </Stack>
          <Card title={t("Add another calendar")}>
            <Row>
              <Button onClick={() => void connect("google")}>{t("Connect Google Calendar")}</Button>
              <Button onClick={() => void connect("outlook")}>{t("Connect Outlook Calendar")}</Button>
              <LinkButton to="/calendar/integrations/caldav">{t("Set up CalDAV")}</LinkButton>
              <LinkButton to="/calendar/integrations/ics">{t("Add ICS file or feed")}</LinkButton>
            </Row>
          </Card>
        </>
      )}
      <Card title={t("How Calendar Integration Works")}>
        <ul>
          <li>{t("Meetings from the calendar appear as proposed hours. You accept them one by one or all at once.")}</li>
          <li>{t("An accepted meeting becomes one time entry, never two.")}</li>
          <li>{t("Time entries and approved leave go to the calendar in export or bidirectional mode.")}</li>
        </ul>
      </Card>
    </Stack>
  );
}
