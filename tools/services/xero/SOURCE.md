# Xero Accounting API and OAuth 2.0

- Read: 2026-12-26.
- Docs:
  - OpenAPI (vendor repository): `https://raw.githubusercontent.com/XeroAPI/Xero-OpenAPI/master/xero_accounting.yaml` and `https://raw.githubusercontent.com/XeroAPI/Xero-OpenAPI/master/xero-projects.yaml`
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
- `GET /api.xro/2.0/Organisation` for the connection test; `GET /api.xro/2.0/Users` gives the `UserID` needed by expense claims.
- `POST /api.xro/2.0/Invoices` with `Invoices[].Type: ACCREC`, `Contact` (ContactID or Name), `Date`, `DueDate` and `LineItems[]` (`Description`, `Quantity`, `UnitAmount`, `LineAmount`, optional `ItemCode`).
- `Idempotency-Key` header (max 128 characters; the OpenAPI file lists the parameter on createInvoices, createReceipt, createExpenseClaims and createTimeEntry) so a retry after a lost reply cannot make a second row. We send `twb-{integration_id}-xero-{entity}-{entity_id}`.
- Expenses: Xero creates expense claims from draft receipts. The client first does `PUT /api.xro/2.0/Receipts` with `Receipts[]` (`Date`, `Contact`, `LineItems[]` with `AccountCode`, `User.UserID`), reads `Receipts[0].ReceiptID`, then does `PUT /api.xro/2.0/ExpenseClaims` with `ExpenseClaims[]` (`Status: SUBMITTED`, `User.UserID`, `Receipts[].ReceiptID`). The claim id is `ExpenseClaims[0].ExpenseClaimID`. `POST /ExpenseClaims` is not a documented method and is refused by the stand-in.
- `POST /projects.xro/2.0/Projects/{projectId}/Time` with `userId`, `dateUtc`, `duration` (minutes), `description`; `timeEntryId` is saved.

## Limits and error replies

- `Idempotency-Key`: 128 characters maximum; the same key on a retry returns the first result without a second row.

Errors use the HTTP status and a JSON `Message` or OAuth `error` field. A 401 means the access token is expired or has no tenant; refresh and retry. 429 may include `Retry-After`. Xero access tokens last about 30 minutes; refresh tokens last longer and rotate.

## Where the docs leave a doubt

The rendered Xero developer pages returned "Not Authorized" to automated reads on 2026-12-26; the request fields above were checked against Xero's public OpenAPI files on GitHub. Xero line items for a real organisation may need an `AccountCode` or `ItemCode` with a default sales account; this build sends `ItemCode` only when the office set an item mapping.
