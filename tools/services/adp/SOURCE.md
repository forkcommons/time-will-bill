# ADP Workforce Now payroll API and OAuth 2.0

- Read: 2026-12-26.
- Docs:
  - Pay data input guide: `https://developers.adp.com/guides/api-guides/pay-data-input`
  - Pay data input API list: `https://developers.adp.com/apis/api-explorer/hcm-offrg-wfn/hcm-offrg-wfn-payroll-pay-data-input-v1-pay-data-input`
  - ADP payroll API overview: `https://developers.adp.com/articles/api/payroll`
  - ADP OAuth 2.0 guide: `https://developers.adp.com/articles/guide/oauth2`
  - Marketplace sample payloads: `https://deepwiki.com/adpllc/marketplace-sample-payloads/2.1-pay-data-input-apis`

## API version and addresses

ADP API `https://api.adp.com`, OAuth 2.0 authorize `https://accounts.adp.com/auth/oauth/v2/authorize`, token `https://accounts.adp.com/auth/oauth/v2/token`. The add call is `POST https://api.adp.com/events/payroll/v1/pay-data-input.add`; workers check is `GET https://api.adp.com/hr/v2/workers?$top=1`.

## What we use

- Authorize with `client_id`, `response_type=code`, `redirect_uri`, `scope=openid`, `state`; exchange with form body; refresh with refresh_token (fall back to client_credentials when no refresh token).
- Connection test reads workers with `$top=1`; 200 is OK, 401/403 is reported as reachable with a scope hint.
- Payroll push sends `POST /events/payroll/v1/pay-data-input.add` with `events[0].data.eventContext` (`payrollGroupCode: {codeValue}`, `payrollProcessingJobID`) and `events[0].data.transform.payDataInput.payeePayInputs[]` (`associateOID`, `payNumber`, `payrollProfilePayInputs[].payrollFileNumber`, `payInputs[].earningInputs[]` with `earningCode`, `modifierCode`, `numberOfHours`). The old `pay-data-input.modify` call was wrong for new entries and its fields were refused.
- The office sets `employee_mapping` as JSON: user id -> `{associate_oid, payroll_file_number}`, and `payroll_processing_job_id` for the open pay data batch. Without them the push stops with a clear error.

## Limits and error replies

ADP uses 401 for a bad token, 403 for missing scopes, 400 for an unknown field or wrong type, and 429/5xx to retry later. The event input API is asynchronous: an accepted request (202) can later fail in ADP. `events[0].eventID` becomes the batch id.

## Where the docs leave a doubt

The ADP developer pages render as a JavaScript application; the exact field names come from the public Pay Data Input guide and sample payload pages. `earningCode: REG` and `modifierCode: 1` are sent as the common regular-hours example; an office may need other codes. The old program sent `payrollPeriodStartDate`/`workers` to `.modify`, which is not the documented shape; that was replaced with `.add`.
