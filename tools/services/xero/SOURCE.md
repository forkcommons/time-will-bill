# Xero Accounting API and OAuth 2.0

- Read: 2026-12-26.
- Docs:
  - Invoices: `https://developer.xero.com/documentation/api/accounting/invoices`
  - Expense Claims: `https://developer.xero.com/documentation/api/accounting/expense-claims`
  - Organisation: `https://developer.xero.com/documentation/api/accounting/organisation`
  - OAuth 2.0 auth flow: `https://developer.xero.com/documentation/guides/oauth2/auth-flow/`
  - Projects overview and time: `https://developer.xero.com/documentation/projects/overview/`

## API version and addresses

Xero Accounting API 2.0 (`https://api.xero.com/api.xro/2.0`), Xero Projects API 2.0 (`/projects.xro/2.0`), OAuth 2.0. Authorize `https://login.xero.com/identity/connect/authorize`, token `https://identity.xero.com/connect/token`, connections `https://api.xero.com/connections`.

## What we use

- Authorize with scopes `accounting.invoices accounting.payments accounting.contacts accounting.settings projects offline_access` and `state`.
- Token exchange and refresh with HTTP Basic; after exchange the tenant id is read from `/connections`.
- All API calls send `Authorization: Bearer` and `Xero-tenant-id`.
- `GET /api.xro/2.0/Organisation` for the connection test.
- `POST /api.xro/2.0/Invoices` with `Type: ACCREC`, `Contact` (ContactID or Name) and `LineItems`.
- `POST /api.xro/2.0/ExpenseClaims` for expenses and `POST /projects.xro/2.0/Projects/{projectId}/Time` for project time.

## Limits and error replies

Errors use the HTTP status and a JSON `Message` or OAuth `error` field. A 401 means the access token is expired or has no tenant; refresh and retry. 429 may include `Retry-After`. Xero access tokens last about 30 minutes; refresh tokens last longer and rotate.

## Where the docs leave a doubt

The Projects time endpoint is on a separate API surface; the docs do not publish a fixed rate number on the page read, so the client applies backoff on 429/5xx.
