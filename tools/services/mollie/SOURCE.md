# Mollie API (Payments)

- Read: 2026-12-26; cancel payment read 2026-12-27.
- Docs:
  - Create payment: `https://docs.mollie.com/reference/create-payment`
  - Get payment: `https://docs.mollie.com/reference/get-payment`
  - Cancel payment: `https://docs.mollie.com/reference/cancel-payment`
  - Create refund: `https://docs.mollie.com/reference/create-refund`
  - Webhooks: `https://docs.mollie.com/guides/webhooks`
- Base address: `https://api.mollie.com/v2`.
- API version: v2. The docs show no dated version header.
- Auth: API key in `Authorization: Bearer <api key>` (keys start with `live_` or `test_`).
  JSON requests use `Content-Type: application/json`.

## What we use

- `POST /v2/payments` (201): body `amount: {currency, value}` (required, value is a string),
  `description` (required, max 255), `redirectUrl`, `cancelUrl`, `metadata` (object up to
  about 1 kB; we send `{"invoice_id": "<id>"}`). Reply: payment object with `id` (pattern
  `^tr_.+$`), `status`, `amount`, `_links.checkout.href` (the page to send the payer to).
  We accept 200 or 201, as the old program did.
- Definite amounts: `amount.value` is a string with two decimal places for currencies that
  have cents (EUR `"19.99"`) and no decimal part for a zero-decimal currency such as JPY
  (`"1000"`). A three-decimal currency (TND) cannot be charged exactly and is refused before
  creating a payment or a refund. (Payments amount field and currency list, read 2026-12-27.)
- `GET /v2/payments/{paymentId}` (200): payment object with `id`, `status` (`open`, `pending`,
  `authorized`, `paid`, `canceled`, `expired`, `failed`), `amount.currency`, `amount.value`,
  `metadata`. Documented error status codes on this endpoint: 400, 401, 404, 429.
- Webhook: Mollie sends `POST` with `Content-Type: application/x-www-form-urlencoded` and one
  field `id`. The body does not carry the status; the receiver must call `GET
  /v2/payments/{id}` and read the status there. Reply 200 when done. Mollie retries up to 10
  times over about 26 hours when the reply is not 200 or takes more than 15 seconds.
- `DELETE /v2/payments/{paymentId}` (200): no required body (optional `{"testmode": false}`
  for organization-level credentials; we send no body). Auth is the API key as Bearer. A payment
  can be canceled only when its Payment object says `isCancelable` is true (depends on method and
  timing). Reply is the canceled Payment object with `status` `canceled`. We call it before
  opening a new checkout for a bill so an older open payment cannot still be paid.
- `POST /v2/payments/{paymentId}/refunds` (201): body `amount.currency`, `amount.value`,
  optional `description` (max 255). Reply: refund object with `id` (pattern `^re_.+$`),
  `status`, `amount`.

## Limits and error replies

- The fetched pages did not show the error body schema. We read the status code and the first
  200 characters of the body in the message, as the old program did.
- `webhookUrl` in create payment is optional; the old program did not send it (the webhook is
  set in the Mollie dashboard). We keep that.
- We do not use customers, mandates, subscriptions, captures, settlements or payouts.

## Doubts

- The reference pages are large and the fetch tool read only their first part; the field list
  above comes from the parts read plus the old program. The refund page explicitly states
  `amount` is required and the response is 201 with `id`, `status`, `amount`.
- Error body shape was not read, so we do not parse it.
