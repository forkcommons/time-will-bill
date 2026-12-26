# OpenAI Chat Completions example (made up)

Request:

```http
POST https://api.openai.com/v1/chat/completions
Authorization: Bearer sk-example
Content-Type: application/json

{
  "model": "gpt-4o-mini",
  "messages": [
    {"role": "system", "content": "You summarize timesheets for managers."},
    {"role": "user", "content": "Entry count: 2\nTotal hours: 3\nEntries:\n- 2026-03-02: Acme, 2h"}
  ],
  "temperature": 0.2,
  "max_tokens": 900
}
```

Normal reply:

```json
{
  "id": "chatcmpl-example",
  "object": "chat.completion",
  "created": 1741569952,
  "model": "gpt-4o-mini",
  "choices": [
    {
      "index": 0,
      "message": {"role": "assistant", "content": "Weekly summary: 2 entries."},
      "finish_reason": "stop"
    }
  ],
  "usage": {"prompt_tokens": 50, "completion_tokens": 8, "total_tokens": 58}
}
```

Error reply (401):

```json
{"error": {"message": "Incorrect API key provided", "type": "invalid_request_error", "code": "invalid_api_key"}}
```

Rate limit reply (429):

```http
HTTP/1.1 429 Too Many Requests
Retry-After: 20
Content-Type: application/json

{"error": {"message": "Rate limit reached", "type": "requests", "code": "rate_limit_exceeded"}}
```
