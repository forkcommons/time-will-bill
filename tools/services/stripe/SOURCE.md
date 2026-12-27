# Stripe API (payments and refunds)

- Read: 2026-12-26; Checkout Session expire, retrieve and object read 2026-12-27.
- Docs:
  - `https://docs.stripe.com/api/payment_intents/create`
  - `https://docs.stripe.com/api/refunds/create`
  - `https://docs.stripe.com/api/errors`
  - `https://docs.stripe.com/api/checkout/sessions/create`
  - `https://docs.stripe.com/api/checkout/sessions/expire`
  - `https://docs.stripe.com/api/checkout/sessions/retrieve`
  - `https://docs.stripe.com/api/checkout/sessions/object`
  - `https://docs.stripe.com/webhooks/signatures` (also the "Receive Stripe events" page)
- Base address: `https://api.stripe.com`.
- API version sent in `Stripe-Version`: `2026-12-16.endive` (the version shown in the doc curl
  examples on the day read).
- Auth: HTTP Basic with the secret key as the user name and an empty password (the doc examples use
  `curl -u "sk_test_...:"`). We send `Authorization: Basic base64("<secret key>:")`.
- Body: `application/x-www-form-urlencoded` (`curl -d amount=2000 -d currency=usd`). Nested fields
  use brackets, for example `metadata[invoice_id]=7`.

## What we use

- `POST /v1/payment_intents` with `amount` (integer, the currency's smallest unit), `currency`
  (lower-case code), `metadata[invoice_id]`, optional `description` and extra `metadata[...]`.
  Reply: a PaymentIntent object; we read `id` and `client_secret` (and keep the object).
- `GET /v1/payment_intents/{id}` to read a PaymentIntent back.
- `POST /v1/refunds` with `payment_intent`, `amount` (smallest unit), optional `reason`
  (`duplicate`, `fraudulent` or `requested_by_customer`) and `metadata[reason]`. Reply: a refund
  object with `id`, `object: "refund"`, `amount`, `status`.
- Smallest unit by currency (from the Stripe currencies page linked by the doc): two decimals by
  default, none for BIF, CLP, DJF, GNF, JPY, KMF, KRW, MGA, PYG, RWF, VND, VUV, XAF, XOF, XPF, three
  for BHD, JOD, KWD, OMR, TND.
- `POST /v1/checkout/sessions` (form-encoded): `mode=payment`, `line_items[0][price_data][currency]`
  (lower-case), `line_items[0][price_data][product_data][name]`,
  `line_items[0][price_data][unit_amount]` (smallest unit), `line_items[0][quantity]=1`,
  `success_url`, `cancel_url`, `metadata[invoice_id]`, `allowed_payment_method_types[0]=card`, and
  `payment_intent_data[metadata][invoice_id]` so the PaymentIntent carries the same invoice id.
  Reply: a Checkout Session object with `id` and `url`.
- `POST /v1/checkout/sessions/{id}/expire`: no body, same auth and `Stripe-Version`.
  A Checkout Session can be expired only when its `status` is `open`; after it expires a customer
  cannot complete it (`status` `expired`, `url` null). The docs say it returns an error when the
  session has already expired or is not in an expireable state (400 with the error shape; we treat
  400/404/409 as "no longer payable" and go on). We call it before opening a new checkout for a
  bill so an old open session cannot still be paid.
- `GET /v1/checkout/sessions/{id}` (retrieve): same auth; reply is the Checkout Session object with
  `status` (`open`, `complete`, `expired`) and `payment_status` (`paid`, `unpaid`,
  `no_payment_required`). We do not call it in the program yet; the stand-in serves it.
- Webhook signature (`Stripe-Signature` header): comma-separated entries. Use only `t` and every
  `v1` entry; ignore `v0` and the debug entries `secret`, `destination`, `payload`. The signed
  payload is the `t` text, a `.`, then the exact raw request body. Key: the `whsec_` secret.
  HMAC-SHA256, hex, constant-time compare against at least one `v1`. Reject when the timestamp is
  more than 5 minutes (300 seconds) from now. Missing or wrong signature: 400. The body must not
  be changed before checking.
- Events (snapshot): `{"id": "evt_...", "type": "...", "data": {"object": {...}}}`. We handle
  `checkout.session.completed` (object has `payment_intent`, `amount_total`, `currency`,
  `metadata.invoice_id`) and `payment_intent.succeeded` (object has `id`, `amount_received`,
  `currency`, `metadata.invoice_id`). The event `id` is kept so a repeated delivery counts once.
  Stripe does not guarantee event order and retries failed deliveries for up to 3 days; the
  endpoint must return 2xx quickly.

## Limits and error replies

- Errors are JSON: `{"error": {"type": "...", "code": "...", "message": "...", ...}}`. Types seen in
  the errors doc: `api_error`, `card_error`, `idempotency_error`, `invalid_request_error`.
- Status codes named in the errors doc: 400 bad/invalid request, 401 auth, 402 card declined,
  403 forbidden, 404 not found, 409 conflict, 424 external dependency failed, 429 too many requests
  (the doc recommends exponential backoff), 500/502/503/504 server errors.
- We do not retry. A 429 becomes a `rate_limited` error with `Retry-After` when the reply has it.
  Other errors become `stripe_error` with the message and `error_code`.
- We do not create card charges, customers, subscriptions or payouts.

## Doubts

- The errors page describes the error object types and status codes but leaves the exact JSON
  field list to the API reference; we read `error.message` and `error.code` and ignore the rest.
- The refund `reason` list only allows three values; for any other text the old program sends
  `requested_by_customer` and keeps the text in `metadata[reason]`. We do the same.
- The document did not show a `Retry-After` example; we accept the standard header when present.
- The expire page says only that it returns an error when the session has already expired or is
  not expireable; it does not list the error code or status. We use 400/404/409 as "not payable now"
  and any other non-2xx as a gateway error.
- The Checkout Session doc lists both `allowed_payment_method_types` (filter) and
  `payment_method_types` (static list). The old program used `allowed_payment_method_types`; we keep
  it. The doc does not state in the read part whether session `metadata` is copied to the
  PaymentIntent, so we also send `payment_intent_data[metadata][invoice_id]`.
- For `checkout.session.completed` the old program took the transaction id from `payment_intent`.
  Some payment methods can complete a session without a PaymentIntent; such an event has no
  transaction id and is ignored, as in the old program.
