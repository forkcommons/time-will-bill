import { useQuery, useQueryClient } from "@tanstack/react-query";
import {
  api,
  Badge,
  Card,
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

export default function Monitoring() {
  const client = useQueryClient();
  const toast = useToast();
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
      </Card>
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
