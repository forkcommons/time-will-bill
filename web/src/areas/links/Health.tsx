import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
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
  useToast,
} from "../../kit";
import { ActiveBadge, integrationsApi, providerLabel, SyncStatusBadge } from "./parts.tsx";
import type { Integration, TestResult } from "./types/index.ts";

interface HealthRow {
  integration: Integration;
  has_credentials: boolean;
  token_expires_at: string | null;
  token_is_expired: boolean;
  token_needs_refresh: boolean;
}

export default function IntegrationHealth() {
  const client = useQueryClient();
  const toast = useToast();
  const [busy, setBusy] = useState<number | null>(null);
  const [resetting, setResetting] = useState<HealthRow | null>(null);
  const query = useQuery({
    queryKey: ["links", "health"],
    queryFn: () => api.get<{ rows: HealthRow[] }>(`${integrationsApi}/health`),
  });
  if (query.isPending) return <Loading />;
  if (query.error) return <ErrorBox error={query.error} retry={() => void query.refetch()} />;
  const rows = query.data!.rows;
  const refresh = () => client.invalidateQueries({ queryKey: ["links"] });
  return (
    <Stack gap="large">
      <PageHead
        title={t("Integration health")}
        sub={t("Credentials and the last result of every connection.")}
        back={{ to: "/integrations", label: t("Integrations") }}
        actions={<LinkButton to="/integrations/sync-errors" small>{t("Sync errors")}</LinkButton>}
      />
      {rows.length === 0 ? (
        <EmptyState title={t("No connections yet")} text={t("Set up an integration to see its health here.")} />
      ) : (
        <Stack>
          {rows.map((row) => {
            const integration = row.integration;
            return (
              <Card
                key={integration.id}
                title={providerLabel(integration.provider)}
                actions={
                  <Row>
                    <LinkButton to={`/integrations/${integration.id}`} small>{t("View")}</LinkButton>
                    <Button
                      small
                      disabled={busy !== null}
                      onClick={async () => {
                        setBusy(integration.id);
                        try {
                          const reply = await api.post<TestResult>(`${integrationsApi}/${integration.id}/test`, {});
                          toast(reply.message, { tone: reply.success ? "good" : "bad" });
                          await refresh();
                        } catch (error) {
                          toast((error as Error).message, { tone: "bad" });
                        } finally {
                          setBusy(null);
                        }
                      }}
                    >
                      {t("Test connection")}
                    </Button>
                    <Button small variant="danger" onClick={() => setResetting(row)}>{t("Reset")}</Button>
                  </Row>
                }
              >
                <Facts
                  items={[
                    [t("Name"), <Data>{integration.name}</Data>],
                    [t("Status"), <ActiveBadge active={integration.is_active} />],
                    [
                      t("Credentials"),
                      <Badge tone={row.has_credentials ? "good" : "bad"}>{row.has_credentials ? t("Stored") : t("Missing")}</Badge>,
                    ],
                    [
                      t("Token expiry"),
                      row.token_expires_at ? (
                        <span>
                          <DateText value={row.token_expires_at} />{" "}
                          {row.token_is_expired ? <Badge tone="bad">{t("Expired")}</Badge> : row.token_needs_refresh ? <Badge tone="warn">{t("Needs refresh")}</Badge> : null}
                        </span>
                      ) : (
                        <span className="muted">{t("No expiry")}</span>
                      ),
                    ],
                    [t("Last sync"), integration.last_sync_at ? <DateText value={integration.last_sync_at} /> : <span className="muted">{t("Never")}</span>],
                    [t("Last result"), <SyncStatusBadge status={integration.last_sync_status} />],
                    ...(integration.last_error ? ([[t("Last error"), <Data>{integration.last_error}</Data>]] as [string, React.ReactNode][]) : []),
                  ]}
                />
              </Card>
            );
          })}
        </Stack>
      )}
      <ConfirmDelete
        open={resetting !== null}
        title={t("Reset this connection?")}
        lost={t("Its stored tokens, settings and last sync result are lost. Time entries and bills stay.")}
        label={t("Reset")}
        onClose={() => setResetting(null)}
        onDelete={async () => {
          if (!resetting) return;
          await api.post(`${integrationsApi}/${resetting.integration.id}/reset`, {});
          setResetting(null);
          await refresh();
          toast(t("Integration reset"));
        }}
      />
    </Stack>
  );
}
