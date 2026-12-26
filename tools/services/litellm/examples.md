# LiteLLM proxy example (made up)

Request:

```http
POST http://127.0.0.1:4000/v1/chat/completions
Authorization: Bearer litellm-proxy-key
Content-Type: application/json

{
  "model": "openai/gpt-4o-mini",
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
  "id": "chatcmpl-proxy-example",
  "object": "chat.completion",
  "model": "gpt-4o-mini",
  "choices": [
    {"index": 0, "message": {"role": "assistant", "content": "Connected."}, "finish_reason": "stop"}
  ]
}
```

Error reply (401):

```json
{"error": {"message": "Authentication Error, invalid proxy server token passed.", "type": "auth_error", "code": "401"}}
```
