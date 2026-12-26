# Stripe examples (made up, in the documented shape)

## Create a PaymentIntent

Request:

```
POST /v1/payment_intents
Authorization: Basic c2tfdGVzdF9leGFtcGxlOg==
Stripe-Version: 2026-12-16.endive
Content-Type: application/x-www-form-urlencoded

amount=1999&currency=eur&metadata[invoice_id]=7&description=Invoice+7
```

Reply (200):

```json
{
  "id": "pi_example_1",
  "object": "payment_intent",
  "amount": 1999,
  "currency": "eur",
  "client_secret": "pi_example_1_secret_example",
  "status": "requires_payment_method",
  "metadata": {"invoice_id": "7"}
}
```

## Retrieve a PaymentIntent

Request:

```
GET /v1/payment_intents/pi_example_1
Authorization: Basic c2tfdGVzdF9leGFtcGxlOg==
Stripe-Version: 2026-12-16.endive
```

Reply (200):

```json
{
  "id": "pi_example_1",
  "object": "payment_intent",
  "amount": 1999,
  "currency": "eur",
  "status": "succeeded"
}
```

## Refund

Request:

```
POST /v1/refunds
Authorization: Basic c2tfdGVzdF9leGFtcGxlOg==
Stripe-Version: 2026-12-16.endive
Content-Type: application/x-www-form-urlencoded

payment_intent=pi_example_1&amount=1999&reason=requested_by_customer&metadata[reason]=Returned
```

Reply (200):

```json
{
  "id": "re_example_1",
  "object": "refund",
  "amount": 1999,
  "currency": "eur",
  "status": "succeeded",
  "payment_intent": "pi_example_1"
}
```

## Error replies

Invalid request (400):

```json
{"error": {"type": "invalid_request_error", "code": "parameter_missing", "message": "Missing required param: amount."}}
```

Card declined (402):

```json
{"error": {"type": "card_error", "code": "card_declined", "message": "Your card was declined."}}
```

Rate limited (429, with Retry-After: 7):

```json
{"error": {"type": "rate_limit_error", "message": "Too many requests"}}
```

Server error (500):

```json
{"error": {"type": "api_error", "message": "An unexpected error occurred."}}
```
