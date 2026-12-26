# Sage Business Cloud Accounting API and OAuth 2.0

- Read: 2026-12-26.
- Docs:
  - Sage Accounting developer docs (returned HTTP 403 to this agent on 2026-12-26): `https://developer.sage.com/accounting/`

## API version and addresses

Sage Business Cloud Accounting API v3.1 (`https://api.accounting.sage.com/v3.1`), OAuth 2.0. Authorize `https://www.sageone.com/oauth2/auth/central`, token `https://oauth.accounting.sage.com/token`. Endpoints are those already used by the old program: `/businesses` and `/sales_invoices`.

## What we use

- Authorize with `response_type=code`, `client_id`, `redirect_uri`, `scope=full_access`, `state` and `filter=apiv3.1`.
- Token exchange and refresh with form body `client_id`, `client_secret`, `grant_type`.
- `GET /v3.1/businesses` proves the token; `POST /v3.1/sales_invoices` sends a `sales_invoice` with `reference`, `date`, `due_date`, `contact_name`, `notes` and `invoice_lines`.

## Limits and error replies

The official developer site refused automated reads (HTTP 403). The request and reply shapes therefore follow the old program; a 401 means refresh the token, 4xx carries a message to show, 429/5xx retry later. The token reply is standard OAuth (`access_token`, `refresh_token`, `expires_in`).

## Where the docs leave a doubt

Sage documentation could not be read on the date above; endpoint and field names are unverified against the current public docs and come from the old connector. They are kept in one file so a later reader can correct them.
