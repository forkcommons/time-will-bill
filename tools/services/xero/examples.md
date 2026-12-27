# Made-up requests and replies in the documented shape

This is stand-in test data, not copied docs.

```
POST https://identity.xero.com/connect/token
Authorization: Basic <client_id:client_secret>
Content-Type: application/x-www-form-urlencoded

grant_type=authorization_code&code=AUTH_CODE&redirect_uri=https://office.example.test/api/v1/integrations/xero/callback

HTTP/1.1 200 OK
{"access_token":"ACCESS","refresh_token":"REFRESH","expires_in":1800,"token_type":"Bearer","scope":"accounting.invoices offline_access"}

GET https://api.xero.com/connections
Authorization: Bearer ACCESS

HTTP/1.1 200 OK
[{"tenantId":"TENANT1","tenantName":"Example Org"}]

POST https://api.xero.com/api.xro/2.0/Invoices
Authorization: Bearer ACCESS
Xero-tenant-id: TENANT1
Content-Type: application/json

{"Invoices":[{"Type":"ACCREC","Date":"2026-03-01","DueDate":"2026-03-31","Contact":{"Name":"Client One"},"LineItems":[{"Description":"Service","Quantity":1,"UnitAmount":100.0,"LineAmount":100.0}]}]}

HTTP/1.1 200 OK
{"Invoices":[{"InvoiceID":"XINV1"}]}

GET https://api.xero.com/api.xro/2.0/Users
Authorization: Bearer ACCESS
Xero-tenant-id: TENANT1

HTTP/1.1 200 OK
{"Users":[{"UserID":"XUSER1"}]}

PUT https://api.xero.com/api.xro/2.0/Receipts
Authorization: Bearer ACCESS
Xero-tenant-id: TENANT1
Content-Type: application/json

{"Receipts":[{"Date":"2026-03-02","Contact":{"Name":"Cafe"},"LineItems":[{"Description":"Lunch","Quantity":1,"UnitAmount":500.0,"LineAmount":500.0,"AccountCode":"200"}],"User":{"UserID":"XUSER1"}}]}

HTTP/1.1 200 OK
{"Receipts":[{"ReceiptID":"XREC1"}]}

PUT https://api.xero.com/api.xro/2.0/ExpenseClaims
Authorization: Bearer ACCESS
Xero-tenant-id: TENANT1
Content-Type: application/json

{"ExpenseClaims":[{"Status":"SUBMITTED","User":{"UserID":"XUSER1"},"Receipts":[{"ReceiptID":"XREC1"}]}]}

HTTP/1.1 200 OK
{"ExpenseClaims":[{"ExpenseClaimID":"XEXP1"}]}
```
