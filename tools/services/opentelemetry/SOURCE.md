# OpenTelemetry OTLP/HTTP (traces and metrics)

- Read: 2026-12-26.
- Doc read: `https://opentelemetry.io/docs/specs/otlp/` (OTLP specification, HTTP and JSON encoding).
- Protocol: OTLP/HTTP with JSON Protobuf encoding (`Content-Type: application/json`).
- Base address: the office setting `otel_exporter_otlp_endpoint`, normalised without a trailing
  `/v1/logs` or `/`. Token: `otel_exporter_otlp_token` (secret office setting). Nothing is sent when
  either is empty.

## What we use

- `POST {base}/v1/metrics` with `ExportMetricsServiceRequest` in JSON; `POST {base}/v1/traces` with
  `ExportTraceServiceRequest` in JSON.
- `Authorization` header from the token: `Basic ...` as given, `Basic base64(instance:token)` when the
  token has a colon, else `Basic token`.
- JSON rules: lowerCamelCase keys only; `traceId`/`spanId` are lowercase hex strings (32/16);
  enum fields are integers (`kind: 1` INTERNAL, `aggregationTemporality: 2` CUMULATIVE,
  `isMonotonic: true`); 64-bit integers (times, counts, `asInt`, `intValue`) are decimal strings;
  data points have `attributes: [{key, value: {stringValue|boolValue|intValue|doubleValue}}]`.
- Resource: `service.name=timetracker`, `service.version`, `deployment.environment`.
- Metrics: `http.server.duration`, `http.server.requests`, `http.server.errors`,
  `timetracker.invoice.created`, `timetracker.invoice.duration`, `timetracker.report.generated`,
  `timetracker.export.duration`, `background_job.success`, `background_job.failure`,
  `webhook.delivery.success`, `webhook.delivery.failure`, and the gauge
  `timetracker.active_timers`.
- Spans: scope `timetracker.business`, attributes include `install_id`; `user_id` only with an
  explicit detailed-analytics opt-in (the new program has none).

## Limits and error replies

- Body limit 64 MiB recommended; response limit 4 MiB. We send small batches (spans in batches of 500).
- All 4xx/5xx replies carry a Protobuf `Status`; over JSON we only read the HTTP status.
- Retryable statuses: 408, 429, 502, 503, 504. All other 4xx/5xx are not retried. A disconnect
  without a response is retried.
- 429/503 may carry `Retry-After` (seconds or HTTP-date); we honour whole seconds. If it is an
  HTTP-date, we wait for the next job interval.
- 200 with `partialSuccess` means something was rejected; clients must not retry. We only read the
  HTTP status for now (no `partialSuccess` handling).
- Not used: compression, paging, OAuth refresh, webhooks, signatures.

## Comparison: our call -> doc -> right or wrong

| Our call | Doc address | Verdict |
| --- | --- | --- |
| `POST {base}/v1/metrics` and `/v1/traces` | OTLP/HTTP endpoints | Right. |
| `Content-Type: application/json`; JSON Protobuf body | JSON Protobuf encoding | Right. |
| `traceId` 32 hex, `spanId` 16 hex, `kind` integer, times as decimal strings | JSON Protobuf encoding | Right. |
| `bucketCounts` one more than `explicitBounds`, counts as strings | OTLP JSON / metrics | Right. |
| Retry 408/429/502/503/504 and disconnects; drop other 4xx/5xx | Retry rules | Right. |
| Honor `Retry-After` seconds | Failures and retries | Right; HTTP-date not parsed. |
| `partialSuccess` ignored | Success responses | Doubt: we do not read `rejectedDataPoints`/`rejectedSpans`. |

## Office network

Calls go through `core::http`, which refuses private and loopback addresses unless the core office
setting `allow_private_addresses` is on. An office collector or Sentry server on its own network
needs that setting; the help text of the monitoring screen says so. That setting has no screen yet
(SHARED).

## Doubts

- The OTLP page links JSON examples outside itself; the field names and types were taken from the
  JSON Protobuf rules and the OTLP message/field names.
- `partialSuccess` is accepted as success, which matches "do not retry", but the rejected count is
  not logged.
