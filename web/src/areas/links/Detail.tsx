import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useNavigate, useParams } from "react-router";
import { useSees,
  api,
  Badge,
  Button,
  Card,
  ConfirmDelete,
  Data,
  DateText,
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
} from "../../kit";
import {
  ActiveBadge,
  EventStatusBadge,
  integrationsApi,
  providerLabel,
  SyncStatusBadge,
  valueText,
} from "./parts.tsx";
import type { ConfigSchema, CredentialInfo, Integration, IntegrationEvent, SyncResult, TestResult } from "./types/index.ts";

interface DetailReply {
  integration: Integration;
  events: IntegrationEvent[];
  credentials: CredentialInfo | null;
  schema: ConfigSchema;
}

export default function IntegrationDetail() {
  const sees = useSees();
  const { id } = useParams();
  const navigate = useNavigate();
  const client = useQueryClient();
  const toast = useToast();
  const [busy, setBusy] = useState<string | null>(null);
  const [asking, setAsking] = useState<"reset" | "delete" | null>(null);
  const query = useQuery({
    queryKey: ["links", "integration", id],
    queryFn: () => api.get<DetailReply>(`${integrationsApi}/${id}`),
  });
  useLive("integration.", () => void query.refetch());
  if (query.isPending) return <Loading />;
  if (query.error) return <ErrorBox error={query.error} retry={() => void query.refetch()} />;
  const { integration, events, credentials, schema } = query.data!;
  const config = (integration.config && typeof integration.config === "object" && !Array.isArray(integration.config)
    ? integration.config
    : {}) as Record<string, unknown>;
  const refresh = () => client.invalidateQueries({ queryKey: ["links"] });
  const run = async (name: string, task: () => Promise<string>, tone?: "good" | "bad") => {
    setBusy(name);
    try {
      const message = await task();
      await refresh();
      toast(message, tone ? { tone } : undefined);
    } catch (error) {
      toast((error as Error).message, { tone: "bad" });
    } finally {
      setBusy(null);
    }
  };
  const configRows = schema.fields
    .filter((f) => config[f.name] !== undefined && config[f.name] !== null && f.kind !== "password")
    .map((f): [string, React.ReactNode] => [
      f.label,
      f.kind === "boolean"
        ? <Badge tone={config[f.name] ? "good" : "neutral"}>{config[f.name] ? t("Yes") : t("No")}</Badge>
        : <Data>{valueText(config[f.name])}</Data>,
    ]);
  const exportName = config.last_export_filename ? String(config.last_export_filename) : null;
  return (
    <Stack gap="large">
      <PageHead
        title={providerLabel(integration.provider)}
        sub={<Data>{integration.name}</Data>}
        back={{ to: "/integrations", label: t("Integrations") }}
        actions={
          <Row>
            <LinkButton to={`/integrations/${integration.provider}/manage`} small>{t("Settings")}</LinkButton>
            <LinkButton to={`/integrations/${integration.provider}/wizard`} small>{t("Setup wizard")}</LinkButton>
          </Row>
        }
      />
      <Card
        title={t("Connection")}
        actions={
          <Row>
            <Button
              small
              disabled={busy !== null}
              onClick={() =>
                void run("test", async () => {
                  const reply = await api.post<TestResult>(`${integrationsApi}/${integration.id}/test`, {});
                  return reply.message;
                })
              }
            >
              {t("Test connection")}
            </Button>
            <Button
              small
              disabled={busy !== null}
              onClick={() =>
                void run("sync", async () => {
                  const reply = await api.post<SyncResult>(`${integrationsApi}/${integration.id}/sync`, {});
                  return reply.message;
                }, "good")
              }
            >
              {t("Sync now")}
            </Button>
            {sees.prices && exportName && (
              <a href={`${integrationsApi}/${integration.id}/export/download`}>
                <Button small>{t("Download export")}</Button>
              </a>
            )}
            <Button small variant="danger" onClick={() => setAsking("reset")}>{t("Reset")}</Button>
            <Button small variant="danger" onClick={() => setAsking("delete")}>{t("Delete")}</Button>
          </Row>
        }
      >
        <Stack>
          <Facts
            items={[
              [t("Status"), <ActiveBadge active={integration.is_active} />],
              [t("Scope"), <span><Data>{integration.is_global ? t("Shared by the office") : t("For one person")}</Data></span>],
              [t("Last sync"), integration.last_sync_at ? <DateText value={integration.last_sync_at} /> : <span className="muted">{t("Never")}</span>],
              [t("Last result"), <SyncStatusBadge status={integration.last_sync_status} />],
              ...(integration.last_error ? ([[t("Last error"), <Data>{integration.last_error}</Data>]] as [string, React.ReactNode][]) : []),
            ]}
          />
          {credentials && (
            <Facts
              items={[
                [t("Token type"), <Data>{credentials.token_type}</Data>],
                [
                  t("Expires"),
                  credentials.expires_at ? (
                    <span>
                      <DateText value={credentials.expires_at} />{" "}
                      {credentials.is_expired ? <Badge tone="bad">{t("Expired")}</Badge> : credentials.needs_refresh ? <Badge tone="warn">{t("Needs refresh")}</Badge> : null}
                    </span>
                  ) : (
                    <span className="muted">{t("No expiry")}</span>
                  ),
                ],
                [t("Access token"), <Badge tone={credentials.has_access_token ? "good" : "neutral"}>{credentials.has_access_token ? t("Stored") : t("Missing")}</Badge>],
                [t("Refresh token"), <Badge tone={credentials.has_refresh_token ? "good" : "neutral"}>{credentials.has_refresh_token ? t("Stored") : t("Missing")}</Badge>],
              ]}
            />
          )}
        </Stack>
      </Card>
      <Card title={t("Settings")}>
        {configRows.length ? (
          <Facts items={configRows} />
        ) : (
          <p className="muted">{t("No settings saved yet.")}</p>
        )}
        {integration.secret_fields.length > 0 && (
          <p className="muted">{t("Some secrets are stored. Their values are not shown.")}</p>
        )}
      </Card>
      <Card title={t("Recent sync history")}>
        {events.length === 0 ? (
          <p className="muted">{t("No events yet. Test the connection or run a sync.")}</p>
        ) : (
          <Stack gap="small">
            {events.map((event) => (
              <div key={event.id} className="stack small">
                <Row between>
                  <strong><Data>{event.event_type}</Data></strong>
                  <EventStatusBadge status={event.status} />
                </Row>
                {event.message && <span><Data>{event.message}</Data></span>}
                <span className="muted"><DateText value={event.created_at} /></span>
              </div>
            ))}
          </Stack>
        )}
      </Card>
      <ConfirmDelete
        open={asking === "reset"}
        title={t("Reset this connection?")}
        lost={t("Its stored tokens, settings and last sync result are lost. Time entries and bills stay.")}
        label={t("Reset")}
        onClose={() => setAsking(null)}
        onDelete={async () => {
          await api.post(`${integrationsApi}/${integration.id}/reset`, {});
          setAsking(null);
          await refresh();
          toast(t("Integration reset"));
        }}
      />
      <ConfirmDelete
        open={asking === "delete"}
        title={t("Delete this connection?")}
        lost={t("The connection, its tokens and its sync history are lost. Time entries and bills stay.")}
        label={t("Delete")}
        onClose={() => setAsking(null)}
        onDelete={async () => {
          await api.del(`${integrationsApi}/${integration.id}`);
          setAsking(null);
          await refresh();
          toast(t("Integration deleted"));
          await navigate("/integrations");
        }}
      />
    </Stack>
  );
}
