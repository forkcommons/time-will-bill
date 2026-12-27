# PayPal examples (made up, in the documented shape)

## Access token

Request:

```
POST /v1/oauth2/token
Authorization: Basic Y2xpZW50X2V4YW1wbGU6c2VjcmV0X2V4YW1wbGU=
Content-Type: application/x-www-form-urlencoded

grant_type=client_credentials
```

Reply (200):

```json
{"access_token": "A21_example_token", "token_type": "Bearer", "expires_in": 32400, "scope": "https://uri.paypal.com/services/payments/payment"}
```

## Create order

Request:

```
POST /v2/checkout/orders
Authorization: Bearer A21_example_token
Content-Type: application/json

{
  "intent": "CAPTURE",
  "purchase_units": [
    {
      "reference_id": "7",
      "description": "Invoice INV-000007",
      "custom_id": "7",
      "amount": {"currency_code": "EUR", "value": "19.99"}
    }
  ],
  "payment_source": {
    "paypal": {
      "experience_context": {
        "return_url": "https://office.example.test/payment-gateways/payment-success/7",
        "cancel_url": "https://office.example.test/invoices/7",
        "brand_name": "Time Will Bill",
        "user_action": "PAY_NOW"
      }
    }
  }
}
```

Reply (201):

```json
{
  "id": "5O190127TN364715T",
  "status": "PAYER_ACTION_REQUIRED",
  "links": [
    {"href": "https://api-m.sandbox.paypal.com/v2/checkout/orders/5O190127TN364715T", "rel": "self", "method": "GET"},
    {"href": "https://www.sandbox.paypal.com/checkoutnow?token=5O190127TN364715T", "rel": "payer-action", "method": "GET"}
  ]
}
```

## Capture order

Request:

```
POST /v2/checkout/orders/5O190127TN364715T/capture
Authorization: Bearer A21_example_token
Content-Type: application/json
Prefer: return=representation

{}
```

Reply (201):

```json
{
  "id": "5O190127TN364715T",
  "status": "COMPLETED",
  "purchase_units": [
    {
      "reference_id": "7",
      "custom_id": "7",
      "payments": {
        "captures": [
          {
            "id": "3C679366HH908993F",
            "status": "COMPLETED",
            "amount": {"currency_code": "EUR", "value": "19.99"}
          }
        ]
      }
    }
  ]
}
```

## Verify webhook signature

Request:

```
POST /v1/notifications/verify-webhook-signature
Authorization: Bearer A21_example_token
Content-Type: application/json

{
  "auth_algo": "SHA256withRSA",
  "cert_url": "https://api.sandbox.paypal.com/v1/notifications/certs/CERT_example",
  "transmission_id": "transmission-example-1",
  "transmission_sig": "made-up-signature",
  "transmission_time": "2026-12-26T10:00:00Z",
  "webhook_id": "WH_example_1",
  "webhook_event": {
    "id": "WH-EVENT-example-1",
    "event_type": "PAYMENT.CAPTURE.COMPLETED",
    "resource": {
      "id": "3C679366HH908993F",
      "custom_id": "7",
      "amount": {"currency_code": "EUR", "value": "19.99"}
    }
  }
}
```

Reply (200):

```json
{"verification_status": "SUCCESS"}
```

Bad signature reply (200):

```json
{"verification_status": "FAILURE"}
```

## Refund capture

Request:

```
POST /v2/payments/captures/3C679366HH908993F/refund
Authorization: Bearer A21_example_token
Content-Type: application/json

{"amount": {"value": "19.99", "currency_code": "EUR"}, "note_to_payer": "Returned"}
```

Reply (201):

```json
{"id": "1JU08902781691411", "status": "COMPLETED", "amount": {"currency_code": "EUR", "value": "19.99"}}
```

## Error replies

Bad request (400):

```json
{
  "name": "INVALID_REQUEST",
  "message": "Request is not well-formed, syntactically incorrect, or violates schema.",
  "debug_id": "debug-example-1",
  "details": [{"field": "/intent", "value": "BUY", "location": "body", "issue": "INVALID_PARAMETER_VALUE", "description": "The value of a field is invalid."}],
  "links": [{"href": "https://developer.paypal.com/docs/api/orders/v2/", "rel": "information_link", "method": "GET"}]
}
```

Unprocessable (422):

```json
{"name": "UNPROCESSABLE_ENTITY", "message": "The requested action could not be performed.", "debug_id": "debug-example-2", "details": []}
```

## Capture reply with a status that is not completed

Reply (201), pending (booked later by the signed webhook when it becomes COMPLETED):

```json
{
  "id": "5O190127TN364715T",
  "status": "COMPLETED",
  "purchase_units": [
    {
      "reference_id": "7",
      "custom_id": "7",
      "payments": {
        "captures": [
          {
            "id": "3C679366HH908993F",
            "status": "PENDING",
            "custom_id": "7",
            "amount": {"currency_code": "EUR", "value": "19.99"}
          }
        ]
      }
    }
  ]
}
```

The same shape with `"status": "DECLINED"` or `"status": "FAILED"` is a capture that is not
booked.
