# PayPal REST API (Orders v2, Payments v2, Webhooks v1)

- Read: 2026-12-26.
- Docs:
  - Authentication: `https://developer.paypal.com/api/rest/authentication/`
  - Create order: `https://developer.paypal.com/api/orders/v2/orders-create`
  - Capture order: `https://developer.paypal.com/api/orders/v2/orders-capture`
  - Orders v2 OpenAPI: `https://raw.githubusercontent.com/paypal/paypal-rest-api-specifications/main/openapi/checkout_orders_v2.json`
  - Payments v2 OpenAPI: `https://raw.githubusercontent.com/paypal/paypal-rest-api-specifications/main/openapi/payments_payment_v2.json`
  - Payments v2 reference: `https://developer.paypal.com/docs/api/payments/v2/`
  - Webhooks v1 OpenAPI: `https://raw.githubusercontent.com/paypal/paypal-rest-api-specifications/main/openapi/notifications_webhooks_v1.json`
  - Webhooks overview: `https://developer.paypal.com/api/rest/webhooks/`
- Base address: sandbox `https://api-m.sandbox.paypal.com`, live `https://api-m.paypal.com`.
- API versions: Orders v2, Payments v2, Webhooks v1. The docs show no dated version header.
- Auth: OAuth 2.0 client credentials. `POST /v1/oauth2/token` with
  `Authorization: Basic base64(client_id:client_secret)` and
  `Content-Type: application/x-www-form-urlencoded`, body `grant_type=client_credentials`.
  Reply fields: `access_token`, `token_type`, `expires_in`. Send the token as
  `Authorization: Bearer <access_token>`.

## What we use

- `POST /v2/checkout/orders` (201): body `intent: "CAPTURE"`, `purchase_units[]` with
  `reference_id`, `description`, `custom_id`, `amount.currency_code`, `amount.value` (string);
  `payment_source.paypal.experience_context` with `return_url`, `cancel_url`, `brand_name`,
  `user_action: "PAY_NOW"`. Reply: `id`, `status`, `links[]`; the checkout link has `rel`
  `approve` (order made without `payment_source`) or `payer-action` (order made with
  `payment_source`). We accept either.
- `GET /v2/checkout/orders/{id}` (200): the order before the capture; we read the bill number from
  `purchase_units[0].custom_id` or `reference_id` and stop before the capture when it is another
  bill. Source: `openapi/checkout_orders_v2.json` 2.32 in github.com/paypal/paypal-rest-api-specifications
  (read 2026-12-26). In its examples the capture reply has `custom_id` inside
  `payments.captures[]` and `reference_id` in the purchase unit.
- `POST /v2/checkout/orders/{id}/capture`: `Authorization: Bearer`, `Content-Type:
  application/json`, optional body (we send `{}`), header `Prefer: return=representation`, so
  the reply includes `purchase_units[].payments.captures[]` with `id`, `status`, `amount`.
  The Payments v2 OpenAPI lists the capture statuses `COMPLETED`, `PENDING`, `DECLINED` and
  `FAILED` (and `PARTIALLY_REFUNDED`, `REFUNDED`, `VOIDED` after capture). Only `COMPLETED`
  means the money is taken: `PENDING` is booked later by the `PAYMENT.CAPTURE.COMPLETED`
  webhook, and `PENDING`, `DECLINED` and `FAILED` are never booked on the return.
- Definite amounts: `amount.value` is a string with two decimal places for currencies that
  have cents (EUR `"19.99"`); a zero-decimal currency such as JPY is sent as a whole number
  (`"1000"`). PayPal's supported currencies have no three-decimal currency, so a three-decimal
  currency (TND) cannot be charged exactly and is refused before an order or refund call.
  (Orders v2 `amount` schema and currency list, read 2026-12-27.)
- Capture when the order was already captured: `POST /v2/checkout/orders/{id}/capture` answers
  422 with `details[].issue` `"ORDER_ALREADY_CAPTURED"`. We then re-read
  `GET /v2/checkout/orders/{id}` with `Prefer: return=representation` and book the COMPLETED
  capture from `purchase_units[0].payments.captures[]` (also after a cut-off capture reply).
  Capture replies may carry statuses `COMPLETED`, `PENDING`, `DECLINED`, `FAILED`; only
  `COMPLETED` is booked. (Orders v2 errors and order object, read 2026-12-27.)
- Our PayPal gateway configuration requires `webhook_id`: without it PayPal's
  `PAYMENT.CAPTURE.COMPLETED` webhook cannot be verified and money would be lost.
- `POST /v1/notifications/verify-webhook-signature` (200): `Authorization: Bearer`,
  `Content-Type: application/json`. All seven body fields are required: `auth_algo`,
  `cert_url`, `transmission_id`, `transmission_sig`, `transmission_time`, `webhook_id`,
  `webhook_event`. The first five come from headers `PAYPAL-AUTH-ALGO`, `PAYPAL-CERT-URL`,
  `PAYPAL-TRANSMISSION-ID`, `PAYPAL-TRANSMISSION-SIG`, `PAYPAL-TRANSMISSION-TIME`.
  Reply: `verification_status`: `SUCCESS` or `FAILURE`.
- Events we handle: `CHECKOUT.ORDER.APPROVED` (`resource.purchase_units[0].custom_id` is the
  invoice id) and `PAYMENT.CAPTURE.COMPLETED` (`resource.id`, `resource.custom_id`,
  `resource.amount.currency_code`, `resource.amount.value`). The event has `id` and
  `event_type`; we use `id` to count each event once.
- `POST /v2/payments/captures/{capture_id}/refund`: body `amount.currency_code`,
  `amount.value`, optional `note_to_payer` (1 to 255 characters). Reply: refund object with
  `id`, `status`, `amount`.

## Limits and error replies

- Error shape in the OpenAPI specs: `{"name", "message", "debug_id", "details": [{"field",
  "value", "location", "issue", "description"}], "links": [...]}`. Status codes seen: 400,
  401, 403, 404, 422, 500.
- Capture and create order default to `Prefer: return=minimal`; we ask for `return=representation`
  on capture to read the capture id and amount.
- Webhooks: PayPal needs a 2xx reply; otherwise it retries up to 25 times over 3 days.
- Verify call needs the scopes `https://uri.paypal.com/services/applications/webhooks` and
  `https://uri.paypal.com/services/applications/verify-webhook-signature`.
- We do not create subscriptions, payouts or vault tokens.

## Doubts

- The documented Orders v2 set has no call to cancel or void a created order that the payer has
  not approved (void is a Payments v2 authorization action). So a new checkout simply makes a new
  order; only the current open order is captured when a return comes back, and an old order is not
  captured.
- `application_context` is marked deprecated in the current create-order docs; the docs point
  to `payment_source.paypal.experience_context`. The old program sent `application_context`.
  We send `payment_source` as the docs say and look for both link names.
- The OpenAPI file was too large to read whole through the fetch tool; the capture fields
  `purchase_units[].payments.captures[]` come from the documented response examples and the
  old program, not from a quoted schema block.
- The docs do not give a time tolerance for `verify-webhook-signature`; we rely on PayPal's
  answer and do not reject by timestamp ourselves.
- The refund schema lists both `note_to_payer` and `note` in different parts of the docs. We
  send `note_to_payer` as the old program did.
- The OpenAPI capture request body is optional. We send `{}`.
