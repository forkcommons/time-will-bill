# getpeppr API

- Read: 2026-12-26.
- Docs:
  - `https://getpeppr.dev/docs.md`, `https://getpeppr.dev/llms.txt`, `https://getpeppr.dev/reference.md`
  - `https://getpeppr.dev/openapi.yaml` (OpenAPI 3.1.0, API version 1.0.0, server `https://api.getpeppr.dev/v1`)
- Auth: `Authorization: Bearer sk_sandbox_...` or `sk_live_...`.

## What we use

- `GET /v1/identity`: environment, legal entity (company name, country), identifiers
  (`scheme`, `value`, `status`) and `sandboxFirstSend`.
- `POST /v1/invoices/import`: base64 UBL in `file`, `filename`, `to: { peppolId: "scheme:id" }`.
  The API derives the sender from the key. Header `Idempotency-Key` names the invoice (its UBL
  without embedded attachments), recipient and UTC day. Reply has `providerDocumentId` or `id`.
- `GET /v1/invoices/{id}`: `status`; delivered statuses mean the document reached the recipient's
  access point (`delivered`, `acknowledged`, `in_process`, `under_query`,
  `conditionally_accepted`, `accepted`, `rejected`, `paid`, `partially_paid`), `submitted` is the
  outbox, `failed` and `no_action` are failures.

## Limits and error replies

- Rate limits per API key and account: sandbox 10/min per key, 50/min per account; starter 60/300;
  pro 120/600; business 300/1500.
- Documented failures: 400 (for example missing `to.peppolId`), 401, 403 `authz.scope_denied`,
  422 (validation failed, idempotency key reuse), 404, 429.
- `/v1/invoices/import` needs the recipient Peppol ID; getpeppr never derives routing from the UBL.

## Doubts

- Status names are listed in the docs and old adapter; we map unknown statuses to no folder.
