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
  ErrorBox,
  Facts,
  Form,
  Loading,
  Num,
  PageHead,
  Stack,
  t,
  useToast,
  type Values,
} from "../../kit";
import { monitoringFields } from "./fields.ts";
import type { MonitoringStatus } from "./types/index.ts";

const SETTINGS_API = "/api/v1/settings/monitoring";

interface Clearing {
  key: string;
  title: string;
  lost: string;
}

export default function Monitoring() {
  const client = useQueryClient();
  const toast = useToast();
  const [clearing, setClearing] = useState<Clearing | null>(null);
  const clear = async () => {
    if (!clearing) return;
    await api.put(SETTINGS_API, { [clearing.key]: null });
    await Promise.all([
      client.invalidateQueries({ queryKey: ["settings", "monitoring"] }),
      client.invalidateQueries({ queryKey: ["monitoring", "status"] }),
      client.invalidateQueries({ queryKey: ["me"] }),
    ]);
    toast(t("Cleared"));
  };
  const status = useQuery({
    queryKey: ["monitoring", "status"],
    queryFn: () => api.get<MonitoringStatus>("/api/v1/monitoring/status"),
  });
  const settings = useQuery({
    queryKey: ["settings", "monitoring"],
    queryFn: () => api.get<Values>(SETTINGS_API),
  });
  return (
    <Stack gap="large">
      <PageHead
        title={t("Monitoring")}
        sub={t("Error reports and metrics go only to the server you set here. Nothing is sent by default.")}
      />
      <ErrorBox error={status.error} retry={() => void status.refetch()} />
      {status.isPending && <Loading />}
      {status.data && (
        <Card title={t("What is on now")}>
          <Facts
            items={[
              [
                t("OpenTelemetry address"),
                status.data.otlp_endpoint ? (
                  <span style={{ overflowWrap: "anywhere" }}><Data>{status.data.otlp_endpoint}</Data></span>
                ) : (
                  t("Not set")
                ),
              ],
              [
                t("Traces"),
                <Badge tone={status.data.tracing_active ? "good" : "neutral"}>
                  {status.data.tracing_active ? t("On") : t("Off")}
                </Badge>,
              ],
              [
                t("Metrics"),
                <Badge tone={status.data.metrics_active ? "good" : "neutral"}>
                  {status.data.metrics_active ? t("On") : t("Off")}
                </Badge>,
              ],
              [
                t("Error reports (Sentry)"),
                !status.data.sentry_dsn_set
                  ? t("Not set")
                  : status.data.sentry_enabled
                    ? t("Ready")
                    : t("The address is not a Sentry address"),
              ],
              [t("Error reports waiting"), <Num value={status.data.pending_errors} />],
              [t("Active timers"), <Num value={status.data.active_timers} />],
              [
                t("Last metrics export"),
                status.data.last_metrics_export_at ? (
                  <DateText value={status.data.last_metrics_export_at} />
                ) : (
                  t("Never")
                ),
              ],
              [
                t("Last traces export"),
                status.data.last_traces_export_at ? (
                  <DateText value={status.data.last_traces_export_at} />
                ) : (
                  t("Never")
                ),
              ],
              [t("Metrics address"), <Data>{status.data.metrics_path}</Data>],
              [t("Metrics key"), status.data.metrics_token_set ? t("Set") : t("Not set")],
              [t("Deployment name"), <Data>{status.data.deployment_env}</Data>],
              [
                t("Installation id"),
                <span style={{ overflowWrap: "anywhere" }}><Data>{status.data.install_id}</Data></span>,
              ],
            ]}
          />
        </Card>
      )}
      <Card title={t("Settings")}>
        <ErrorBox error={settings.error} retry={() => void settings.refetch()} />
        {settings.isPending && <Loading />}
        {settings.data && (
          <Form
            fields={monitoringFields()}
            values={settings.data}
            submitLabel={t("Save")}
            onSubmit={async (next) => {
              await api.put(SETTINGS_API, next);
              await Promise.all([
                client.invalidateQueries({ queryKey: ["settings", "monitoring"] }),
                client.invalidateQueries({ queryKey: ["monitoring", "status"] }),
                client.invalidateQueries({ queryKey: ["me"] }),
              ]);
              toast(t("Saved"));
            }}
          />
        )}
        {status.data && (status.data.otlp_token_set || status.data.sentry_dsn_set || status.data.metrics_token_set) && (
          <div className="row">
            {status.data.otlp_token_set && (
              <Button
                small
                variant="danger"
                onClick={() =>
                  setClearing({
                    key: "otel_exporter_otlp_token",
                    title: t("Clear the OpenTelemetry token?"),
                    lost: t("The saved token is removed. Traces and metrics stop going to your server until you enter a new token and save."),
                  })
                }
              >
                {t("Clear OpenTelemetry token")}
              </Button>
            )}
            {status.data.sentry_dsn_set && (
              <Button
                small
                variant="danger"
                onClick={() =>
                  setClearing({
                    key: "sentry_dsn",
                    title: t("Clear the error report address?"),
                    lost: t("The saved Sentry address is removed. Error reports stop going to your Sentry server until you enter it again."),
                  })
                }
              >
                {t("Clear error report address")}
              </Button>
            )}
            {status.data.metrics_token_set && (
              <Button
                small
                variant="danger"
                onClick={() =>
                  setClearing({
                    key: "metrics_token",
                    title: t("Clear the metrics key?"),
                    lost: t("The saved metrics key is removed. The metrics address is then open to anybody who can reach the program until you set a new key."),
                  })
                }
              >
                {t("Clear metrics key")}
              </Button>
            )}
          </div>
        )}
      </Card>
      <ConfirmDelete
        open={clearing !== null}
        title={clearing?.title ?? ""}
        lost={clearing?.lost ?? ""}
        label={t("Clear")}
        onClose={() => setClearing(null)}
        onDelete={clear}
      />
      <Card title={t("How it works")}>
        <ul>
          <li>{t("Prometheus reads the numbers at the metrics address.")}</li>
          <li>{t("OpenTelemetry traces and metrics go to the address and token you set, and only to that server.")}</li>
          <li>{t("Error reports go to your own Sentry server, and only to it.")}</li>
          <li>{t("The program sends nothing until you set an address.")}</li>
        </ul>
      </Card>
    </Stack>
  );
}
