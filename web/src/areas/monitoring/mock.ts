// The pretend program for this area: used by `npm run dev`, the walk and tests.
import { ok, problem, type MockRoute } from "../../../mock/handle.ts";
import type { MonitoringStatus } from "./types/index.ts";

const SECRET_KEYS = new Set(["otel_exporter_otlp_token", "metrics_token", "sentry_dsn"]);
const DEFAULTS: Record<string, unknown> = {
  enable_tracing: true,
  enable_metrics: true,
  otel_exporter_otlp_endpoint: "",
  otel_exporter_otlp_token: "",
  otel_metrics_export_interval_ms: 60000,
  deployment_env: "production",
  otel_debug_logging: false,
  sentry_dsn: "",
  sentry_traces_rate: 0,
  metrics_token: "",
};

export function mock(): MockRoute[] {
  const saved: Record<string, unknown> = { ...DEFAULTS };
  const view = () => {
    const copy: Record<string, unknown> = { ...saved };
    for (const key of SECRET_KEYS) copy[key] = "";
    return copy;
  };
  const status = (): MonitoringStatus => {
    const endpoint = String(saved.otel_exporter_otlp_endpoint ?? "").trim();
    const tokenSet = String(saved.otel_exporter_otlp_token ?? "") !== "";
    const configured = endpoint !== "" && tokenSet;
    const dsn = String(saved.sentry_dsn ?? "").trim();
    const enabled = /^https?:\/\/[^@\s]+@[^/\s]+(\/[^/\s]+)*\/\d+$/.test(dsn);
    return {
      otlp_endpoint: endpoint,
      otlp_token_set: tokenSet,
      otel_configured: configured,
      tracing_active: configured && Boolean(saved.enable_tracing),
      metrics_active: configured && Boolean(saved.enable_metrics),
      export_interval_ms: Number(saved.otel_metrics_export_interval_ms ?? 60000),
      deployment_env: String(saved.deployment_env ?? "production"),
      otel_debug_logging: Boolean(saved.otel_debug_logging),
      sentry_dsn_set: dsn !== "",
      sentry_enabled: enabled,
      sentry_traces_rate: Number(saved.sentry_traces_rate ?? 0),
      metrics_token_set: String(saved.metrics_token ?? "") !== "",
      metrics_path: "/metrics",
      active_timers: 2,
      pending_errors: 0,
      last_metrics_export_at: configured && saved.enable_metrics ? "2026-03-04T09:59:00Z" : null,
      last_traces_export_at: configured && saved.enable_tracing ? "2026-03-04T09:59:00Z" : null,
      install_id: "0123456789abcdef0123456789abcdef",
    };
  };
  return [
    ["GET", "/api/v1/monitoring/status", () => ok(status())],
    ["GET", "/api/v1/settings/monitoring", () => ok(view())],
    ["PUT", "/api/v1/settings/monitoring", ({ body }) => {
      const input = body as Record<string, unknown>;
      if (input.otel_metrics_export_interval_ms !== undefined) {
        const n = Number(input.otel_metrics_export_interval_ms);
        if (!Number.isInteger(n) || n < 1 || n > 86_400_000) {
          return problem(400, "Enter a number from 1 to 86400000.", { fields: { otel_metrics_export_interval_ms: "Enter a number from 1 to 86400000." } });
        }
      }
      if (input.sentry_traces_rate !== undefined && input.sentry_traces_rate !== null && Number.isNaN(Number(input.sentry_traces_rate))) {
        return problem(400, "Enter a number, like 0.50.", { fields: { sentry_traces_rate: "Enter a number, like 0.50." } });
      }
      for (const [key, value] of Object.entries(input)) {
        if (!(key in DEFAULTS)) continue;
        if (SECRET_KEYS.has(key)) {
          // null clears the saved secret; an empty text keeps it.
          if (value === null) {
            saved[key] = "";
            continue;
          }
          if (String(value ?? "") === "") continue;
          saved[key] = String(value);
          continue;
        }
        if (key === "otel_metrics_export_interval_ms" || key === "sentry_traces_rate") saved[key] = Number(value);
        else if (typeof value === "boolean") saved[key] = value;
        else saved[key] = value === null || value === undefined ? "" : String(value);
      }
      return ok(view());
    }],
  ];
}
