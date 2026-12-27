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

## Create a Checkout Session

Request:

```
POST /v1/checkout/sessions
Authorization: Basic c2tfdGVzdF9leGFtcGxlOg==
Stripe-Version: 2026-12-16.endive
Content-Type: application/x-www-form-urlencoded

mode=payment&allowed_payment_method_types[0]=card&success_url=https%3A%2F%2Foffice.example.test%2Fpayment-gateways%2Fpayment-success%2F7&cancel_url=https%3A%2F%2Foffice.example.test%2Finvoices%2F7&line_items[0][price_data][currency]=eur&line_items[0][price_data][product_data][name]=Invoice+INV-000007&line_items[0][price_data][unit_amount]=1999&line_items[0][quantity]=1&metadata[invoice_id]=7&payment_intent_data[metadata][invoice_id]=7
```

Reply (200):

```json
{
  "id": "cs_test_example_1",
  "object": "checkout.session",
  "amount_subtotal": 1999,
  "amount_total": 1999,
  "currency": "eur",
  "metadata": {"invoice_id": "7"},
  "mode": "payment",
  "payment_intent": null,
  "payment_status": "unpaid",
  "status": "open",
  "success_url": "https://office.example.test/payment-gateways/payment-success/7",
  "url": "https://checkout.stripe.com/c/pay/cs_test_example_1"
}
```

## Webhook event (checkout.session.completed)

Headers:

```
Stripe-Signature: t=1774519200,v1=<hex hmac-sha256 of "1774519200.{raw body}">
```

Body:

```json
{
  "id": "evt_example_1",
  "object": "event",
  "type": "checkout.session.completed",
  "data": {
    "object": {
      "id": "cs_test_example_1",
      "object": "checkout.session",
      "amount_total": 1999,
      "currency": "eur",
      "payment_intent": "pi_example_1",
      "metadata": {"invoice_id": "7"},
      "payment_status": "paid"
    }
  }
}
```

Reply (200): `{"status": "success"}`

Duplicate of the same event id: reply (200) `{"status": "success"}` without counting it again.

Wrong signature or bad payload (400): `{"error": "Invalid Stripe webhook signature"}`

## Expire a Checkout Session

Request:

```
POST /v1/checkout/sessions/cs_test_example_1/expire
Authorization: Basic c2tfdGVzdF9leGFtcGxlOg==
Stripe-Version: 2026-12-16.endive
```

Reply (200):

```json
{
  "id": "cs_test_example_1",
  "object": "checkout.session",
  "amount_total": 1999,
  "currency": "eur",
  "expires_at": 1774520400,
  "metadata": {"invoice_id": "7"},
  "mode": "payment",
  "payment_status": "unpaid",
  "status": "expired",
  "url": null
}
```

Already expired or not open (400):

```json
{"error": {"type": "invalid_request_error", "code": "checkout_session_not_expirable", "message": "You can only expire a Checkout Session that is open."}}
```

## Retrieve a Checkout Session

Request:

```
GET /v1/checkout/sessions/cs_test_example_1
Authorization: Basic c2tfdGVzdF9leGFtcGxlOg==
Stripe-Version: 2026-12-16.endive
```

Reply (200):

```json
{
  "id": "cs_test_example_1",
  "object": "checkout.session",
  "amount_total": 1999,
  "currency": "eur",
  "expires_at": 1774520400,
  "metadata": {"invoice_id": "7"},
  "mode": "payment",
  "payment_status": "unpaid",
  "status": "open",
  "url": "https://checkout.stripe.com/c/pay/cs_test_example_1"
}
```
