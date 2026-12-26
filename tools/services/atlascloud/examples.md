# Atlas Cloud example (made up)

Request:

```http
POST https://api.atlascloud.ai/v1/chat/completions
Authorization: Bearer atlas-example-key
Content-Type: application/json

{
  "model": "deepseek-ai/deepseek-v4.1-flash",
  "messages": [
    {"role": "system", "content": "Reply with a short confirmation only."},
    {"role": "user", "content": "Say Time Will Bill AI helper is connected."}
  ],
  "temperature": 0.2,
  "max_tokens": 40
}
```

Reply:

```json
{
  "id": "chatcmpl-atlas-example",
  "object": "chat.completion",
  "model": "deepseek-ai/deepseek-v4.1-flash",
  "choices": [
    {"index": 0, "message": {"role": "assistant", "content": "Connected."}, "finish_reason": "stop"}
  ]
}
```

Error reply (429, no Retry-After on LLM endpoints):

```json
{"error": {"message": "Rate limit exceeded", "type": "rate_limit_error", "code": "rate_limit"}}
```

Error reply (402):

```json
{"error": {"message": "Insufficient balance", "type": "billing_error", "code": "insufficient_balance"}}
```
