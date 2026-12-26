import { api, Badge, Card, DataTable, LinkButton, PageHead, Stack, t, type Page } from "../../kit";
import { EventBadges, shortUrl, WebhookStatus, webhooksApi } from "./parts.tsx";
import type { Webhook } from "./types/index.ts";

function EventSummary({ events }: { events: string[] }) {
  if (!events.length) return <span className="muted">{t("No events")}</span>;
  const shown = events.slice(0, 3);
  return (
    <span className="row">
      <EventBadges events={shown} />
      {events.length > 3 && <Badge tone="neutral">{t("+{count} more", { count: events.length - 3 })}</Badge>}
    </span>
  );
}

export default function WebhookList() {
  return (
    <Stack gap="large">
      <PageHead
        title={t("Webhooks")}
        sub={t("Manage webhook integrations")}
        actions={<LinkButton to="/admin/webhooks/new" variant="primary">{t("Create Webhook")}</LinkButton>}
      />
      <Card>
        <DataTable<Webhook>
          id="webhooks"
          load={(params) => api.get<Page<Webhook>>(webhooksApi, params)}
          search={false}
          filters={[{
            name: "is_active",
            label: t("Status"),
            options: [{ value: "true", label: t("Active") }, { value: "false", label: t("Inactive") }],
          }]}
          columns={[
            {
              id: "name",
              label: t("Name"),
              render: (hook) => (
                <span className="stack small">
                  <strong data-raw="">{hook.name}</strong>
                  {hook.description && <span className="muted" data-raw="">{hook.description}</span>}
                </span>
              ),
            },
            {
              id: "url",
              label: t("URL"),
              render: (hook) => <span data-raw="" style={{ overflowWrap: "anywhere" }}>{shortUrl(hook.url)}</span>,
            },
            {
              id: "events",
              label: t("Events"),
              render: (hook) => <EventSummary events={hook.events} />,
            },
            {
              id: "status",
              label: t("Status"),
              render: (hook) => <WebhookStatus hook={hook} />,
            },
            {
              id: "statistics",
              label: t("Statistics"),
              render: (hook) => (
                <span className="stack small">
                  <span data-fmt="" style={{ whiteSpace: "nowrap" }}>{t("Total: {count}", { count: hook.total_deliveries })}</span>
                  <span className="muted" style={{ whiteSpace: "nowrap" }}>{t("Success: {count}", { count: hook.successful_deliveries })}</span>
                  <span className="muted" style={{ whiteSpace: "nowrap" }}>{t("Failed: {count}", { count: hook.failed_deliveries })}</span>
                </span>
              ),
            },
            {
              id: "actions",
              label: t("Actions"),
              render: (hook) => (
                <span className="row" style={{ flexWrap: "nowrap" }}>
                  <LinkButton to={`/admin/webhooks/${hook.id}`} small>{t("View")}</LinkButton>
                  <LinkButton to={`/admin/webhooks/${hook.id}/edit`} small>{t("Edit")}</LinkButton>
                </span>
              ),
            },
          ]}
          empty={{
            title: t("No Webhooks Yet"),
            text: t("Configure webhooks to notify external systems when events occur."),
            action: <LinkButton to="/admin/webhooks/new" variant="primary">{t("Create Your First Webhook")}</LinkButton>,
          }}
        />
      </Card>
    </Stack>
  );
}
