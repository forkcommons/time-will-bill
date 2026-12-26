# QuickBooks Online API and OAuth 2.0

- Read: 2026-12-26.
- Docs:
  - QuickBooks Online Accounting API (Invoice entity): `https://developer.intuit.com/app/developer/qbo/docs/api/accounting/all-entities/invoice`
  - QuickBooks OAuth 2.0: `https://developer.intuit.com/app/developer/qbo/docs/develop/authentication-and-authorization/oauth-2.0`

## API version and addresses

QuickBooks Online Accounting API v3 (`/v3/company/{realmId}/...`), OAuth 2.0. Base URLs: sandbox `https://sandbox-quickbooks.api.intuit.com`, production `https://quickbooks.api.intuit.com`. Authorize `https://appcenter.intuit.com/connect/oauth2`, token `https://oauth.platform.intuit.com/oauth2/v1/tokens/bearer`.

## What we use

- Authorize with `client_id`, `scope` (`com.intuit.quickbooks.accounting com.intuit.quickbooks.payment`), `redirect_uri`, `response_type=code`, `access_type=offline`, `state`.
- Token exchange and refresh with HTTP Basic (client id and secret) and form body (`grant_type=authorization_code|refresh_token`). The callback carries `realmId`; it is stored as `realm_id`.
- `GET /v3/company/{realm}/companyinfo/{realm}` for the connection test and company name.
- `GET /v3/company/{realm}/query?query=...` for Customer, Item, Account and Invoice lookups.
- `POST /v3/company/{realm}/invoice` (create and sparse update with Id and SyncToken), `/purchase` (expense), `/payment` (paid invoice), `/timeactivity` (hours). All calls send `Authorization: Bearer` and `realmId`.

## Limits and error replies

QuickBooks returns HTTP 400 with `fault.error[0].detail` or `.message` for a bad request, 401 for an expired token, and 429/5xx with a retry later. Access tokens last about one hour; refresh tokens rotate. The docs require the exact `redirect_uri` and the realm id header on company calls. A sparse update needs the current `SyncToken`.

## Where the docs leave a doubt

The docs do not list every query response field we read (`QueryResponse.Invoice`, `QueryResponse.Customer`); we read only `Id` and `SyncToken`. The old program stored customer and item mappings in the integration row; we keep the same shape.
