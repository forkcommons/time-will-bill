# getpeppr examples (made up, documented shapes)

GET /v1/identity
```
Authorization: Bearer sk_sandbox_...
```
Reply 200
```
{
  "environment": "sandbox",
  "legalEntity": { "companyName": "Example BV", "country": "BE", "address": { "line1": "Street 1", "city": "Gent", "zip": "9000" } },
  "identifiers": [ { "scheme": "0208", "value": "0123456789", "status": "verified" } ],
  "sandboxFirstSend": { "status": "ready", "line": { "vatCategory": "AE", "vatRate": 0 } }
}
```
POST /v1/invoices/import
```
Authorization: Bearer sk_sandbox_...
Content-Type: application/json
Idempotency-Key: timetracker-peppol-bridge-20261106-<sha256>

{ "file": "PD94bWwgdmVyc2lvbj0iMS4wIj8+", "filename": "INV-1.xml", "to": { "peppolId": "0208:9999999999" } }
```
Reply 201
```
{ "id": "doc-guid-1", "providerDocumentId": "doc-guid-1", "submissionId": "sub-1", "status": "submitted" }
```
GET /v1/invoices/doc-guid-1
```
{ "id": "doc-guid-1", "providerDocumentId": "doc-guid-1", "submissionId": "sub-1", "number": "INV-1",
  "environment": "sandbox", "status": "delivered", "updatedAt": "2026-11-06T09:49:49.133Z" }
```
Error 422
```
{ "error": "validation_failed", "violations": [ { "rule": "BR-01" } ] }
```
