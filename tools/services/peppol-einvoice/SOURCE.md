# e-invoice.be API

- Read: 2026-12-26.
- Docs: `https://docs.e-invoice.be/llms.txt`, `https://docs.e-invoice.be/openapi.json`
  (OpenAPI 3.1.0, API version 1.1.0, server `https://api.e-invoice.be`).
- Auth: `Authorization: Bearer <api key>` (HTTPBearer).

## What we use

- `GET /api/me/` to check credentials.
- `POST /api/documents/ubl` multipart form with file field `file` (application/xml): creates an
  invoice or credit note from UBL. Reply `DocumentResponse` with `id`.
- `POST /api/documents/{document_id}/send`: sends the document; optional query parameters
  `sender_peppol_scheme`, `sender_peppol_id`, `receiver_peppol_scheme`, `receiver_peppol_id`.

## Limits and error replies

- Documented error replies: 401 (API key missing, invalid or inactive), 404 (document not found),
  422 (validation error). Error shape `ErrorResponse` `{ "detail": ... }` or `{ "error": ... }`
  depending on endpoint; we treat every status >= 400 as an error.
- The docs describe one API host; sandbox and production use different companies, not hosts.

## Doubts

- The send reply field for the message id is not stable across versions; the old adapter read
  `message_id`, `messageId`, `id`, else the document id. We keep that.
