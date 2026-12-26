# Sentry ingestion (error reports)

- Read: 2026-12-26.
- Docs read:
  - Envelopes: `https://develop.sentry.dev/sdk/data-model/envelopes/`
  - Authentication: `https://develop.sentry.dev/sdk/foundations/transport/authentication/`
  - Event payloads: `https://develop.sentry.dev/sdk/foundations/envelopes/event-payloads/`
  - Message interface: `https://develop.sentry.dev/sdk/data-model/event-payloads/message/`
  - Stack trace interface: `https://develop.sentry.dev/sdk/foundations/envelopes/event-payloads/stacktrace/`
  - DSN: `https://docs.sentry.io/concepts/key-terms/dsn-explainer/`
- Protocol: Sentry authentication version 7, Envelope endpoint `POST /api/{project_id}/envelope/`.
- Base address: from the office setting `sentry_dsn` (their own Sentry server only). Nothing is sent
  when the setting is empty.

## What we use

- DSN shape `{protocol}://{public_key}[:{secret_key}]@{host}[:{port}][{path}]/{project_id}`. The
  upload URL is `{protocol}://{host}[:{port}][{path}]/api/{project_id}/envelope/`.
- Headers: `Content-Type: application/x-sentry-envelope`, `X-Sentry-Auth: Sentry
  sentry_version=7, sentry_client=twb-monitoring/<version>, sentry_key=<public_key>[, sentry_secret=<secret_key>]`.
  `User-Agent: TimeWillBill` comes from `core::http`.
- Envelope header JSON (`dsn`, `sdk {name, version}`, `sent_at` RFC 3339 UTC), then the item header
  JSON (`type: "event"`, `length` = event payload bytes), then the event JSON payload, each on its own
  line.
- Event payload: required `event_id` (32 lowercase hex), `timestamp`, `platform`; we also send
  `level` (fatal | error | warning | info | debug), `release`, `environment`, `logentry {formatted,
  message}`, `exception {values: [{type, value}]}`, `tags`, `extra`, `sdk`, and `contexts.trace
  {trace_id, span_id}` when a span is open.

## Limits and error replies

- Envelope headers are one compact JSON line, no newlines. Item `length` is required when the payload
  has newlines; the payload then ends with `\n` (not counted in `length`).
- A request with no authentication is 403. Rate limits are 429 (possibly with `Retry-After` or
  `X-Sentry-Rate-Limits`). 5xx and timeouts can be tried again. 4xx other than 429 (bad request,
  bad key, no such project, too large) are not tried again.
- We keep reports in `monitoring_errors` until sent. A 2xx marks it sent. 408/429/502/503/504 and
  network errors keep it for the next run (at most 10 tries), `Retry-After` seconds are honoured.
  Other 4xx/5xx drops the report (`given_up_at`).
- Not used: pages, OAuth tokens, webhooks, signatures (the office's own Sentry server only).

## Comparison: our call -> doc -> right or wrong

| Our call | Doc address | Verdict |
| --- | --- | --- |
| `POST /api/{project_id}/envelope/` with `Content-Type: application/x-sentry-envelope` | Envelopes | Right. |
| `X-Sentry-Auth: Sentry sentry_version=7, sentry_client=..., sentry_key=...` (+ `sentry_secret`) | Authentication | Right. |
| Envelope header `dsn`, `sdk`, `sent_at`; item header `type: "event"`, `length` | Envelopes | Right. |
| Event `event_id` 32 lowercase hex, `timestamp` RFC 3339, `platform: "rust"` | Event payloads | Right. |
| Event `logentry.formatted` and `logentry.message` | Message interface | Right. |
| Event `exception.values[].type` and `.value` without `stacktrace` | Stack trace interface (frames optional) | Right; no frames are captured. |
| 429 with `Retry-After` seconds | Authentication / rate limits | Right; HTTP-date `Retry-After` is not parsed, the report waits for the next interval instead. |
| 400/401/403/404/413 | Authentication / envelopes | Treated as not retryable; report dropped. |

## Office network

Calls go through `core::http`, which refuses private and loopback addresses unless the core office
setting `allow_private_addresses` is on. An office collector or Sentry server on its own network
needs that setting; the help text of the monitoring screen says so. That setting has no screen yet
(SHARED).

## Doubts

- The Envelopes page does not restate the event payload required fields; we took them from the Event
  Payloads page (`event_id`, `timestamp`, `platform`).
- `Retry-After` may also be an HTTP-date; we only read whole seconds and otherwise retry at the next
  10-second job run.
- Sentry `traces_sample_rate` is stored and shown but no transaction is created: the new program has
  no request middleware hook yet (SHARED). Error reports themselves are never sampled.
