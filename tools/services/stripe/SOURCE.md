# Stripe API (payments and refunds)

- Read: 2026-12-26.
- Docs:
  - `https://docs.stripe.com/api/payment_intents/create`
  - `https://docs.stripe.com/api/refunds/create`
  - `https://docs.stripe.com/api/errors`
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
