import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { api, Button, Card, Data, DateText, EmptyState, ErrorBox, Facts, LinkButton, Loading, PageHead, Row, Stack, t, useToast } from "../../kit";
import { integrationsApi } from "./parts.tsx";
import type { IntegrationSyncError } from "./types/index.ts";

export default function SyncErrors() {
  const client = useQueryClient();
  const toast = useToast();
  const [busy, setBusy] = useState<number | null>(null);
  const query = useQuery({
    queryKey: ["links", "sync-errors"],
    queryFn: () => api.get<{ errors: IntegrationSyncError[] }>(`${integrationsApi}/sync-errors`),
  });
  if (query.isPending) return <Loading />;
  if (query.error) return <ErrorBox error={query.error} retry={() => void query.refetch()} />;
  const errors = query.data!.errors;
  const refresh = () => client.invalidateQueries({ queryKey: ["links"] });
  const act = async (id: number, action: "resolve" | "retry") => {
    setBusy(id);
    try {
      const reply = await api.post<{ success: boolean; message: string }>(`${integrationsApi}/sync-errors/${id}/${action}`, {});
      toast(reply.message, { tone: reply.success ? "good" : "bad" });
      await refresh();
    } catch (error) {
      toast((error as Error).message, { tone: "bad" });
    } finally {
      setBusy(null);
    }
  };
  return (
    <Stack gap="large">
      <PageHead
        title={t("Sync errors")}
        sub={t("Rows that an integration could not send or import. Retry after fixing the cause, or mark them resolved.")}
        back={{ to: "/integrations", label: t("Integrations") }}
        actions={<LinkButton to="/integrations/health" small>{t("Health")}</LinkButton>}
      />
      {errors.length === 0 ? (
        <EmptyState title={t("No sync errors")} text={t("Everything synced without errors.")} />
      ) : (
        <Stack>
          {errors.map((row) => (
            <Card
              key={row.id}
              title={t("Sync error")}
              actions={
                <Row>
                  <Button small disabled={busy !== null} onClick={() => void act(row.id, "retry")}>{t("Retry")}</Button>
                  <Button small disabled={busy !== null} onClick={() => void act(row.id, "resolve")}>{t("Resolve")}</Button>
                </Row>
              }
            >
              <Stack>
                <Facts
                  items={[
                    [t("Connector"), <Data>{row.connector}</Data>],
                    [t("Kind of row"), <Data>{row.entity_type}</Data>],
                    [t("Row number"), <Data>{row.entity_id === null ? "—" : String(row.entity_id)}</Data>],
                    [t("Tries"), <Data>{String(row.retry_count)}</Data>],
                    [t("First seen"), <DateText value={row.created_at} />],
                    [t("Last try"), row.last_retry_at ? <DateText value={row.last_retry_at} /> : <span className="muted">{t("Never")}</span>],
                  ]}
                />
                <span><Data>{row.error_message}</Data></span>
              </Stack>
            </Card>
          ))}
        </Stack>
      )}
    </Stack>
  );
}
