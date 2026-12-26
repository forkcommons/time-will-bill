# Anthropic compatibility example (made up)

Request:

```http
POST https://api.anthropic.com/v1/chat/completions
Authorization: Bearer sk-ant-example
anthropic-version: 2023-06-01
Content-Type: application/json

{
  "model": "claude-sonnet-4-5",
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
  "id": "msg_example",
  "type": "message",
  "role": "assistant",
  "model": "claude-sonnet-4-5",
  "content": [{"type": "text", "text": "Connected."}],
  "stop_reason": "end_turn"
}
```

OpenAI-shape reply as the compatibility layer returns it:

```json
{
  "id": "chatcmpl-example",
  "object": "chat.completion",
  "choices": [
    {"index": 0, "message": {"role": "assistant", "content": "Connected."}, "finish_reason": "stop"}
  ]
}
```

Error reply (400 for a temperature the model rejects):

```json
{"type": "error", "error": {"type": "invalid_request_error", "message": "temperature is not supported for this model"}}
```
