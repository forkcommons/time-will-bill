# Made-up Harvest API v2 requests and replies

All names, ids and numbers here are made up. Shapes follow the public Harvest API v2 docs read on 2026-12-26.

## Personal access token headers
```http
GET /v2/users/me HTTP/1.1
Host: api.harvestapp.com
Authorization: Bearer made-up-personal-token
Harvest-Account-Id: 1234567
User-Agent: time-will-bill-move-in
```
```json
{
  "id": 11,
  "first_name": "Alex",
  "last_name": "Example",
  "email": "alex@example.test",
  "is_active": true,
  "access_roles": ["administrator", "manager"]
}
```

## Company
```http
GET /v2/company?per_page=2000 HTTP/1.1
Host: api.harvestapp.com
Authorization: Bearer made-up-personal-token
Harvest-Account-Id: 1234567
User-Agent: time-will-bill-move-in
```
```json
{
  "base_uri": "https://example-studio.harvestapp.com",
  "full_domain": "example-studio.harvestapp.com",
  "name": "Example Studio",
  "is_active": true,
  "expense_feature": true,
  "invoice_feature": true,
  "approval_feature": true
}
```

## Paged list: clients
```http
GET /v2/clients?per_page=2000 HTTP/1.1
```
```json
{
  "clients": [
    {"id": 301, "name": "Harbour Client", "address": "1 Example Way\nExampletown", "currency": "EUR", "is_active": true}
  ],
  "page": 1,
  "total_pages": 2,
  "total_entries": 2,
  "next_page": 2,
  "previous_page": null,
  "links": {
    "first": "https://api.harvestapp.com/v2/clients?page=1&per_page=2000",
    "next": "https://api.harvestapp.com/v2/clients?page=2&per_page=2000&ref=next",
    "previous": null,
    "last": "https://api.harvestapp.com/v2/clients?page=2&per_page=2000&ref=last"
  }
}
```
Second page:
```json
{
  "clients": [
    {"id": 302, "name": "Second Client", "address": null, "currency": "USD", "is_active": false}
  ],
  "page": 2,
  "total_pages": 2,
  "total_entries": 2,
  "next_page": null,
  "previous_page": 1,
  "links": {"first": null, "next": null, "previous": "https://api.harvestapp.com/v2/clients?page=1&per_page=2000", "last": null}
}
```

## Child lists
`GET /v2/users/11/billable_rates?per_page=2000`:
```json
{
  "billable_rates": [
    {"id": 501, "amount": 100.0, "start_date": "2024-01-01", "end_date": null}
  ],
  "links": {"next": null}
}
```
`GET /v2/users/11/cost_rates?per_page=2000`:
```json
{
  "cost_rates": [
    {"id": 601, "amount": 40.0, "start_date": "2024-01-01", "end_date": null}
  ],
  "links": {"next": null}
}
```
`GET /v2/invoices/9001/payments?per_page=2000`:
```json
{
  "invoice_payments": [
    {"id": 7001, "amount": 120.5, "paid_date": "2025-03-02", "transaction_id": "made-up-txn", "payment_gateway": {"id": 1, "name": "Example Gateway"}, "notes": "Made-up payment"}
  ],
  "links": {"next": null}
}
```

## Time entry
```http
GET /v2/time_entries?per_page=2000 HTTP/1.1
```
```json
{
  "time_entries": [
    {
      "id": 8001,
      "spent_date": "2025-03-03",
      "user": {"id": 11, "name": "Alex Example"},
      "client": {"id": 301, "name": "Harbour Client"},
      "project": {"id": 401, "name": "Example Project"},
      "task": {"id": 701, "name": "Design"},
      "hours": 1.5,
      "rounded_hours": 1.5,
      "notes": "Made-up work",
      "is_locked": false,
      "approval_status": "approved",
      "is_billed": false,
      "started_time": "9:00am",
      "ended_time": "10:30am",
      "is_running": false,
      "billable": true,
      "billable_rate": 110.0,
      "cost_rate": 40.0,
      "invoice": null
    }
  ],
  "links": {"next": null}
}
```

## Expense with a receipt
```json
{
  "expenses": [
    {
      "id": 8101,
      "client": {"id": 301, "name": "Harbour Client"},
      "project": {"id": 401, "name": "Example Project"},
      "expense_category": {"id": 1001, "name": "Travel"},
      "user": {"id": 11, "name": "Alex Example"},
      "receipt": {"url": "https://files.example.test/receipts/r1.png", "file_name": "r1.png"},
      "invoice": null,
      "notes": "Made-up rail fare",
      "units": 1,
      "total_cost": 42.5,
      "billable": true,
      "approval_status": "approved",
      "is_billed": false,
      "spent_date": "2025-03-04"
    }
  ],
  "links": {"next": null}
}
```

## Invoice and PDF address
```json
{
  "invoices": [
    {
      "id": 9001,
      "client": {"id": 301, "name": "Harbour Client"},
      "line_items": [
        {"id": 90011, "kind": "Service", "description": "Made-up work", "quantity": 1, "unit_price": 100.0, "amount": 100.0, "taxed": true, "taxed2": false, "project": {"id": 401, "name": "Example Project"}}
      ],
      "creator": {"id": 11, "name": "Alex Example"},
      "client_key": "made-up-public-key",
      "number": "INV-1001",
      "purchase_order": "PO-1",
      "amount": 105.0,
      "due_amount": 105.0,
      "tax": 5.0,
      "tax_amount": 5.0,
      "tax2": null,
      "tax2_amount": 0.0,
      "discount": null,
      "discount_amount": 0.0,
      "subject": "Example work",
      "notes": "Made-up note",
      "currency": "EUR",
      "state": "open",
      "period_start": "2025-03-01",
      "period_end": "2025-03-31",
      "issue_date": "2025-04-01",
      "due_date": "2025-05-01",
      "sent_at": "2025-04-01T12:00:00Z",
      "paid_at": null,
      "paid_date": null,
      "closed_at": null,
      "retainer": null,
      "estimate": null
    }
  ],
  "links": {"next": null}
}
```
PDF download: `GET https://example-studio.harvestapp.com/client/invoices/made-up-public-key.pdf` (no token header). The answer is bytes that start with `%PDF-`.

## Documented error replies
- 401 (wrong or expired token, or wrong account number):
  ```json
  {"error": "Unauthorized"}
  ```
- 403 (the object exists but the token may not read it):
  ```json
  {"error": "Forbidden"}
  ```
- 404:
  ```json
  {"error": "Not Found"}
  ```
- 422 (bad parameter, for example `per_page=5000`):
  ```json
  {"error": "Invalid per_page parameter"}
  ```
- 429 with `Retry-After: 15`:
  ```json
  {"error": "Too Many Requests"}
  ```
- 500:
  ```json
  {"error": "Internal Server Error"}
  ```
