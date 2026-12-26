# Peppyrus API

- Read: 2026-12-26.
- Docs: `https://api.peppyrus.be/v1/openapi.json` (OpenAPI 3.0.2, API version 1.0.0, server `/v1`
  = `https://api.peppyrus.be/v1`; test API `https://api.test.peppyrus.be/v1`).
- Auth: API key in header `X-Api-Key` (security scheme `API key`). No `Authorization` header.

## What we use

- `GET /organization/info` to check credentials (test).
- `POST /message` with JSON `sender`, `recipient` (scheme:id), `documentType`
  (`busdox-docid-qns::<doc type>`), `processType` (`cenbii-procid-ubl::<process>`), `fileName`,
  `fileContent` (base64 UBL). Reply `{ "id": ... }`.
- `GET /message/{id}` for the folder (`outbox`, `sent`, `failed`) and document info.
- `GET /message/{id}/report` when the folder is `failed`: `validationRules[]` with `type`
  (`FATAL`), `id`, `message`.

## Limits and error replies

- Documented 4xx replies: 400, 401 (bad key), 403, 404, 422 (for example "Incorrect documentType"
  when documentType is not prefixed with `busdox-docid-qns::`).
- No rate limit is documented in the OpenAPI.

## Doubts

- The OpenAPI does not list status codes for every operation; the old adapter treated every
  status >= 400 as an error and read `id` or `message_id` from the reply. We keep that.
