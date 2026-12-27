import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import {
  api,
  Badge,
  Button,
  Card,
  Data,
  DateText,
  EmptyState,
  ErrorBox,
  Facts,
  Form,
  Grid,
  LinkButton,
  Loading,
  PageHead,
  Row,
  Stack,
  t,
  useLive,
  useToast,
  type Values,
} from "../../kit";
import {
  ActiveBadge,
  authKindLabel,
  connectProvider,
  integrationsApi,
  projectOptions,
  providerGroups,
  providerLabel,
  SyncStatusBadge,
} from "./parts.tsx";
import type { Integration, ProviderSummary, SyncResult, TestResult } from "./types/index.ts";

interface ListReply {
  integrations: Integration[];
  providers: ProviderSummary[];
  projects: { id: number; name: string }[];
  is_admin: boolean;
}

interface GithubStatus {
  ok: boolean;
  connected: boolean;
  repo_owner: string | null;
  repo_name: string | null;
  default_project_id: number | null;
  auto_start_timer: boolean;
  label_filter: string | null;
  has_webhook_secret: boolean;
  webhook_url: string;
  last_sync_at: string | null;
}

interface SlackStatus {
  ok: boolean;
  connected: boolean;
  channel_id: string | null;
  notify_on_start: boolean;
  notify_on_stop: boolean;
  daily_summary: boolean;
  daily_summary_time: string;
  linked_slack_user_id: string | null;
  has_signing_secret: boolean;
  events_url: string;
}

function GitHubConnectorCard({ projects }: { projects: { id: number; name: string }[] }) {
  const client = useQueryClient();
  const toast = useToast();
  const [busy, setBusy] = useState<string | null>(null);
  const status = useQuery({
    queryKey: ["links", "github_status"],
    queryFn: () => api.get<GithubStatus>("/api/integrations/github/status"),
  });
  const current = status.data;
  const run = async (name: string, task: () => Promise<string>) => {
    setBusy(name);
    try {
      const message = await task();
      await client.invalidateQueries({ queryKey: ["links"] });
      toast(message);
    } catch (error) {
      toast((error as Error).message, { tone: "bad" });
    } finally {
      setBusy(null);
    }
  };
  return (
    <Card
      title={t("GitHub issues")}
      actions={
        <Row>
          <Button
            small
            disabled={busy !== null}
            onClick={() =>
              void run("test", async () => {
                const reply = await api.post<TestResult>("/api/integrations/github/test", {});
                return reply.message;
              })
            }
          >
            {t("Test connection")}
          </Button>
          <Button
            small
            disabled={busy !== null || !current?.connected} title={current?.connected ? undefined : t("Connect first")}
            onClick={() =>
              void run("sync", async () => {
                const reply = await api.post<{ ok: boolean; synced: number; skipped: number; error: string | null }>(
                  "/api/integrations/github/sync",
                  {},
                );
                return reply.ok ? t("Synced {count} issues", { count: reply.synced }) : reply.error ?? t("Sync failed");
              })
            }
          >
            {t("Sync now")}
          </Button>
        </Row>
      }
    >
      <Stack>
        <Facts
          items={[
            [t("Connection"), <Badge tone={current?.connected ? "good" : "neutral"}>{current?.connected ? t("Connected") : t("Not connected")}</Badge>],
            [t("Repository"), <Data>{current?.repo_owner && current?.repo_name ? `${current.repo_owner}/${current.repo_name}` : "—"}</Data>],
            [t("Webhook address"), <span style={{ overflowWrap: "anywhere" }}><Data>{current?.webhook_url ?? "—"}</Data></span>],
          ]}
        />
        <Form
          submitLabel={t("Save configuration")}
          fields={[
            { name: "github_token", label: t("Personal access token"), type: "password", help: t("Leave empty to keep the stored token.") },
            { name: "webhook_secret", label: t("Webhook secret"), type: "password", help: t("Add the same secret in the repository webhook settings. Leave empty to keep the stored secret.") },
            { name: "repo_owner", label: t("Repository owner"), type: "text" },
            { name: "repo_name", label: t("Repository name"), type: "text" },
            { name: "default_project_id", label: t("Default project"), type: "choice", options: projectOptions(projects) },
            { name: "label_filter", label: t("Label filter"), type: "text", help: t("Only import issues with this label.") },
            { name: "auto_start_timer", label: t("Start a timer when an issue is assigned"), type: "switch" },
          ]}
          values={{
            github_token: "",
            webhook_secret: "",
            repo_owner: current?.repo_owner ?? "",
            repo_name: current?.repo_name ?? "",
            default_project_id: current?.default_project_id ? String(current.default_project_id) : "",
            label_filter: current?.label_filter ?? "",
            auto_start_timer: current?.auto_start_timer ?? false,
          }}
          onSubmit={async (values: Values) => {
            await api.post("/api/integrations/github/config", values);
            await client.invalidateQueries({ queryKey: ["links"] });
            toast(t("Saved"));
          }}
        />
        <ErrorBox error={status.error} retry={() => void status.refetch()} />
      </Stack>
    </Card>
  );
}

