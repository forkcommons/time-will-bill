import { useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useNavigate, useParams } from "react-router";
import {
  api, Button, Card, ConfirmDelete, Data, DataTable, DateText, Dialog, ErrorBox, Facts, Grid, LinkButton,
  Loading, Num, PageHead, Stack, StatTile, t, tn, useToast, type Page,
} from "../../kit";
import {
  DeliveryStatus, deliveryStatuses, EventBadges, MethodBadge, shortError, WebhookStatus, webhooksApi,
} from "./parts.tsx";
import type { Webhook, WebhookDelivery } from "./types/index.ts";

export default function WebhookDetail() {
  const { id } = useParams();
  const navigate = useNavigate();
  const client = useQueryClient();
  const toast = useToast();
  const [testing, setTesting] = useState(false);
  const [testError, setTestError] = useState<unknown>(null);
  const [busy, setBusy] = useState(false);
  const [deleting, setDeleting] = useState(false);
  const hook = useQuery({
    queryKey: ["webhooks", id],
    queryFn: () => api.get<{ webhook: Webhook }>(`${webhooksApi}/${id}`),
  });

  const runTest = async () => {
    setBusy(true);
    setTestError(null);
    try {
      const reply = await api.post<{ success: boolean; delivery: WebhookDelivery; message: string }>(
        `${webhooksApi}/${id}/test`,
        {},
      );
      await Promise.all([
        client.invalidateQueries({ queryKey: ["webhooks"] }),
        client.invalidateQueries({ queryKey: ["webhook-deliveries"] }),
      ]);
      toast(
        reply.delivery.status === "success"
          ? reply.message
          : t("The test was sent, but the other server did not accept it."),
        { tone: reply.delivery.status === "success" ? "good" : "bad" },
      );
      setTesting(false);
    } catch (problem) {
      setTestError(problem);
    } finally {
      setBusy(false);
    }
  };

  const remove = async () => {
    await api.del(`${webhooksApi}/${id}`);
    client.removeQueries({ queryKey: ["webhooks", id] });
    void client.invalidateQueries({ queryKey: ["webhooks"] });
    toast(t("Webhook deleted successfully"));
    await navigate("/admin/webhooks");
  };

  if (!hook.data) return hook.error ? <ErrorBox error={hook.error} retry={() => void hook.refetch()} /> : <Loading />;
  const webhook = hook.data.webhook;
  return (
    <Stack gap="large">
      <PageHead
        title={webhook.name}
        raw
        sub={webhook.description ?? t("Webhook details")}
        back={{ to: "/admin/webhooks", label: t("Webhooks") }}
        actions={
          <>
            <Button variant="primary" onClick={() => { setTestError(null); setTesting(true); }}>{t("Test")}</Button>
            <LinkButton to={`/admin/webhooks/${webhook.id}/edit`}>{t("Edit")}</LinkButton>
            <Button variant="danger" onClick={() => setDeleting(true)}>{t("Delete")}</Button>
          </>
        }
      />
      <Grid min={16}>
        <Card title={t("Details")}>
          <Stack>
            <div>
              <p className="muted">{t("URL")}</p>
              <p data-raw="" style={{ overflowWrap: "anywhere" }}>{webhook.url}</p>
            </div>
            <div>
              <p className="muted">{t("Secret")}</p>
              <p>
                {webhook.secret_prefix
                  ? <><span data-raw="" style={{ overflowWrap: "anywhere" }}>{webhook.secret_prefix}</span> <span className="muted">{t("(truncated)")}</span></>
                  : <span className="muted">{t("No secret")}</span>}
              </p>
            </div>
            <Facts
              items={[
                [t("Status"), <WebhookStatus hook={webhook} />],
                [t("HTTP Method"), <MethodBadge method={webhook.http_method} />],
                [t("Content Type"), <Data>{webhook.content_type}</Data>],
                [t("Events"), <EventBadges events={webhook.events} />],
                [t("Max Retries"), <Num value={webhook.max_retries} />],
                [t("Retry Delay"), <span>{tn("{count} second", "{count} seconds", webhook.retry_delay_seconds)}</span>],
                [t("Timeout"), <span>{tn("{count} second", "{count} seconds", webhook.timeout_seconds)}</span>],
              ]}
            />
          </Stack>
        </Card>
        <Card title={t("Statistics")}>
          <Grid min={9}>
            <StatTile label={t("Total Deliveries")} value={<Num value={webhook.total_deliveries} />} />
            <StatTile tone="good" label={t("Successful")} value={<Num value={webhook.successful_deliveries} />} />
            <StatTile tone="bad" label={t("Failed")} value={<Num value={webhook.failed_deliveries} />} />
            <StatTile label={t("Last Delivery")} value={<DateText value={webhook.last_delivery_at} />} />
          </Grid>
        </Card>
      </Grid>
      <Card title={t("Recent Deliveries")}>
        <DataTable<WebhookDelivery>
          id="webhook-deliveries"
          perPage={50}
          search={false}
          load={(params) => api.get<Page<WebhookDelivery>>(`${webhooksApi}/${webhook.id}/deliveries`, params)}
          filters={[{ name: "status", label: t("Status"), options: deliveryStatuses() }]}
          columns={[
            { id: "event_type", label: t("Event"), render: (delivery) => <Data>{delivery.event_type}</Data> },
            { id: "status", label: t("Status"), render: (delivery) => <DeliveryStatus delivery={delivery} /> },
            { id: "attempt_number", label: t("Attempt"), end: true, render: (delivery) => <Num value={delivery.attempt_number} /> },
            {
              id: "response",
              label: t("Response"),
              render: (delivery) => (
                <span className="stack small">
                  {delivery.response_status_code !== null && <span data-fmt="">{delivery.response_status_code}</span>}
                  {delivery.error_message && <span className="muted" data-raw="">{shortError(delivery.error_message)}</span>}
                </span>
              ),
            },
            { id: "started_at", label: t("Time"), render: (delivery) => <DateText value={delivery.started_at} /> },
          ]}
          empty={{ title: t("No deliveries yet"), text: t("Send a test event or wait for an event that this webhook asks for.") }}
        />
      </Card>
      <Dialog
        open={testing}
        title={t("Test Webhook")}
        onClose={() => setTesting(false)}
        actions={
          <>
            <Button onClick={() => setTesting(false)}>{t("Cancel")}</Button>
            <Button variant="primary" disabled={busy} onClick={() => void runTest()}>{t("Send Test Event")}</Button>
          </>
        }
      >
        <p>{t("Send a test webhook event?")}</p>
        <ErrorBox error={testError} />
      </Dialog>
      <ConfirmDelete
        open={deleting}
        title={t("Delete Webhook")}
        label={t("Delete")}
        lost={t("Delete the webhook {name}? Its delivery history is lost too. This cannot be undone.", { name: webhook.name })}
        onClose={() => setDeleting(false)}
        onDelete={remove}
      />
    </Stack>
  );
}
