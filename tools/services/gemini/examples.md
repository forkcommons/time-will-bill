# Gemini OpenAI compatibility example (made up)

Request:

```http
POST https://generativelanguage.googleapis.com/v1beta/openai/chat/completions
Authorization: Bearer GEMINI_EXAMPLE_KEY
Content-Type: application/json

{
  "model": "gemini-2.0-flash",
  "messages": [
    {"role": "system", "content": "You summarize timesheets for managers."},
    {"role": "user", "content": "Entry count: 1\nTotal hours: 2\nEntries:\n- 2026-03-02: Acme, 2h"}
  ],
  "temperature": 0.2,
  "max_tokens": 900
}
```

Reply:

```json
{
  "id": "chatcmpl-gemini-example",
  "object": "chat.completion",
  "model": "gemini-2.0-flash",
  "choices": [
    {"index": 0, "message": {"role": "assistant", "content": "One entry, two hours."}, "finish_reason": "stop"}
  ]
}
```

Error reply (400):

```json
{"error": {"code": 400, "message": "Invalid argument", "status": "INVALID_ARGUMENT"}}
```