function SlackConnectorCard() {
  const client = useQueryClient();
  const toast = useToast();
  const [busy, setBusy] = useState<string | null>(null);
  const status = useQuery({
    queryKey: ["links", "slack_status"],
    queryFn: () => api.get<SlackStatus>("/api/integrations/slack/status"),
  });
  const current = status.data;
  return (
    <Card
      title={t("Slack notifications")}
      actions={
        <Row>
          <Button
            small
            disabled={busy !== null}
            onClick={async () => {
              setBusy("test");
              try {
                const reply = await api.post<{ ok: boolean; error?: string }>("/api/integrations/slack/test", {});
                toast(reply.ok ? t("Test message sent") : reply.error ?? t("Test failed"), { tone: reply.ok ? "good" : "bad" });
              } catch (error) {
                toast((error as Error).message, { tone: "bad" });
              } finally {
                setBusy(null);
              }
            }}
          >
            {t("Send test message")}
          </Button>
        </Row>
      }
    >
      <Stack>
        <Facts
          items={[
            [t("Connection"), <Badge tone={current?.connected ? "good" : "neutral"}>{current?.connected ? t("Connected") : t("Not connected")}</Badge>],
            [t("Events address"), <span style={{ overflowWrap: "anywhere" }}><Data>{current?.events_url ?? "—"}</Data></span>],
          ]}
        />
        <Form
          submitLabel={t("Save configuration")}
          fields={[
            { name: "bot_token", label: t("Bot token"), type: "password", help: t("Leave empty to keep the stored token.") },
            { name: "signing_secret", label: t("Signing secret"), type: "password", help: t("Leave empty to keep the stored secret.") },
            { name: "channel_id", label: t("Channel ID"), type: "text", help: t("The channel where notifications are posted.") },
            { name: "notify_on_start", label: t("Notify when a timer starts"), type: "switch" },
            { name: "notify_on_stop", label: t("Notify when a timer stops"), type: "switch" },
            { name: "daily_summary", label: t("Post a daily summary"), type: "switch" },
            { name: "daily_summary_time", label: t("Daily summary time"), type: "text", placeholder: "18:00" },
            { name: "linked_slack_user_id", label: t("Linked Slack user ID"), type: "text", help: t("Leave empty to accept commands from any Slack user.") },
          ]}
          values={{
            bot_token: "",
            signing_secret: "",
            channel_id: current?.channel_id ?? "",
            notify_on_start: current?.notify_on_start ?? false,
            notify_on_stop: current?.notify_on_stop ?? false,
            daily_summary: current?.daily_summary ?? false,
            daily_summary_time: current?.daily_summary_time ?? "18:00",
            linked_slack_user_id: current?.linked_slack_user_id ?? "",
          }}
          onSubmit={async (values: Values) => {
            await api.post("/api/integrations/slack/config", values);
            await client.invalidateQueries({ queryKey: ["links"] });
            toast(t("Saved"));
          }}
        />
        <ErrorBox error={status.error} retry={() => void status.refetch()} />
      </Stack>
    </Card>
  );
}

