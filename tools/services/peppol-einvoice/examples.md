# e-invoice.be examples (made up, documented shapes)

GET /api/me/
```
Authorization: Bearer <api key>
```
Reply 200
```
{ "id": "me", "name": "Example BV" }
```
POST /api/documents/ubl
```
Authorization: Bearer <api key>
Content-Type: multipart/form-data; boundary=...

--boundary
Content-Disposition: form-data; name="file"; filename="INV-1.xml"
Content-Type: application/xml

<?xml version="1.0"?><Invoice xmlns="urn:oasis:names:specification:ubl:schema:xsd:Invoice-2"></Invoice>
--boundary--
```
Reply 201
```
{ "id": "doc-1", "document_id": "doc-1" }
```
POST /api/documents/doc-1/send
```
Authorization: Bearer <api key>
```
Reply 200
```
{ "id": "doc-1", "message_id": "msg-1" }
```
Error 401
```
{ "error": "Unauthorized: API key is missing, invalid, or inactive" }
```
