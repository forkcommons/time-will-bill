# Let’s Peppol examples (made up, from the old adapter's shape)

POST /kyc/auth/oauth2/token
```
Authorization: Basic <base64(client_id:client_secret)>
Content-Type: application/x-www-form-urlencoded

grant_type=client_credentials&scope=service
```
Reply 200
```
{ "access_token": "tok_test", "expires_in": 3600, "token_type": "Bearer" }
```
GET /proxy/sapi/registry?peppolId=0208%3A0123456789
```
Authorization: Bearer tok_test
```
Reply 200
```
{ "peppolId": "0208:0123456789", "peppolActive": true, "accessPoint": "example" }
```
POST /proxy/sapi/document
```
Authorization: Bearer tok_test
Content-Type: application/json

{ "direction": "OUTGOING", "type": "INVOICE", "ownerPeppolId": "0208:0123456789",
  "partnerPeppolId": "0208:9999999999", "ubl": "<Invoice/>" }
```
Reply 200
```
{ "id": "11111111-1111-1111-1111-111111111111", "direction": "OUTGOING", "processedStatus": "created" }
```
POST /proxy/sapi/document/status
```
[ "11111111-1111-1111-1111-111111111111" ]
```
Reply 200
```
[ { "id": "11111111-1111-1111-1111-111111111111", "processedStatus": "failed",
    "partnerPeppolId": "0208:9999999999", "direction": "OUTGOING" } ]
```
Error 401
```
{ "error": "Unauthorized" }
```
