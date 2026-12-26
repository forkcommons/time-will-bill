import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { api, Button, Card, Data, ErrorBox, Form, LinkButton, Loading, PageHead, Row, Stack, t, useToast, type Values } from "../../kit";
import { integrationsApi, projectOptions } from "./parts.tsx";
import type { TestResult } from "./types/index.ts";

interface SetupReply {
  integration: { id: number; is_active: boolean; config: Record<string, unknown> } | null;
  projects: { id: number; name: string }[];
}

export default function ActivityWatchSetup() {
  const client = useQueryClient();
  const toast = useToast();
  const [buckets, setBuckets] = useState<string[] | null>(null);
  const [busy, setBusy] = useState(false);
  const query = useQuery({
    queryKey: ["links", "aw_setup"],
    queryFn: () => api.get<SetupReply>(`${integrationsApi}/activitywatch/setup`),
  });
  if (query.isPending) return <Loading />;
  if (query.error) return <ErrorBox error={query.error} retry={() => void query.refetch()} />;
  const data = query.data!;
  const config = data.integration?.config ?? {};
  const findBuckets = async () => {
    setBusy(true);
    try {
      const reply = await api.get<{ buckets: string[]; error?: string }>("/api/integrations/activitywatch/buckets");
      setBuckets(reply.buckets);
      if (!reply.buckets.length) toast(reply.error ?? t("No buckets found"), { tone: "bad" });
    } catch (error) {
      toast((error as Error).message, { tone: "bad" });
      setBuckets([]);
    } finally {
      setBusy(false);
    }
  };
  return (
    <Stack gap="large">
      <PageHead
        title={t("ActivityWatch Setup")}
        sub={t("Import window and web activity from ActivityWatch (aw-server) as automatic time entries")}
        back={{ to: "/integrations", label: t("Integrations") }}
        actions={
          <Row>
            <LinkButton to="/integrations/activitywatch/rules" small>{t("Rules")}</LinkButton>
            <LinkButton to="/integrations/activitywatch/inbox" small>{t("Review inbox")}</LinkButton>
          </Row>
        }
      />
      <Card title={t("Connection and import")}>
        <Form
          fields={[
            {
              name: "server_url",
              label: t("ActivityWatch Server URL"),
              type: "text",
              required: true,
              placeholder: t("http://localhost:5600"),
              help: t("Base address of aw-server without a trailing slash. Use http://localhost:5600 when it runs on the same computer."),
            },
            {
              name: "default_project_id",
              label: t("Default project"),
              type: "choice",
              placeholder: t("No project"),
              options: projectOptions(data.projects),
              help: t("Imported events go to this project when no rule matches."),
            },
            {
              name: "lookback_days",
              label: t("Lookback days"),
              type: "number",
              help: t("How many days back a full sync reads (1 to 90)."),
            },
            {
              name: "bucket_ids",
              label: t("Bucket IDs"),
              type: "text",
              help: t("Comma-separated IDs or a JSON list. Leave empty to use all window and web buckets."),
            },
            { name: "auto_sync", label: t("Enable automatic sync"), type: "switch" },
            {
              name: "sync_interval",
              label: t("Sync schedule"),
              type: "choice",
              options: [
                { value: "manual", label: t("Manual only") },
                { value: "hourly", label: t("Every hour") },
                { value: "daily", label: t("Daily") },
              ],
            },
          ]}
          values={{
            server_url: String(config.server_url ?? ""),
            default_project_id: config.default_project_id ? String(config.default_project_id) : "",
            lookback_days: String(config.lookback_days ?? 7),
            bucket_ids: typeof config.bucket_ids === "string" ? config.bucket_ids : Array.isArray(config.bucket_ids) ? (config.bucket_ids as string[]).join(", ") : "",
            auto_sync: Boolean(config.auto_sync),
            sync_interval: String(config.sync_interval ?? "manual"),
          }}
          submitLabel={t("Save configuration")}
          onSubmit={async (values: Values) => {
            const reply = await api.post<{ message: string; test: TestResult }>(`${integrationsApi}/activitywatch/setup`, values);
            await client.invalidateQueries({ queryKey: ["links"] });
            toast(reply.message, { tone: reply.test.success ? "good" : "bad" });
          }}
        />
        <Row>
          <Button small disabled={busy} onClick={() => void findBuckets()}>{t("Find buckets")}</Button>
        </Row>
        {buckets && (
          <Stack gap="small">
            <strong>{t("Buckets on the server")}</strong>
            {buckets.length === 0 ? (
              <span className="muted">{t("No buckets found")}</span>
            ) : (
              <ul>
                {buckets.map((bucket) => (
                  <li key={bucket}><Data>{bucket}</Data></li>
                ))}
              </ul>
            )}
          </Stack>
        )}
      </Card>
    </Stack>
  );
}
