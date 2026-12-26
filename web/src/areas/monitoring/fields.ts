// The fields of the monitoring settings page.
import type { Field } from "../../kit/form.ts";
import { t } from "../../kit/t.ts";

export const monitoringFields = (): Field[] => [
  {
    name: "otel_exporter_otlp_endpoint",
    label: t("OpenTelemetry address (OTLP/HTTP)"),
    type: "text",
    placeholder: t("https://otel.example.com/otlp"),
    help: t("Your own collector. Nothing is sent to it while this is empty. If the collector is on your own network, the office must allow calls to addresses in your own network."),
  },
  {
    name: "otel_exporter_otlp_token",
    label: t("OpenTelemetry token"),
    type: "password",
    help: t("Leave empty to keep the saved token. Use Clear below to remove it."),
  },
  {
    name: "enable_tracing",
    label: t("Send traces to the OpenTelemetry server"),
    type: "switch",
  },
  {
    name: "enable_metrics",
    label: t("Send metrics to the OpenTelemetry server"),
    type: "switch",
  },
  {
    name: "otel_metrics_export_interval_ms",
    label: t("Export interval in milliseconds"),
    type: "number",
    required: true,
    help: t("60000 is one minute."),
  },
  {
    name: "deployment_env",
    label: t("Deployment name"),
    type: "text",
    help: t("Shown with every trace and metric, for example production or test."),
  },
  {
    name: "otel_debug_logging",
    label: t("Log export details"),
    type: "switch",
  },
  {
    name: "sentry_dsn",
    label: t("Error report address (Sentry DSN)"),
    type: "password",
    help: t("Only your own Sentry server receives error reports. Leave empty to keep the saved address. Use Clear below to remove it. If the server is on your own network, the office must allow calls to addresses in your own network."),
  },
  {
    name: "sentry_traces_rate",
    label: t("Share of requests traced for error reports (0 to 1)"),
    type: "number",
    help: t("0 turns tracing off. 1 traces every request."),
  },
  {
    name: "metrics_token",
    label: t("Key for the metrics address"),
    type: "password",
    help: t("Readers of the metrics address must send it in the X-Metrics-Token header or the token parameter. Leave empty to keep the saved key. Use Clear below to remove it."),
  },
];
