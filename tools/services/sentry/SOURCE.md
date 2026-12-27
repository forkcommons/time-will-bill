# Sentry ingestion (error reports)

- Read: 2026-12-26.
- Docs read:
  - Envelopes: `https://develop.sentry.dev/sdk/foundations/envelopes/`
  - Envelope items: `https://develop.sentry.dev/sdk/foundations/envelopes/envelope-items/`
  - Event payloads: `https://develop.sentry.dev/sdk/foundations/envelopes/event-payloads/`
  - Transaction payloads: `https://develop.sentry.dev/sdk/foundations/envelopes/event-payloads/transaction/` (read 2026-12-26)
  - Authentication: `https://develop.sentry.dev/sdk/foundations/transport/authentication/`
  - Message interface: `https://develop.sentry.dev/sdk/data-model/event-payloads/message/`
  - Stack trace interface: `https://develop.sentry.dev/sdk/foundations/envelopes/event-payloads/stacktrace/`
  - DSN: `https://docs.sentry.io/concepts/key-terms/dsn-explainer/`
- Protocol: Sentry authentication version 7, Envelope endpoint `POST /api/{project_id}/envelope/`.
- Note: the transaction page was read on 2026-12-26 from the markdown address. Envelope items says a
  transaction item is item type `"transaction"`, may occur at most once in an envelope, carries the
  event `event_id` in the envelope header, and cannot share an envelope with an `"event"` item.
- Base address: from the office setting `sentry_dsn` (their own Sentry server only). Nothing is sent
  when the setting is empty.

## What we use

- DSN shape `{protocol}://{public_key}[:{secret_key}]@{host}[:{port}][{path}]/{project_id}`. The
  upload URL is `{protocol}://{host}[:{port}][{path}]/api/{project_id}/envelope/`.
- Headers: `Content-Type: application/x-sentry-envelope`, `X-Sentry-Auth: Sentry
  sentry_version=7, sentry_client=twb-monitoring/<version>, sentry_key=<public_key>[, sentry_secret=<secret_key>]`.
  `User-Agent: TimeWillBill` comes from `core::http`.
- Envelope header JSON (`dsn`, `sdk {name, version}`, `sent_at` RFC 3339 UTC, and `event_id` matching
  the payload), then the item header JSON (`type: "event"` or `"transaction"`, `length` = payload
  bytes), then the event JSON payload, each on its own line. Envelope items says the envelope header
  `event_id` MUST match the contained event or transaction.
- Event payload: required `event_id` (32 lowercase hex), `timestamp`, `platform`; we also send
  `level` (fatal | error | warning | info | debug), `release`, `environment`, `logentry {formatted,
  message}`, `exception {values: [{type, value}]}`, `tags`, `extra`, `sdk`, and `contexts.trace
  {trace_id, span_id}` when a span is open.
- Transaction item: item header `type: "transaction"`; payload has `type: "transaction"`,
  `start_timestamp` and `timestamp` (RFC 3339 or Unix seconds), `platform`, `release`,
  `environment`, `transaction` (method and route pattern only), `transaction_info {source: "route"}`,
  `contexts.trace {op: "http.server", description, trace_id, span_id, status}`, `spans: []`, `tags`
  with `http.method`, `http.route` and `http.status_code`, and `sdk`. One request is sampled with
  `sentry_traces_rate` (0 = none, 1 = every request), as the old `traces_sample_rate` setting did.
  No user id, address path with an id, or query string is sent. Error reports are never sampled.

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
- The transaction page says `contexts.trace` is recommended, while the anatomy text says a
  transaction must have it. We always send it. The page does not list the allowed `status` words;
  we send `ok` for 2xx/3xx, `invalid_argument` for 4xx and `internal_error` for 5xx from Sentry's
  span status set.
- `transaction_info.source` is documented as "should only be set by integrations"; Flask's
  integration in the old program set the route name the same way. We send `route`.
