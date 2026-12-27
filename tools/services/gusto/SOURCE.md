# Gusto Embedded Payroll API and OAuth 2.0

- Read: 2026-12-26.
- Docs:
  - Getting setup (API version header): `https://docs.gusto.com/app-integrations/docs/getting-setup`
  - Gusto OAuth 2.0: `https://docs.gusto.com/embedded-payroll/docs/oauth2`
  - Create an off-cycle payroll: `https://docs.gusto.com/embedded-payroll/reference/post-v1-companies-company_id-payrolls`
  - Update a payroll by ID: `https://docs.gusto.com/embedded-payroll/reference/put-v1-companies-company_id-payrolls-payroll_id`
  - Public OpenAPI example: `https://raw.githubusercontent.com/konfig-sdks/openapi-examples/main/gusto/embedded-payroll/openapi.yaml`

## API version and addresses

Gusto API `https://api.gusto.com/v1`, OAuth 2.0 (`/oauth/authorize`, `/oauth/token`). The client sends `X-Gusto-API-Version: 2026-12-01` unless the integration sets `api_version`.

## What we use

- Authorize with `client_id`, `redirect_uri`, `response_type=code`, `state`; exchange with form body client id, secret, code, redirect_uri, grant_type; refresh with refresh_token.
- `GET /v1/companies/{company_uuid}` for the connection test.
- Payroll push uses the documented two-step flow: `POST /v1/companies/{company_uuid}/payrolls` creates an unprocessed off-cycle payroll with `off_cycle: true`, `off_cycle_reason: "Correction"`, `start_date`, `end_date` and `employee_uuids[]`; the reply `uuid` is the payroll id. Then `PUT /v1/companies/{company_uuid}/payrolls/{payroll_uuid}` sends `employee_compensations[]` with `employee_uuid`, `job_uuid` and `hourly_compensations[]` (`name: "Regular Hours"`, `hours` as text, `job_uuid`).
- The office sets `employee_mapping` in the integration config as JSON: Time Will Bill user id -> `{employee_uuid, job_uuid}`. Without the mapping the push stops with a clear error and makes no wrong request.

## Limits and error replies

The docs require `X-Gusto-API-Version`; without it the answer depends on the app portal version. 401 refreshes; 404 unknown company/payroll; 422 validation details; 429/5xx retry later. Payrolls with the same pay period cannot be created twice. Create returns 200 (some older docs say 202 for async submit); the client accepts 200 or 201.

## Where the docs leave a doubt

The old program posted `employee_compensations` directly on POST; current docs moved compensations to the PUT update. `off_cycle_reason: "Correction"` includes external benefits/deductions; the docs list `Adhoc` in newer versions but the embedded OpenAPI enum has Bonus/Correction/Dismissed employee/Transition from old pay schedule, so Correction is used. Real Gusto requires valid employee and job UUIDs from the company; they come from the config mapping.
