# Made-up requests and replies in the documented shape

This is stand-in test data, not copied docs.

```
POST https://accounts.adp.com/auth/oauth/v2/token
Content-Type: application/x-www-form-urlencoded

grant_type=authorization_code&code=AUTH_CODE&redirect_uri=...&client_id=CLIENT&client_secret=SECRET

HTTP/1.1 200 OK
{"access_token":"ACCESS","refresh_token":"REFRESH","expires_in":3600,"token_type":"Bearer"}

POST https://api.adp.com/events/payroll/v1/pay-data-input.add
Authorization: Bearer ACCESS
Content-Type: application/json

{"events":[{"data":{"eventContext":{"payrollGroupCode":{"codeValue":"G1"},"payrollProcessingJobID":"JOB123"},"transform":{"payDataInput":{"payeePayInputs":[{"associateOID":"OID1","payNumber":"1","payrollProfilePayInputs":[{"payrollFileNumber":"003001","payInputs":[{"payAllocation":{"allocationID":"1","allocationTypeCode":{"codeValue":"ALNUM"}},"earningInputs":[{"earningCode":{"codeValue":"REG"},"modifierCode":{"codeValue":"1"},"numberOfHours":2}]}]}]}]}}}}]}

HTTP/1.1 200 OK
{"events":[{"eventID":"ADP-BATCH-1"}]}
```
