# Made-up requests and replies in the documented shape

This is stand-in test data, not copied docs.

```
POST https://identity.xero.com/connect/token\nAuthorization: Basic <client_id:client_secret>\nContent-Type: application/x-www-form-urlencoded\n\ngrant_type=authorization_code&code=AUTH_CODE&redirect_uri=https://office.example.test/api/v1/integrations/xero/callback\n\nHTTP/1.1 200 OK\n{"access_token":"ACCESS","refresh_token":"REFRESH","expires_in":1800,"token_type":"Bearer","scope":"accounting.invoices offline_access"}\n\nGET https://api.xero.com/connections\nAuthorization: Bearer ACCESS\n\nHTTP/1.1 200 OK\n[{"tenantId":"TENANT1","tenantName":"Example Org"}]\n\nPOST https://api.xero.com/api.xro/2.0/Invoices\nAuthorization: Bearer ACCESS\nXero-tenant-id: TENANT1\nContent-Type: application/json\n\n{"Invoices":[{"Type":"ACCREC","Date":"2026-03-01","DueDate":"2026-03-31","Contact":{"Name":"Client One"},"LineItems":[{"Description":"Service","Quantity":1,"UnitAmount":100.0,"LineAmount":100.0}]}]}\n\nHTTP/1.1 200 OK\n{"Invoices":[{"InvoiceID":"XINV1"}]}
```
