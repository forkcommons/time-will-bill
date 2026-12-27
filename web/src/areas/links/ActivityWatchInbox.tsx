import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { api, Badge, Button, Card, Data, DateText, EmptyState, ErrorBox, Facts, LinkButton, Loading, PageHead, Row, Stack, t, useToast } from "../../kit";
import { integrationsApi } from "./parts.tsx";
import type { PendingActivity } from "../activity/types/index.ts";

export default function ActivityWatchInbox() {
  const client = useQueryClient();
  const toast = useToast();
  const [busy, setBusy] = useState<number | null>(null);
  const query = useQuery({
    queryKey: ["links", "aw_inbox"],
    queryFn: () => api.get<{ items: PendingActivity[] }>(`${integrationsApi}/activitywatch/inbox`),
  });
  if (query.isPending) return <Loading />;
  if (query.error) return <ErrorBox error={query.error} retry={() => void query.refetch()} />;
  const items = query.data!.items;
  const refresh = () => client.invalidateQueries({ queryKey: ["links"] });
  const act = async (item: PendingActivity, action: "approve" | "discard") => {
    setBusy(item.id);
    try {
      const reply = await api.post<{ message: string }>(`${integrationsApi}/activitywatch/inbox/${item.id}/${action}`, {});
      toast(reply.message);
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
        title={t("ActivityWatch Inbox")}
        sub={t("Approve or discard imported activities")}
        back={{ to: "/integrations/activitywatch/setup", label: t("ActivityWatch Setup") }}
        actions={
          <Row>
            <LinkButton to="/integrations/activitywatch/rules" small>{t("Rules")}</LinkButton>
            <LinkButton to="/integrations/activitywatch/setup" small>{t("Setup")}</LinkButton>
          </Row>
        }
      />
      {items.length === 0 ? (
        <EmptyState title={t("Inbox is empty")} text={t("Activities that need review appear here when review mode is on.")}>
          <LinkButton to="/integrations/activitywatch/setup" small>{t("Setup")}</LinkButton>
        </EmptyState>
      ) : (
        <Stack>
          {items.map((item) => (
            <Card
              key={item.id}
              title={t("Activity")}
              actions={
                <Row>
                  <Button small disabled={busy !== null} onClick={() => void act(item, "approve")}>{t("Approve")}</Button>
                  <Button small disabled={busy !== null} onClick={() => void act(item, "discard")}>{t("Discard")}</Button>
                </Row>
              }
            >
              <Stack>
                <Facts
                  items={[
                    [t("App"), <Data>{item.app_name ?? "—"}</Data>],
                    [t("Title"), <Data>{item.title ?? "—"}</Data>],
                    ...(item.url ? ([[t("Address"), <Data>{item.url}</Data>]] as [string, React.ReactNode][]) : []),
                    [t("Started"), <DateText value={item.started_at} />],
                    [t("Duration"), <span>{t("{count} seconds", { count: item.duration_seconds })}</span>],
                    [t("Billable"), <Badge tone={item.suggested_billable ? "good" : "neutral"}>{item.suggested_billable ? t("Billable") : t("Non-billable")}</Badge>],
                    [t("Project"), <Data>{item.suggested_project_id === null ? t("No project") : String(item.suggested_project_id)}</Data>],
                  ]}
                />
                {item.notes && <span className="muted"><Data>{item.notes}</Data></span>}
              </Stack>
            </Card>
          ))}
        </Stack>
      )}
    </Stack>
  );
}
