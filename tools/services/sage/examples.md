# Made-up requests and replies in the documented shape

This is stand-in test data, not copied docs.

```
GET https://www.sageone.com/oauth2/auth/central?response_type=code&client_id=CLIENT&redirect_uri=https://office.example.test/api/v1/integrations/sage/callback&scope=full_access&state=STATE&filter=apiv3.1\n\nPOST https://oauth.accounting.sage.com/token\nContent-Type: application/x-www-form-urlencoded\n\ngrant_type=authorization_code&code=AUTH_CODE&redirect_uri=...&client_id=CLIENT&client_secret=SECRET\n\nHTTP/1.1 200 OK\n{"access_token":"ACCESS","refresh_token":"REFRESH","expires_in":3600,"token_type":"Bearer"}\n\nPOST https://api.accounting.sage.com/v3.1/sales_invoices\nAuthorization: Bearer ACCESS\nContent-Type: application/json\n\n{"sales_invoice":{"reference":"INV-9","date":"2026-03-01","due_date":"2026-03-31","contact_name":"Client One","notes":"","invoice_lines":[{"description":"Service","quantity":1,"unit_price":50.0}]}}\n\nHTTP/1.1 201 Created\n{"id":"1"}
```
