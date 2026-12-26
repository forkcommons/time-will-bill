# ADP Workforce Now payroll API and OAuth 2.0

- Read: 2026-12-26.
- Docs:
  - ADP payroll API overview: `https://developers.adp.com/articles/api/payroll`
  - ADP OAuth 2.0 guide: `https://developers.adp.com/articles/guide/oauth2`

## API version and addresses

ADP API `https://api.adp.com`, OAuth 2.0 authorize `https://accounts.adp.com/auth/oauth/v2/authorize`, token `https://accounts.adp.com/auth/oauth/v2/token`. The payroll input call is `POST https://api.adp.com/events/payroll/v1/pay-data-input.modify`; workers check is `GET https://api.adp.com/hr/v2/workers?$top=1`.

## What we use

- Authorize with `client_id`, `response_type=code`, `redirect_uri`, `scope=openid`, `state`; exchange with form body; refresh with refresh_token (fall back to client_credentials when no refresh token).
- Connection test reads workers with `$top=1`; 200 is OK, 401/403 is reported as reachable with a scope hint.
- Payroll push sends `events[0].data.eventContext.payrollGroupCode` and `transform.payDataInput` with start/end dates and workers. 200, 201 or 202 is success; `events[0].eventID` becomes the batch id.

## Limits and error replies

ADP uses 401 for a bad token, 403 for missing scopes, and 429/5xx to retry later. The event input API is asynchronous: an accepted request (202) can later fail in ADP.

## Where the docs leave a doubt

The pay-data-input event shape is inherited from the old connector; the overview page describes the payroll product but not every JSON field. The stand-in accepts only the shape the code sends.
