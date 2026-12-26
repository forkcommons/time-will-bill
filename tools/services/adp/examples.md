# Made-up requests and replies in the documented shape

This is stand-in test data, not copied docs.

```
POST https://accounts.adp.com/auth/oauth/v2/token\nContent-Type: application/x-www-form-urlencoded\n\ngrant_type=authorization_code&code=AUTH_CODE&redirect_uri=...&client_id=CLIENT&client_secret=SECRET\n\nHTTP/1.1 200 OK\n{"access_token":"ACCESS","refresh_token":"REFRESH","expires_in":3600,"token_type":"Bearer"}\n\nPOST https://api.adp.com/events/payroll/v1/pay-data-input.modify\nAuthorization: Bearer ACCESS\nContent-Type: application/json\n\n{"events":[{"data":{"eventContext":{"payrollGroupCode":"DEFAULT"},"transform":{"payDataInput":{"payrollPeriodStartDate":"2026-03-01","payrollPeriodEndDate":"2026-03-07","workers":[{"hours":2}]}}}}]}\n\nHTTP/1.1 200 OK\n{"events":[{"eventID":"ADP-BATCH-1"}]}
```
