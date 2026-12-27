# Made-up requests and replies in the documented shape

This is stand-in test data, not copied docs.

```
POST https://api.gusto.com/oauth/token
Content-Type: application/x-www-form-urlencoded

client_id=CLIENT&client_secret=SECRET&redirect_uri=...&code=AUTH_CODE&grant_type=authorization_code

HTTP/1.1 200 OK
{"access_token":"ACCESS","refresh_token":"REFRESH","expires_in":7200,"token_type":"Bearer","company_uuid":"COMP1"}

GET https://api.gusto.com/v1/companies/COMP1
Authorization: Bearer ACCESS
X-Gusto-API-Version: 2026-12-01

HTTP/1.1 200 OK
{"name":"Example Co"}

POST https://api.gusto.com/v1/companies/COMP1/payrolls
Authorization: Bearer ACCESS
X-Gusto-API-Version: 2026-12-01
Content-Type: application/json

{"off_cycle":true,"off_cycle_reason":"Correction","start_date":"2026-03-01","end_date":"2026-03-07","employee_uuids":["EMP1"]}

HTTP/1.1 200 OK
{"uuid":"GUSTO-BATCH-1"}

PUT https://api.gusto.com/v1/companies/COMP1/payrolls/GUSTO-BATCH-1
Authorization: Bearer ACCESS
X-Gusto-API-Version: 2026-12-01
Content-Type: application/json

{"employee_compensations":[{"employee_uuid":"EMP1","job_uuid":"JOB1","hourly_compensations":[{"name":"Regular Hours","hours":"2","job_uuid":"JOB1"}]}]}

HTTP/1.1 200 OK
{"uuid":"GUSTO-BATCH-1"}
```