function ProviderCard({
  provider,
  integration,
}: {
  provider: ProviderSummary;
  integration: Integration | undefined;
}) {
  const client = useQueryClient();
  const toast = useToast();
  const [busy, setBusy] = useState<string | null>(null);
  const isWatcher = provider.provider === "activitywatch";
  const run = async (name: string, task: () => Promise<string>) => {
    setBusy(name);
    try {
      const message = await task();
      await client.invalidateQueries({ queryKey: ["links"] });
      toast(message);
    } catch (error) {
      toast((error as Error).message, { tone: "bad" });
    } finally {
      setBusy(null);
    }
  };
  return (
    <Card
      title={providerLabel(provider.provider)}
      actions={
        <Row>
          {isWatcher && <LinkButton to="/integrations/activitywatch/setup" small>{t("Setup")}</LinkButton>}
          {isWatcher && <LinkButton to="/integrations/activitywatch/rules" small>{t("Rules")}</LinkButton>}
          {isWatcher && <LinkButton to="/integrations/activitywatch/inbox" small>{t("Review inbox")}</LinkButton>}
          {!isWatcher && integration && <LinkButton to={`/integrations/${integration.id}`} small>{t("View")}</LinkButton>}
          {!isWatcher && <LinkButton to={`/integrations/${provider.provider}/manage`} small>{t("Settings")}</LinkButton>}
        </Row>
      }
    >
      <Stack>
        <span className="muted"><Data>{provider.description}</Data></span>
        <Facts
          items={[
            [
              t("Status"),
              integration ? <ActiveBadge active={integration.is_active} /> : <Badge tone="neutral">{t("Not set up")}</Badge>,
            ],
            [t("Sign-in"), <span><Data>{authKindLabel(provider.auth_kind)}</Data></span>],
          ]}
        />
        {integration && (
          <Facts
            items={[
              [t("Last sync"), integration.last_sync_at ? <DateText value={integration.last_sync_at} /> : <span className="muted">{t("Never")}</span>],
              [t("Last result"), <SyncStatusBadge status={integration.last_sync_status} />],
            ]}
          />
        )}
        {integration?.last_error && (
          <span className="muted"><Data>{integration.last_error}</Data></span>
        )}
        {!isWatcher && (
          <Row>
            {provider.auth_kind === "oauth" && (
              <Button
                small
                disabled={busy !== null}
                onClick={() =>
                  void run("connect", async () => {
                    const result = await connectProvider(provider.provider);
                    if (result.navigateTo) window.location.assign(result.navigateTo);
                    return result.message ?? t("Continue in the settings page");
                  })
                }
              >
                {t("Connect")}
              </Button>
            )}
            {provider.has_setup_wizard && (
              <LinkButton to={`/integrations/${provider.provider}/wizard`} small>{t("Setup wizard")}</LinkButton>
            )}
            {integration && (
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
            )}
            {integration && (
              <Button
                small
                disabled={busy !== null}
                onClick={() =>
                  void run("sync", async () => {
                    const reply = await api.post<SyncResult>(`${integrationsApi}/${integration.id}/sync`, {});
                    return reply.message;
                  })
                }
              >
                {t("Sync now")}
              </Button>
            )}
          </Row>
        )}
      </Stack>
    </Card>
  );
}

export default function IntegrationList() {
  const query = useQuery({
    queryKey: ["links", "integrations"],
    queryFn: () => api.get<ListReply>(integrationsApi),
  });
  useLive("integration.", () => void query.refetch());
  if (query.isPending) return <Loading />;
  if (query.error) return <ErrorBox error={query.error} retry={() => void query.refetch()} />;
  const data = query.data!;
  const byProvider = new Map<string, Integration>();
  for (const integration of data.integrations) {
    if (!byProvider.has(integration.provider)) byProvider.set(integration.provider, integration);
  }
  const providerById = new Map(data.providers.map((p) => [p.provider, p]));
  return (
    <Stack gap="large">
      <PageHead
        title={t("Integrations")}
        sub={t("Connect your Time Will Bill with external services to sync data, automate workflows and improve productivity.")}
        actions={
          <Row>
            {data.is_admin && <LinkButton to="/integrations/health" small>{t("Health")}</LinkButton>}
            {data.is_admin && <LinkButton to="/integrations/sync-errors" small>{t("Sync errors")}</LinkButton>}
            {data.is_admin && <LinkButton to="/integrations/payroll-templates" small>{t("Payroll templates")}</LinkButton>}
            {data.is_admin && <LinkButton to="/settings/links" small>{t("Integration accounts")}</LinkButton>}
          </Row>
        }
      />
      {data.integrations.length === 0 && data.providers.length === 0 && (
        <EmptyState title={t("No integrations yet")} text={t("Set up a service to send or receive data.")} />
      )}
      {providerGroups.map((group) => {
        const items = group.providers
          .map((name) => providerById.get(name))
          .filter((p): p is ProviderSummary => Boolean(p));
        if (!items.length) return null;
        return (
          <Stack key={group.id} gap="small">
            <h2>{t(group.title)}</h2>
            <Grid min={20}>
              {items.map((provider) => (
                <ProviderCard
                  key={provider.provider}
                  provider={provider}
                  integration={byProvider.get(provider.provider)}
                />
              ))}
            </Grid>
          </Stack>
        );
      })}
      <Stack gap="small">
        <h2>{t("Personal connectors")}</h2>
        <p className="muted">{t("Opt-in, per-person integrations. Tokens stay on this account and can be revoked at any time.")}</p>
        <Grid min={20}>
          <GitHubConnectorCard projects={data.projects} />
          <SlackConnectorCard />
        </Grid>
      </Stack>
    </Stack>
  );
}
