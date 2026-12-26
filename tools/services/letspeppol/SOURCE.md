# Let’s Peppol (be.letspeppol.org)

- Read: 2026-12-26.
- Docs: the public site `https://be.letspeppol.org/docs` is an application shell and publishes no
  public OpenAPI or Markdown description. We used the old program's bridge adapter
  (peppol_bridge/providers/letspeppol.py) and the site's own front-end routes as the only
  available description.
- Auth: OAuth2 client credentials at `POST {base}/kyc/auth/oauth2/token` with HTTP Basic
  (client id, client secret), form `grant_type=client_credentials&scope=service`. The token is
  sent as `Authorization: Bearer ...`.

## What we use

- `GET /proxy/sapi/registry?peppolId=<scheme:id>` to check credentials (test).
- `POST /proxy/sapi/document` with `{ direction: "OUTGOING", type, ownerPeppolId, partnerPeppolId,
  ubl }` to create a document; reply has `id`.
- `PUT /proxy/sapi/document/{id}/reschedule` with the created document to schedule sending.
- `POST /proxy/sapi/document/status` with `[ "<id>" ]`: reply is a list with `processedStatus`.
- `GET /proxy/sapi/document?size=<n>`: inbound documents list.
- `PUT /proxy/sapi/document/downloaded` with a JSON array of ids (optional `?noArchive=true`).

## Limits and error replies

- No public description of limits. The adapter treats status >= 400 as an error and reads the
  first line of the body (up to 500 characters).
- The adapter clamps inbox size to 1..500.

## Doubts

- Official public docs were not found. The paths and shapes come from the old program only; an
  office that changes provider should confirm them with the provider.
