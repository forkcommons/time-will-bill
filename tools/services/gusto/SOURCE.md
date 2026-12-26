# Gusto Embedded Payroll API and OAuth 2.0

- Read: 2026-12-26.
- Docs:
  - Getting setup (API version header): `https://docs.gusto.com/app-integrations/docs/getting-setup`
  - Gusto OAuth 2.0: `https://docs.gusto.com/embedded-payroll/docs/oauth2`
  - Gusto Embedded Payroll API reference: `https://docs.gusto.com/embedded-payroll/reference`

## API version and addresses

Gusto API `https://api.gusto.com/v1`, OAuth 2.0 (`/oauth/authorize`, `/oauth/token`). The client sends `X-Gusto-API-Version: 2026-06-15` (the old program default) unless the integration sets `api_version`. The payroll create call is `POST https://api.gusto.com/v1/companies/{company_uuid}/payrolls`.

## What we use

- Authorize with `client_id`, `redirect_uri`, `response_type=code`, `state`; exchange with form body client id, secret, code, redirect_uri, grant_type; refresh with refresh_token.
- `GET /v1/companies/{company_uuid}` for the connection test.
- `POST /v1/companies/{company_uuid}/payrolls` with `start_date`, `end_date` and `employee_compensations` (hours per employee). A 200 or 201 reply with `uuid` is saved as the batch id.

## Limits and error replies

The docs require the `X-Gusto-API-Version` header; without it the answer depends on the app portal version. 401 means refresh; 422 carries validation details; 429/5xx retry later. Payrolls with the same pay period cannot be created twice.

## Where the docs leave a doubt

The exact payroll create body is a partner/sandbox shape inherited from the old program; the reference page is a JavaScript app and the path `/v1/companies/{company_uuid}/payrolls` could not be confirmed by an automated read. The client keeps the old shape and treats any 200/201 with `uuid` or `id` as success.
