# Made-up requests and replies in the documented shape

This is stand-in test data, not copied docs.

```
GET https://api.accounting.sage.com/v3.1/ledger_accounts?visible_in=sales&items_per_page=25
Authorization: Bearer ACCESS

HTTP/1.1 200 OK
{"$total":1,"$page":1,"$next":null,"$items":[{"id":"LEDGER1","displayed_as":"Sales"}]}

GET https://api.accounting.sage.com/v3.1/contacts?search=Client%20One&contact_type_id=CUSTOMER&items_per_page=25
Authorization: Bearer ACCESS

HTTP/1.1 200 OK
{"$total":0,"$items":[]}

POST https://api.accounting.sage.com/v3.1/contacts
Authorization: Bearer ACCESS
Content-Type: application/json

{"contact":{"name":"Client One","contact_type_ids":["CUSTOMER"]}}

HTTP/1.1 201 Created
{"id":"CONTACT1"}

POST https://api.accounting.sage.com/v3.1/sales_invoices
Authorization: Bearer ACCESS
Content-Type: application/json

{"sales_invoice":{"contact_id":"CONTACT1","date":"2026-03-01","due_date":"2026-03-31","reference":"INV-9","notes":"","invoice_lines":[{"description":"Service","ledger_account_id":"LEDGER1","unit_price":50.0,"quantity":1}]}}

HTTP/1.1 201 Created
{"id":"1"}
```
