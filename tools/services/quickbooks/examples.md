# Made-up requests and replies in the documented shape

This is stand-in test data, not copied docs.

```
POST https://oauth.platform.intuit.com/oauth2/v1/tokens/bearer\nAuthorization: Basic <client_id:client_secret>\nContent-Type: application/x-www-form-urlencoded\n\ngrant_type=authorization_code&code=AUTH_CODE&redirect_uri=https://office.example.test/api/v1/integrations/quickbooks/callback\n\nHTTP/1.1 200 OK\n{"access_token":"ACCESS","refresh_token":"REFRESH","expires_in":3600,"token_type":"Bearer","realmId":"123456789"}\n\nGET https://sandbox-quickbooks.api.intuit.com/v3/company/123456789/companyinfo/123456789\nAuthorization: Bearer ACCESS\nrealmId: 123456789\n\nHTTP/1.1 200 OK\n{"CompanyInfo":{"CompanyName":"Example Company"}}\n\nPOST https://sandbox-quickbooks.api.intuit.com/v3/company/123456789/invoice\nAuthorization: Bearer ACCESS\nrealmId: 123456789\nContent-Type: application/json\n\n{"CustomerRef":{"value":"CUST1"},"Line":[{"Amount":100.0,"DetailType":"SalesItemLineDetail","SalesItemLineDetail":{"Qty":1,"UnitPrice":100.0,"ItemRef":{"value":"ITEM1","name":"Service"}}}]}\n\nHTTP/1.1 200 OK\n{"Invoice":{"Id":"QBINV1","SyncToken":"0"}}
```
