# Sage Business Cloud Accounting API and OAuth 2.0

- Read: 2026-12-26.
- Docs:
  - Sage Accounting developer docs (`https://developer.sage.com/accounting/`) returned HTTP 403 to this agent on 2026-12-26.
  - Public OpenAPI 3.0 description of Sage Business Cloud Accounting API v3.1, read from the community TypeScript SDK mirror on GitHub: `https://raw.githubusercontent.com/chrisjohnleah/sage-business-cloud-accounting-api-ts/main/openapi/sage-accounting-3.1.0.json` (found through `https://developer.sage.com/accounting/apis/sagebusinesscloudaccounting/3.1.0/accounting.md` in web search).

## API version and addresses

Sage Business Cloud Accounting API v3.1 (`https://api.accounting.sage.com/v3.1`), OAuth 2.0. Authorize `https://www.sageone.com/oauth2/auth/central`, token `https://oauth.accounting.sage.com/token`.

## What we use

- Authorize with `response_type=code`, `client_id`, `redirect_uri`, `scope=full_access`, `state` and `filter=apiv3.1`.
- Token exchange and refresh with form body `client_id`, `client_secret`, `grant_type`.
- `GET /v3.1/businesses` proves the token.
- `GET /v3.1/ledger_accounts?visible_in=sales&items_per_page=25` finds a sales ledger account for invoice lines (or the config `sales_ledger_account_id`).
- `GET /v3.1/contacts?search=..&contact_type_id=CUSTOMER&items_per_page=25` finds the client; `POST /v3.1/contacts` with `{"contact":{"name":..,"contact_type_ids":["CUSTOMER"]}}` makes one when missing. Contacts are remembered in `contact_mappings`.
- `POST /v3.1/sales_invoices` with `{"sales_invoice":{"contact_id":..,"date":..,"due_date":..,"reference":..,"notes":..,"invoice_lines":[{"description":..,"ledger_account_id":..,"unit_price":..,"quantity":..}]}}`. The OpenAPI requires `contact_id`, `date`, `invoice_lines`; each line requires `description`, `ledger_account_id`, `unit_price`. Linked invoices are skipped on a second sync.
- `GET /v3.1/sales_invoices?items_per_page=25` reads `$items[].id` when needed; replies carry `$items`, `$page`, `$total`.

## Limits and error replies

The official developer site refused automated reads (HTTP 403). A 401 means refresh the token, 4xx carries a message to show, 429/5xx retry later. Lists use `items_per_page` between 25 and 500 and reply with `$items`. The token reply is standard OAuth (`access_token`, `refresh_token`, `expires_in`).

## Where the docs leave a doubt

The OpenAPI was read from a GitHub mirror of the vendor document, not directly from developer.sage.com. The v3.1 line description says `tax_amount` is required unless the tax rate is zero/exempt/no tax; this build sends no `tax_rate_id`/`tax_amount`, so a real business may require a tax rate mapping. The first sales ledger account is used for all lines until an office sets `sales_ledger_account_id`.
