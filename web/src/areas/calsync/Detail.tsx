import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useNavigate, useParams } from "react-router";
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
  Form,
  LinkButton,
  Loading,
  PageHead,
  Stack,
  t,
  useLive,
  useToast,
  type Values,
} from "../../kit";
import {
  directionLabel,
  integrationsApi,
  ProviderBadge,
  SyncStatusBadge,
  syncFields,
} from "./parts.tsx";
import type { Choices, IntegrationDetail, SyncEvent, SyncResult, TestResult } from "./types/index.ts";

function EventStatusBadge({ status }: { status: string }) {
  const tone = status === "synced" ? "good" : status === "failed" ? "bad" : status === "partial" ? "warn" : "neutral";
  const label =
    status === "synced"
      ? t("Synced")
      : status === "failed"
        ? t("Failed")
        : status === "partial"
          ? t("Partial")
          : status === "pending"
            ? t("Pending")
            : status === "skipped"
              ? t("Skipped")
              : status;
  return <Badge tone={tone}>{label}</Badge>;
}

export default function IntegrationDetailPage() {
  const { id = "" } = useParams();
  const navigate = useNavigate();
  const client = useQueryClient();
  const toast = useToast();
  const [asking, setAsking] = useState(false);
  const [busy, setBusy] = useState<"sync" | "test" | null>(null);

  const query = useQuery({
    queryKey: ["calsync", "integration", id],
    queryFn: () => api.get<IntegrationDetail>(`${integrationsApi}/${encodeURIComponent(id)}`),
    enabled: id !== "",
  });
  const choices = useQuery({
    queryKey: ["calsync", "choices"],
    queryFn: () => api.get<Choices>(`${integrationsApi}/choices`),
  });
  useLive("calsync.", () => void query.refetch());

  if (query.isPending) return <Loading />;
  if (query.error || !query.data) {
    return (
      <Stack gap="large">
        <PageHead title={t("Calendar connection")} back={{ to: "/calendar/integrations", label: t("Calendar Integrations") }} />
        <ErrorBox error={query.error} retry={() => void query.refetch()} />
      </Stack>
    );
  }
  const { integration, sync_events: events } = query.data;
  const settings = integration.sync_settings;
  const readOnly = integration.provider === "ics_file" || integration.provider === "ics_feed";
  const fields = syncFields(integration.provider, choices.data?.projects ?? [], true);

  const save = async (values: Values) => {
    await api.put(`${integrationsApi}/${integration.id}`, values);
    await client.invalidateQueries({ queryKey: ["calsync"] });
    toast(t("Settings saved."));
  };

  const syncNow = async () => {
    setBusy("sync");
    try {
      const result = await api.post<SyncResult>(`${integrationsApi}/${integration.id}/sync`, {});
      await client.invalidateQueries({ queryKey: ["calsync"] });
      await client.invalidateQueries({ queryKey: ["calendar_proposals"] });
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
    await client.invalidateQueries({ queryKey: ["calsync"] });
    toast(t("Calendar disconnected."));
    await navigate("/calendar/integrations");
  };

  const facts: [string, React.ReactNode][] = [
    [t("Calendar type"), <ProviderBadge provider={integration.provider} />],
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
  facts.push(
    [
      t("Last sync"),
      integration.last_sync_at ? <DateText value={integration.last_sync_at} /> : <span className="muted">{t("Never")}</span>,
    ],
    [t("Last result"), <SyncStatusBadge status={integration.last_sync_status} />],
  );
  const extra: [string, React.ReactNode][] = [];
  if (settings.email) extra.push([t("Account"), <Data>{settings.email}</Data>]);
  if (settings.username) extra.push([t("Username"), <Data>{settings.username}</Data>]);
  if (!readOnly) extra.push([t("Sync direction"), directionLabel(settings.sync_direction)]);
  if (settings.file_name) extra.push([t("File"), <Data>{settings.file_name}</Data>]);
  if (integration.last_sync_error) {
    extra.push([t("Last sync error"), <Data>{integration.last_sync_error}</Data>]);
  }

  const values: Values = {
    ...settings,
    username: settings.username ?? "",
    password: "",
    is_active: integration.is_active,
  };

  return (
    <Stack gap="large">
      <PageHead
        title={t("Calendar connection")}
        sub={integration.calendar_name ?? undefined}
        back={{ to: "/calendar/integrations", label: t("Calendar Integrations") }}
        actions={
          <>
            <LinkButton to={`/calendar/proposals?integration_id=${integration.id}`}>{t("Proposed hours from this calendar")}</LinkButton>
            <Button disabled={busy !== null} onClick={() => void testNow()}>
              {t("Test connection")}
            </Button>
            <Button variant="primary" disabled={busy !== null} onClick={() => void syncNow()}>
              {busy === "sync" ? t("Syncing...") : t("Sync now")}
            </Button>
            <Button variant="danger" onClick={() => setAsking(true)}>
              {t("Disconnect")}
            </Button>
          </>
        }
      />
      <Card>
        <Stack>
          <Facts items={facts} />
          {extra.length > 0 && <Facts items={extra} />}
        </Stack>
      </Card>
      <Card title={t("Settings")}>
        <Stack>
          {readOnly && (
            <p className="muted">
              {t("ICS calendars are read only. The program reads meetings from them and does not write to them.")}
            </p>
          )}
          {integration.provider === "ics_file" && (
            <div>
              <LinkButton to="/calendar/integrations/ics" small>{t("Upload a different ICS file")}</LinkButton>
            </div>
          )}
          <Form
            fields={fields}
            values={values}
            submitLabel={t("Save Configuration")}
            onSubmit={save}
            onCancel={() => void navigate("/calendar/integrations")}
          />
        </Stack>
      </Card>
      <Card title={t("Recent sync history")}>
        {events.length === 0 && <EmptyState title={t("No syncs yet")} text={t("Use Sync now to sync this calendar.")} />}
        {events.length > 0 && (
          <div className="table-wrap">
            <table className="cards">
              <thead>
                <tr>
                  <th scope="col">{t("When")}</th>
                  <th scope="col">{t("Type")}</th>
                  <th scope="col">{t("Direction")}</th>
                  <th scope="col">{t("Status")}</th>
                  <th scope="col">{t("Message")}</th>
                </tr>
              </thead>
              <tbody>
                {events.map((event: SyncEvent) => (
                  <tr key={event.id}>
                    <td data-label={t("When")}><DateText value={event.created_at} /></td>
                    <td data-label={t("Type")}><Data>{event.event_type}</Data></td>
                    <td data-label={t("Direction")}>
                      {event.direction === "to_calendar" ? t("To the calendar") : t("From the calendar")}
                    </td>
                    <td data-label={t("Status")}><EventStatusBadge status={event.status} /></td>
                    <td data-label={t("Message")}>
                      {event.error_message ? <Data>{event.error_message}</Data> : <span className="muted">—</span>}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
      </Card>
      <ConfirmDelete
        open={asking}
        title={t("Disconnect this calendar?")}
        lost={t("The connection, its sync history and its proposed meetings are lost. Time entries and calendar events stay.")}
        label={t("Disconnect")}
        onClose={() => setAsking(false)}
        onDelete={disconnect}
      />
    </Stack>
  );
}
