# Made-up requests and replies in the documented shape

This is stand-in test data, not copied docs.

```
POST https://api.gusto.com/oauth/token\nContent-Type: application/x-www-form-urlencoded\n\nclient_id=CLIENT&client_secret=SECRET&redirect_uri=...&code=AUTH_CODE&grant_type=authorization_code\n\nHTTP/1.1 200 OK\n{"access_token":"ACCESS","refresh_token":"REFRESH","expires_in":7200,"token_type":"Bearer","company_uuid":"COMP1"}\n\nGET https://api.gusto.com/v1/companies/COMP1\nAuthorization: Bearer ACCESS\nX-Gusto-API-Version: 2026-06-15\n\nHTTP/1.1 200 OK\n{"name":"Example Co"}\n\nPOST https://api.gusto.com/v1/companies/COMP1/payrolls\nAuthorization: Bearer ACCESS\nX-Gusto-API-Version: 2026-06-15\nContent-Type: application/json\n\n{"start_date":"2026-03-01","end_date":"2026-03-07","employee_compensations":[{"hours":2,"job_worked":{"hours":2}}]}\n\nHTTP/1.1 200 OK\n{"uuid":"GUSTO-BATCH-1"}
```
