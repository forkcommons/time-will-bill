# OrcaRouter example (made up)

Request:

```http
POST https://api.orcarouter.ai/v1/chat/completions
Authorization: Bearer sk-orca-example
x-routing-strategy: balanced
Content-Type: application/json

{
  "model": "orcarouter/auto",
  "messages": [
    {"role": "system", "content": "Reply with a short confirmation only."},
    {"role": "user", "content": "Say Time Will Bill AI helper is connected."}
  ],
  "temperature": 0.2,
  "max_tokens": 40
}
```

Reply (200):

```json
{
  "id": "chatcmpl-orca-example",
  "object": "chat.completion",
  "model": "openai/gpt-4o-mini",
  "choices": [
    {"index": 0, "message": {"role": "assistant", "content": "Connected."}, "finish_reason": "stop"}
  ]
}
```

Error reply (429):

```json
{"error": {"message": "Rate limit reached", "type": "rate_limit_error", "code": "rate_limited"}}
```

Error reply (502):

```json
{"error": {"message": "Upstream provider failed", "type": "upstream_error"}}
```
