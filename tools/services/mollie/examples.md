# Mollie examples (made up, in the documented shape)

## Create payment

Request:

```
POST /v2/payments
Authorization: Bearer test_example_key
Content-Type: application/json

{
  "amount": {"currency": "EUR", "value": "19.99"},
  "description": "Invoice INV-000007",
  "redirectUrl": "https://office.example.test/payment-gateways/payment-success/7",
  "cancelUrl": "https://office.example.test/invoices/7",
  "metadata": {"invoice_id": "7"}
}
```

Reply (201):

```json
{
  "id": "tr_5B8cwPMGnU",
  "resource": "payment",
  "mode": "test",
  "status": "open",
  "amount": {"currency": "EUR", "value": "19.99"},
  "description": "Invoice INV-000007",
  "metadata": {"invoice_id": "7"},
  "_links": {
    "checkout": {"href": "https://www.mollie.com/checkout/example", "type": "text/html"},
    "self": {"href": "https://api.mollie.com/v2/payments/tr_5B8cwPMGnU", "type": "application/hal+json"}
  }
}
```

## Get payment

Request:

```
GET /v2/payments/tr_5B8cwPMGnU
Authorization: Bearer test_example_key
```

Reply (200):

```json
{
  "id": "tr_5B8cwPMGnU",
  "resource": "payment",
  "mode": "test",
  "status": "paid",
  "amount": {"currency": "EUR", "value": "19.99"},
  "metadata": {"invoice_id": "7"},
  "_links": {"self": {"href": "https://api.mollie.com/v2/payments/tr_5B8cwPMGnU", "type": "application/hal+json"}}
}
```

## Webhook

Request:

```
POST /payment-gateways/mollie/webhook
Content-Type: application/x-www-form-urlencoded

id=tr_5B8cwPMGnU
```

Reply: 200 (empty or JSON; the old program replies `{"status": "success"}`).

## Refund

Request:

```
POST /v2/payments/tr_5B8cwPMGnU/refunds
Authorization: Bearer test_example_key
Content-Type: application/json

{"amount": {"value": "19.99", "currency": "EUR"}, "description": "Returned"}
```

Reply (201):

```json
{
  "id": "re_5B8cwPMGnU",
  "resource": "refund",
  "mode": "test",
  "status": "queued",
  "amount": {"currency": "EUR", "value": "19.99"},
  "description": "Returned",
  "paymentId": "tr_5B8cwPMGnU"
}
```

## Error replies

The fetched docs did not show the error body schema. Status codes named on the get-payment
page: 400, 401, 404, 429. The old program showed the status code and body text only.

## Cancel payment

Request:

```
DELETE /v2/payments/tr_5B8cwPMGnU
Authorization: Bearer test_example_key
```

Reply (200):

```json
{
  "id": "tr_5B8cwPMGnU",
  "resource": "payment",
  "mode": "test",
  "status": "canceled",
  "amount": {"currency": "EUR", "value": "19.99"},
  "metadata": {"invoice_id": "7"}
}
```

Not cancelable any more (422, made up in the error shape):

```json
{"status": 422, "title": "Unprocessable Entity", "detail": "The payment cannot be canceled."}
```
