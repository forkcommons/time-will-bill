# Made-up requests and replies in the documented shape

```
POST /api/v1/zapier/hooks
Authorization: Bearer tt_example
Content-Type: application/json

{"event":"new_bill","url":"https://hooks.zapier.example.test/hook/ABC"}

HTTP/1.1 201 Created
{"id":1,"event":"new_bill","url":"https://hooks.zapier.example.test/hook/ABC","created_at":"2026-03-04T10:00:00Z"}

GET /api/v1/zapier/triggers/new_bill/sample
Authorization: Bearer tt_example

HTTP/1.1 200 OK
[{"id":2,"invoice_number":"INV-1002","client_id":1,"client_name":"Example Client","status":"sent","issue_date":"2026-03-01","due_date":"2026-03-31","currency_code":"EUR","subtotal":100,"tax_amount":21,"total_amount":121,"amount_paid":0,"notes":"","payment_date":null,"payment_reference":null,"created_at":"2026-03-01T09:00:00Z","updated_at":"2026-03-01T09:00:00Z"}]

GET /api/v1/zapier/choices/clients
Authorization: Bearer tt_example

HTTP/1.1 200 OK
{"results":[{"id":"1","label":"Example Client"}],"paging_token":null}

POST /api/v1/zapier/actions/time-entries
Authorization: Bearer tt_example
Content-Type: application/json

{"project_id":1,"date":"2026-03-03","hours":2,"notes":"Example work","billable":true}

HTTP/1.1 201 Created
{"id":1,"time_entry":{"id":1,"work_date":"2026-03-03","duration_seconds":7200}}

DELETE /api/v1/zapier/hooks/1
Authorization: Bearer tt_example

HTTP/1.1 200 OK
{"id":1,"event":"new_bill","url":"https://hooks.zapier.example.test/hook/ABC","created_at":"2026-03-04T10:00:00Z","deleted":true}
```
