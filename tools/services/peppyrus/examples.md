# Peppyrus examples (made up, documented shapes)

POST /v1/message
```
X-Api-Key: <key>
Content-Type: application/json

{
  "sender": "0208:0123456789",
  "recipient": "0208:9999999999",
  "documentType": "busdox-docid-qns::urn:oasis:names:specification:ubl:schema:xsd:Invoice-2::Invoice##urn:cen.eu:en16931:2017#compliant#urn:fdc:peppol.eu:2017:poacc:billing:3.0::2.1",
  "processType": "cenbii-procid-ubl::urn:fdc:peppol.eu:2017:poacc:billing:01:1.0",
  "fileName": "INV-1.xml",
  "fileContent": "PD94bWwgdmVyc2lvbj0iMS4wIj8+"
}
```
Reply 200
```
{ "id": "msg-1" }
```
GET /v1/message/msg-1
```
{ "id": "msg-1", "folder": "failed", "fileContent": "..." }
```
GET /v1/message/msg-1/report
```
{ "validationRules": [ { "type": "FATAL", "id": "BR-01", "message": "Missing invoice number" } ] }
```
Error 422
```
{ "message": "Incorrect documentType" }
```
